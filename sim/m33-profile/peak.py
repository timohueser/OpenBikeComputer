#!/usr/bin/env python3
"""Run the bare-metal Peak View harness under Unicorn (Cortex-M33) and count instructions.

usage: peak.py ELF MAP LAT LON [--heading DEG] [--measured M] [--top N] [--inline] [--stage NAME]
               [--chain] [--quiet] [--out DIR]

Coordinates are microdegrees, the heading is the rider's in degrees. The counts are Peak View's
own instructions per stage and per function. The copy inside a read of the map source is counted
apart: on the device that time belongs to the card. The harness's marks and its source's own
`read_at` are in neither count. The second line gives the view, the reads and bytes of the source
per stage, the stack, and the CRC-32 of the panorama, of the label state and of each drawn frame,
which is how two builds are shown to draw the same picture. `--out` writes the bytes.

The stack is given in a stage and from the entry. In a stage it is what the stage's calls add
below the harness's frame, at the stage's deepest point and at a read of the source, where the
device adds the card driver's own. From the entry it is the deepest point of the run with the
harness's frame, which also holds what the compiler inlined into the harness: two builds are
compared by that figure. `--chain` lists what was open at each stage's deepest point and at its
deepest read, with the bytes each holds: the harness, then the calls since the stage's start.
"""
import argparse
import bisect
import os
import struct
import sys
import zlib
from collections import defaultdict

from elftools.elf.elffile import ELFFile
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_BLOCK, UC_HOOK_MEM_WRITE
from unicorn import arm_const as A

from route import function_symbols
from run import InlineMap, load_inlines, thumb_len

MMIO = 0x5000_0000
MAP_BASE = 0x6000_0000
RAM_BASE, RAM_SIZE = 0x2000_0000, 4 << 20
# The open is terrain, summits and init. The build is view (the heading's own sectors) and rest.
# A label pass is refill (the summit scan) and labels (the sight lines of the new candidates).
STAGES = ["terrain", "summits", "init", "view", "rest", "refill", "labels", "live", "turned", "browse"]
DRAWS = range(7, 10)
W, H = 240, 320


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("map")
    ap.add_argument("lat", type=int)
    ap.add_argument("lon", type=int)
    ap.add_argument("--heading", type=float, default=0.0)
    ap.add_argument("--measured", type=float, default=None, help="the altimeter's height, metres")
    ap.add_argument("--top", type=int, default=30)
    ap.add_argument("--inline", action="store_true")
    ap.add_argument("--stage", default=None, help="profile only this stage")
    ap.add_argument("--chain", action="store_true", help="the calls open at each stage's deepest stack")
    ap.add_argument("--quiet", action="store_true")
    ap.add_argument("--out", default=None, help="write the panorama, the labels and the frames here")
    args = ap.parse_args()

    elf = ELFFile(open(args.elf, "rb"))
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.ctl_set_cpu_model(A.UC_CPU_ARM_CORTEX_M33)
    uc.mem_map(0x0000_0000, 16 << 20)
    uc.mem_map(RAM_BASE, RAM_SIZE)
    uc.mem_map(MMIO, 0x1000)
    for seg in elf.iter_segments():
        if seg["p_type"] == "PT_LOAD" and seg["p_filesz"]:
            uc.mem_write(seg["p_vaddr"], seg.data())
    text = elf.get_section_by_name(".text")
    text_lo, text_data = text["sh_addr"], text.data()
    symtab = elf.get_section_by_name(".symtab")
    addr_of = {s.name: s["st_value"] for s in symtab.iter_symbols() if s.name in ("STATS", "FB", "PEAKS")}

    data = open(args.map, "rb").read()
    uc.mem_map(MAP_BASE, (len(data) + 0xFFF) & ~0xFFF)
    uc.mem_write(MAP_BASE, data)
    measured = struct.unpack("<I", struct.pack("<f", args.measured or 0.0))[0]
    heading_q4 = round(args.heading * 4) % 1440
    uc.mem_write(MMIO, struct.pack("<IiiIII", len(data), args.lat, args.lon, heading_q4, args.measured is not None, measured))

    # FPU on: CPACR CP10/CP11 full access, FPEXC.EN.
    uc.reg_write(A.UC_ARM_REG_C1_C0_2, uc.reg_read(A.UC_ARM_REG_C1_C0_2) | (0xF << 20))
    uc.reg_write(A.UC_ARM_REG_FPEXC, 0x40000000)
    stack_top = RAM_BASE + RAM_SIZE - 16
    uc.reg_write(A.UC_ARM_REG_SP, stack_top)

    n_stages = len(STAGES)
    block_n = {}  # (addr, size) -> instruction count
    per_stage = [defaultdict(int) for _ in STAGES]
    st = {
        "stage": None,
        "in_read": False,
        "instr": [0] * n_stages,
        "read_instr": [0] * n_stages,
        "passes": [0] * n_stages,
        "reads": [0] * n_stages,
        "bytes": [0] * n_stages,
        "deepest": [0] * n_stages,
        "chain": [()] * n_stages,
        "read_deepest": [0] * n_stages,
        "read_chain": [()] * n_stages,
        "min_chain": (),
        "stage_sp": stack_top,
        "min_sp": stack_top,
        "low": (stack_top, 0),  # the lowest SP of the run, and its stage
        "read_low": (stack_top, 0),
        "read_len": 0,
        "setup_reads": 0,
        "frames": {},
        "failed": None,
    }

    syms = function_symbols(args.elf, elf)
    starts = [s[0] for s in syms]
    sym_starts = set(starts)
    # The harness's own code around a stage and a read. It is no part of Peak View's work.
    harness = [(a, a + n) for a, n, name in syms if name == "peak::mark" or "peak::MarkSource" in name]
    calls = []  # (SP at entry, function), outermost first

    def on_block(uc, addr, size, _):
        stage = st["stage"]
        if stage is None:
            return
        key = (addr, size)
        n = block_n.get(key)
        if n is None:
            n, off = 0, addr - text_lo
            end = off + size
            while off < end:
                off += thumb_len(text_data[off] | (text_data[off + 1] << 8))
                n += 1
            if any(lo <= addr < hi for lo, hi in harness):
                n = -1
            block_n[key] = n
        sp = uc.reg_read(A.UC_ARM_REG_SP)
        if addr in sym_starts:
            # A call that has returned, or was left by a tail call, entered at this SP or below.
            while calls and calls[-1][0] <= sp:
                calls.pop()
            calls.append((sp, addr))
        if sp < st["min_sp"]:
            st["min_sp"], st["min_chain"] = sp, tuple(calls)
        if n < 0:
            return
        if st["in_read"]:
            st["read_instr"][stage] += n
            return
        st["instr"][stage] += n
        per_stage[stage][key] += 1

    def on_write(uc, access, addr, size, value, _):
        if addr == MMIO + 260:
            st["read_len"] = value
            return
        if addr != MMIO + 256:
            return
        if value in (0xD0E, 0xDEAD, 0xBAD0):
            if value != 0xD0E:
                st["failed"] = hex(value)
            uc.emu_stop()
        elif 0x10 <= value < 0x10 + n_stages:
            st["stage"] = value - 0x10
            st["passes"][st["stage"]] += 1
            st["stage_sp"] = st["min_sp"] = uc.reg_read(A.UC_ARM_REG_SP)
            calls.clear()
        elif value == 0x20:
            stage = st["stage"]
            if st["stage_sp"] - st["min_sp"] > st["deepest"][stage]:
                st["deepest"][stage] = st["stage_sp"] - st["min_sp"]
                st["chain"][stage] = (st["min_chain"], st["min_sp"], st["stage_sp"])
            st["low"] = min(st["low"], (st["min_sp"], stage))
            if stage in DRAWS:
                st["frames"][stage] = bytes(uc.mem_read(addr_of["FB"], W * H))
            st["stage"] = None
        elif value == 0x30:
            if st["stage"] is None:
                st["setup_reads"] += 1
            else:
                stage = st["stage"]
                st["reads"][stage] += 1
                st["bytes"][stage] += st["read_len"]
                st["in_read"] = True
                sp = uc.reg_read(A.UC_ARM_REG_SP)
                if st["stage_sp"] - sp > st["read_deepest"][stage]:
                    st["read_deepest"][stage] = st["stage_sp"] - sp
                    st["read_chain"][stage] = (tuple(calls), sp, st["stage_sp"])
                st["read_low"] = min(st["read_low"], (sp, stage))
        elif value == 0x31:
            st["in_read"] = False

    uc.hook_add(UC_HOOK_BLOCK, on_block)
    uc.hook_add(UC_HOOK_MEM_WRITE, on_write, begin=MMIO, end=MMIO + 0xFFF)
    try:
        uc.emu_start(elf.header["e_entry"] | 1, 0xFFFF_FFFE)
    except Exception as e:  # noqa: BLE001
        print("emulation error:", e, "pc", hex(uc.reg_read(A.UC_ARM_REG_PC)), file=sys.stderr)
        sys.exit(2)
    if st["failed"]:
        print("harness failure mark", st["failed"], file=sys.stderr)
        sys.exit(2)

    eye, fov, span, peaks, visible, u_view, u_rest, u_labels, pano_at, pano_len, incomplete, builder_b, terrain_b = struct.unpack(
        "<13I", uc.mem_read(addr_of["STATS"], 52)
    )
    panorama = bytes(uc.mem_read(pano_at, pano_len))
    labels = bytes(uc.mem_read(addr_of["PEAKS"], peaks * 40))
    frames = [st["frames"][i] for i in DRAWS]
    if args.out:
        os.makedirs(args.out, exist_ok=True)
        for name, blob in [("panorama", panorama), ("labels", labels)] + [(STAGES[i], f) for i, f in zip(DRAWS, frames)]:
            open(os.path.join(args.out, name + ".bin"), "wb").write(blob)

    i, r, b = st["instr"], st["reads"], st["bytes"]
    deep, at_read = st["deepest"], st["read_deepest"]
    (low, low_stage), (read_low, read_low_stage) = st["low"], st["read_low"]
    print(
        f"instr open {sum(i[:3]):,} = terrain {i[0]:,} + summits {i[1]:,} + init {i[2]:,}"
        f" | build {i[3] + i[4]:,} = view {i[3]:,} + rest {i[4]:,}"
        f" | labels {i[5] + i[6]:,} = refill {i[5]:,} + rays {i[6]:,}"
        f" | draw live {i[7]:,} turned {i[8]:,} browse {i[9]:,}"
        f" | in reads {sum(st['read_instr']):,}"
    )
    print(
        f"  eye_m {struct.unpack('<i', struct.pack('<I', eye))[0]} fov_q4 {fov} span_q4 {span} peaks {peaks} visible {visible}"
        f" incomplete {incomplete} | units view {u_view} rest {u_rest} labels {u_labels}"
        f" | reads open {sum(r[:3])} = {r[0]}/{r[1]}/{r[2]} build {r[3] + r[4]} = {r[3]}/{r[4]}"
        f" labels {r[5] + r[6]} = {r[5]}/{r[6]} draw {r[7]}/{r[8]}/{r[9]}"
        f" | bytes open {sum(b[:3])} build {b[3] + b[4]} labels {b[5] + b[6]} draw {sum(b[7:])}"
        f" | stack in a stage open {max(deep[:3])} build {max(deep[3:5])} labels {max(deep[5:7])} draw {max(deep[7:])} B"
        f" | at a read open {max(at_read[:3])} build {max(at_read[3:5])} labels {max(at_read[5:7])}"
        f" draw {max(at_read[7:])} B | from the entry {stack_top - low} B in {STAGES[low_stage]},"
        f" at a read {stack_top - read_low} B in {STAGES[read_low_stage]}"
        f" | arm builder {builder_b} + terrain {terrain_b} B"
    )
    print(
        f"  crc panorama {zlib.crc32(panorama):08x} labels {zlib.crc32(labels):08x}"
        f" frame live {zlib.crc32(frames[0]):08x} turned {zlib.crc32(frames[1]):08x} browse {zlib.crc32(frames[2]):08x}"
    )
    if args.quiet:
        return

    def sym_of(pc):
        k = bisect.bisect_right(starts, pc) - 1
        if k >= 0 and pc < syms[k][0] + syms[k][1]:
            return syms[k][2]
        return "?"

    imap = InlineMap(load_inlines(elf)) if args.inline else None
    for stage, name in enumerate(STAGES):
        if args.stage and name != args.stage:
            continue
        prof, calls = defaultdict(int), defaultdict(int)
        for (addr, size), cnt in per_stage[stage].items():
            if addr in sym_starts:
                calls[sym_of(addr)] += cnt
            off = addr - text_lo
            end = off + size
            pc = addr
            while off < end:
                ln = thumb_len(text_data[off] | (text_data[off + 1] << 8))
                prof[imap.lookup(pc) if imap else sym_of(pc)] += cnt
                off += ln
                pc += ln
        tot = sum(prof.values())
        if not tot:
            continue
        print(f"\n== {name}: {tot:,} instructions, stack in the stage {deep[stage]} B, at a read {at_read[stage]} B")
        for title, picked in (("deepest", st["chain"]), ("deepest at a read", st["read_chain"])) if args.chain else ():
            if picked[stage]:
                chain, lowest, entered = picked[stage]
                print(f"  {title}:")
                print(f"  {stack_top - entered:>12,} B the harness")
                for (sp, fn), (below, _) in zip(chain, chain[1:] + ((lowest, 0),)):
                    print(f"  {sp - below:>12,} B {sym_of(fn)[:150]}")
        for fn, n in sorted(prof.items(), key=lambda kv: -kv[1])[: args.top]:
            c = calls.get(fn, 0)
            per = f"{n/c:8.1f}/call x{c:<7}" if c and not imap else " " * 22
            print(f"  {n:>12,} {100*n/tot:5.1f}% {per} {fn[:150]}")


if __name__ == "__main__":
    main()
