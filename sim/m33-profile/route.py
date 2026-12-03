#!/usr/bin/env python3
"""Run the bare-metal route-plan harness under Unicorn (Cortex-M33) and count instructions.

usage: route.py ELF MAP FROM_LON FROM_LAT TO_LON TO_LAT [--bike N] [--no-terrain] [--top N]
                [--inline] [--phase search] [--quiet] [--out FILE]
       route.py ELF MAP --detour ROUTE PROGRESS_M TARGET_M [...]

Coordinates are microdegrees. `--detour` plans around that span of a stored route (an OBCR file,
such as `--out` of an earlier run), as the device's detour chooser does. The counts are the planner's own instructions per phase (snap,
search, emit) and per function. Instructions inside a read of the map source are counted apart:
on the device that time belongs to the card. The second line gives the plan's result, the reads
and bytes of the source per phase, the deepest stack of a step, and the CRC-32 of the emitted
route, which is how two builds are shown to give the same answer.
"""
import argparse
import bisect
import shutil
import struct
import subprocess
import sys
import zlib
from collections import defaultdict

from elftools.elf.elffile import ELFFile
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_BLOCK, UC_HOOK_MEM_WRITE
from unicorn import arm_const as A

from run import InlineMap, demangle, load_inlines, load_symbols, thumb_len

MMIO = 0x5000_0000
MAP_BASE = 0x6000_0000
ROUTE_BASE = 0x9000_0000
RAM_BASE, RAM_SIZE = 0x2000_0000, 4 << 20
PHASES = ["snap", "search", "emit"]
OUTCOMES = {0: "ok", 1: "no-path", 2: "exhausted"}


def function_symbols(path, elf):
    """[(address, size, name)], sorted. `rust-nm` of cargo-binutils demangles the v0 names."""
    nm = shutil.which("rust-nm")
    if nm is None:
        return [(a, n, demangle(name)) for a, n, name in load_symbols(elf)]
    syms = []
    for line in subprocess.run([nm, "--demangle", "--defined-only", "-S", path], capture_output=True, text=True, check=True).stdout.splitlines():
        parts = line.split(None, 3)
        if len(parts) == 4 and parts[2] in "tTwW" and int(parts[1], 16) > 0:
            syms.append((int(parts[0], 16) & ~1, int(parts[1], 16), parts[3]))
    return sorted(syms)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("map")
    ap.add_argument("coords", type=int, nargs="*", help="FROM_LON FROM_LAT TO_LON TO_LAT")
    ap.add_argument("--detour", nargs=3, metavar=("ROUTE", "PROGRESS_M", "TARGET_M"))
    ap.add_argument("--bike", type=int, default=0, help="0 road, 1 gravel, 2 mtb, 3 touring")
    ap.add_argument("--no-terrain", action="store_true")
    ap.add_argument("--top", type=int, default=30)
    ap.add_argument("--inline", action="store_true")
    ap.add_argument("--phase", default=None, help="profile only this phase")
    ap.add_argument("--quiet", action="store_true")
    ap.add_argument("--out", default=None, help="write the emitted route here")
    args = ap.parse_args()
    if args.detour:
        route, span = open(args.detour[0], "rb").read(), (int(args.detour[1]), int(args.detour[2]))
        coords = [0, 0, 0, 0]
    elif len(args.coords) == 4:
        route, span, coords = b"", (0, 0), args.coords
    else:
        ap.error("give FROM_LON FROM_LAT TO_LON TO_LAT, or --detour")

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

    data = open(args.map, "rb").read()
    uc.mem_map(MAP_BASE, (len(data) + 0xFFF) & ~0xFFF)
    uc.mem_write(MAP_BASE, data)
    if route:
        uc.mem_map(ROUTE_BASE, (len(route) + 0xFFF) & ~0xFFF)
        uc.mem_write(ROUTE_BASE, route)
    uc.mem_write(MMIO, struct.pack("<IiiiiIIIII", len(data), *coords, args.bike, 0 if args.no_terrain else 1, len(route), *span))

    # FPU on: CPACR CP10/CP11 full access, FPEXC.EN.
    uc.reg_write(A.UC_ARM_REG_C1_C0_2, uc.reg_read(A.UC_ARM_REG_C1_C0_2) | (0xF << 20))
    uc.reg_write(A.UC_ARM_REG_FPEXC, 0x40000000)
    stack_top = RAM_BASE + RAM_SIZE - 16
    uc.reg_write(A.UC_ARM_REG_SP, stack_top)

    block_n = {}  # (addr, size) -> instruction count
    per_phase = [defaultdict(int) for _ in PHASES]
    st = {
        "phase": None,
        "in_read": False,
        "instr": [0, 0, 0],
        "read_instr": [0, 0, 0],
        "steps": [0, 0, 0],
        "reads": [0, 0, 0],
        "bytes": [0, 0, 0],
        "step_sp": stack_top,
        "min_sp": stack_top,
        "deepest": 0,
        "max_step": 0,
        "step_start": 0,
        "read_len": 0,
        "setup_reads": 0,
        "failed": None,
    }

    def on_block(uc, addr, size, _):
        phase = st["phase"]
        if phase is None:
            return
        key = (addr, size)
        n = block_n.get(key)
        if n is None:
            n, off = 0, addr - text_lo
            end = off + size
            while off < end:
                off += thumb_len(text_data[off] | (text_data[off + 1] << 8))
                n += 1
            block_n[key] = n
        if st["in_read"]:
            st["read_instr"][phase] += n
            return
        st["instr"][phase] += n
        per_phase[phase][key] += 1
        sp = uc.reg_read(A.UC_ARM_REG_SP)
        if sp < st["min_sp"]:
            st["min_sp"] = sp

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
        elif 0x10 <= value < 0x13:
            st["phase"] = value - 0x10
            st["steps"][st["phase"]] += 1
            st["step_sp"] = st["min_sp"] = uc.reg_read(A.UC_ARM_REG_SP)
            st["step_start"] = st["instr"][st["phase"]]
        elif value == 0x20:
            st["deepest"] = max(st["deepest"], st["step_sp"] - st["min_sp"])
            st["max_step"] = max(st["max_step"], st["instr"][st["phase"]] - st["step_start"])
            st["phase"] = None
        elif value == 0x30:
            if st["phase"] is None:
                st["setup_reads"] += 1
            else:
                st["reads"][st["phase"]] += 1
                st["bytes"][st["phase"]] += st["read_len"]
                st["in_read"] = True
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

    symtab = elf.get_section_by_name(".symtab")
    addr_of = {s.name: s["st_value"] for s in symtab.iter_symbols() if s.name in ("STATS", "OUT")}
    code, length, distance, points, ascent, settles, eps_num, eps_den, hits, misses, idx_hits, idx_misses = struct.unpack(
        "<12I", uc.mem_read(addr_of["STATS"], 48)
    )
    route = bytes(uc.mem_read(addr_of["OUT"], length))
    if args.out:
        open(args.out, "wb").write(route)

    instr, total = st["instr"], sum(st["instr"])
    print(
        f"instr total {total:,} = snap {instr[0]:,} + search {instr[1]:,} + emit {instr[2]:,}"
        f" | steps {st['steps'][0]}/{st['steps'][1]}/{st['steps'][2]} largest step {st['max_step']:,}"
        f" | in reads {sum(st['read_instr']):,}"
    )
    print(
        f"  {OUTCOMES.get(code, code)} len {length} crc {zlib.crc32(route):08x} dist_m {distance} points {points} ascent_m {ascent}"
        f" | settles {settles} eps {eps_num}/{eps_den}"
        f" | reads {sum(st['reads'])} = {st['reads'][0]}/{st['reads'][1]}/{st['reads'][2]} bytes {sum(st['bytes'])}"
        f" | tiles hit {hits} miss {misses} index hit {idx_hits} miss {idx_misses}"
        f" | stack {st['deepest']} B"
    )
    if args.quiet:
        return

    syms = function_symbols(args.elf, elf)
    starts = [s[0] for s in syms]
    sym_starts = set(starts)

    def sym_of(pc):
        i = bisect.bisect_right(starts, pc) - 1
        if i >= 0 and pc < syms[i][0] + syms[i][1]:
            return syms[i][2]
        return "?"

    imap = InlineMap(load_inlines(elf)) if args.inline else None
    for phase, name in enumerate(PHASES):
        if args.phase and name != args.phase:
            continue
        prof, calls = defaultdict(int), defaultdict(int)
        for (addr, size), cnt in per_phase[phase].items():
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
        print(f"\n== {name}: {tot:,} instructions")
        for fn, n in sorted(prof.items(), key=lambda kv: -kv[1])[: args.top]:
            c = calls.get(fn, 0)
            per = f"{n/c:8.1f}/call x{c:<7}" if c and not imap else " " * 22
            print(f"  {n:>12,} {100*n/tot:5.1f}% {per} {fn[:150]}")


if __name__ == "__main__":
    main()
