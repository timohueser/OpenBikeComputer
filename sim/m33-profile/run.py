#!/usr/bin/env python3
"""Run the bare-metal render harness under Unicorn (Cortex-M33) and count instructions.

usage: run.py ELF MAP LON LAT MPP HEADING_DEG [--frames N] [--no-terrain] [--top N] [--inline]
       run.py ELF MAP 0 0 1 0 --text

The last frame is the measured one. Stage boundaries are the harness's clock marks. The profile
attributes each executed instruction to the function that holds it: by ELF symbol, or with
--inline by the innermost DWARF inlined subroutine. --text measures three haloed strings of the
map chrome in place of a map frame.
"""
import argparse
import bisect
import math
import struct
import sys
from collections import defaultdict

from elftools.elf.elffile import ELFFile
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_BLOCK, UC_HOOK_MEM_WRITE
from unicorn import arm_const as A

MMIO = 0x5000_0000
MAP_BASE = 0x6000_0000
STAGES = ["clear", "collect", "sort", "draw", "tail"]


def thumb_len(hw):
    return 4 if (hw >> 11) in (0b11101, 0b11110, 0b11111) else 2


def load_symbols(elf):
    syms = []
    st = elf.get_section_by_name(".symtab")
    for s in st.iter_symbols():
        if s["st_info"]["type"] == "STT_FUNC" and s["st_size"] > 0:
            syms.append((s["st_value"] & ~1, s["st_size"], s.name))
    syms.sort()
    return syms


def demangle(name):
    # Light rust demangle: keep the path, drop the hash.
    if name.startswith("_ZN"):
        out, i = [], 3
        while i < len(name) and name[i].isdigit():
            j = i
            while name[j].isdigit():
                j += 1
            n = int(name[i:j])
            out.append(name[j : j + n])
            i = j + n
        if out and out[-1].startswith("h") and len(out[-1]) == 17:
            out.pop()
        s = "::".join(out)
        for a, b in (("$LT$", "<"), ("$GT$", ">"), ("$u20$", " "), ("$C$", ","), ("..", "::"), ("$RF$", "&"), ("$u7b$", "{"), ("$u7d$", "}")):
            s = s.replace(a, b)
        return s
    return name


def load_inlines(elf):
    """[(lo, hi, depth, name)] for every subprogram and inlined subroutine with code."""
    out = []
    dw = elf.get_dwarf_info()
    rl = dw.range_lists()

    def name_of(die, cu):
        seen = 0
        while die is not None and seen < 8:
            a = die.attributes
            if "DW_AT_linkage_name" in a:
                return demangle(a["DW_AT_linkage_name"].value.decode())
            if "DW_AT_name" in a and "DW_AT_abstract_origin" not in a and "DW_AT_specification" not in a:
                return a["DW_AT_name"].value.decode()
            ref = a.get("DW_AT_abstract_origin") or a.get("DW_AT_specification")
            if ref is None:
                return a["DW_AT_name"].value.decode() if "DW_AT_name" in a else "?"
            die = die.get_DIE_from_attribute(ref.name)
            seen += 1
        return "?"

    def ranges_of(die, cu):
        a = die.attributes
        if "DW_AT_low_pc" in a and "DW_AT_high_pc" in a:
            lo = a["DW_AT_low_pc"].value
            hp = a["DW_AT_high_pc"]
            hi = hp.value if hp.form == "DW_FORM_addr" else lo + hp.value
            return [(lo & ~1, hi & ~1)]
        if "DW_AT_ranges" in a:
            base = cu.get_top_DIE().attributes.get("DW_AT_low_pc")
            base = base.value if base else 0
            res = []
            for e in rl.get_range_list_at_offset(a["DW_AT_ranges"].value, cu):
                if hasattr(e, "begin_offset"):
                    b = e.begin_offset if getattr(e, "is_absolute", False) else base + e.begin_offset
                    en = e.end_offset if getattr(e, "is_absolute", False) else base + e.end_offset
                    res.append((b & ~1, en & ~1))
                elif hasattr(e, "base_address"):
                    base = e.base_address
            return res
        return []

    def walk(die, cu, depth):
        for ch in die.iter_children():
            d = depth
            if ch.tag in ("DW_TAG_subprogram", "DW_TAG_inlined_subroutine"):
                rs = ranges_of(ch, cu)
                if rs:
                    nm = name_of(ch, cu)
                    d = depth + 1
                    for lo, hi in rs:
                        if hi > lo:
                            out.append((lo, hi, d, nm))
            if ch.has_children:
                walk(ch, cu, d)

    for cu in dw.iter_CUs():
        walk(cu.get_top_DIE(), cu, 0)
    return out


class InlineMap:
    def __init__(self, ranges):
        # Sweep to a flat list of (start, name) with the innermost range winning.
        pts = sorted(set([r[0] for r in ranges] + [r[1] for r in ranges]))
        self.starts = pts
        self.names = [None] * len(pts)
        best = [(-1, None)] * len(pts)
        ranges = sorted(ranges, key=lambda r: r[2])
        for lo, hi, depth, name in ranges:
            i = bisect.bisect_left(pts, lo)
            while i < len(pts) and pts[i] < hi:
                if depth >= best[i][0]:
                    best[i] = (depth, name)
                i += 1
        self.names = [b[1] for b in best]

    def lookup(self, pc):
        i = bisect.bisect_right(self.starts, pc) - 1
        return self.names[i] if i >= 0 and self.names[i] else "?"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("map")
    ap.add_argument("lon", type=int)
    ap.add_argument("lat", type=int)
    ap.add_argument("mpp", type=float)
    ap.add_argument("heading", type=float)
    ap.add_argument("--frames", type=int, default=3)
    ap.add_argument("--no-terrain", action="store_true")
    ap.add_argument("--top", type=int, default=30)
    ap.add_argument("--inline", action="store_true")
    ap.add_argument("--stage", default=None, help="profile only this stage")
    ap.add_argument("--quiet", action="store_true")
    ap.add_argument("--text", action="store_true")
    args = ap.parse_args()

    f = open(args.elf, "rb")
    elf = ELFFile(f)
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.ctl_set_cpu_model(A.UC_CPU_ARM_CORTEX_M33)
    uc.mem_map(0x0000_0000, 16 << 20)
    uc.mem_map(0x2000_0000, 4 << 20)
    uc.mem_map(MMIO, 0x1000)
    code = {}
    for seg in elf.iter_segments():
        if seg["p_type"] == "PT_LOAD" and seg["p_filesz"]:
            uc.mem_write(seg["p_vaddr"], seg.data())
    text = elf.get_section_by_name(".text")
    text_lo, text_data = text["sh_addr"], text.data()

    data = open(args.map, "rb").read()
    size = (len(data) + 0xFFF) & ~0xFFF
    uc.mem_map(MAP_BASE, size)
    uc.mem_write(MAP_BASE, data)
    params = struct.pack(
        "<IiiIIIII",
        len(data),
        args.lon,
        args.lat,
        struct.unpack("<I", struct.pack("<f", args.mpp))[0],
        struct.unpack("<I", struct.pack("<f", math.radians(args.heading)))[0],
        args.frames,
        0 if args.no_terrain else 1,
        1 if args.text else 0,
    )
    uc.mem_write(MMIO, params)

    # FPU on: CPACR CP10/CP11 full access, FPEXC.EN.
    uc.reg_write(A.UC_ARM_REG_C1_C0_2, uc.reg_read(A.UC_ARM_REG_C1_C0_2) | (0xF << 20))
    uc.reg_write(A.UC_ARM_REG_FPEXC, 0x40000000)
    uc.reg_write(A.UC_ARM_REG_SP, 0x2000_0000 + (4 << 20) - 16)

    block_n = {}  # (addr, size) -> instruction count
    state = {"total": 0, "counts": defaultdict(int), "stage": None, "frame": -1, "marks": [], "done": False}
    last = 0 if args.text else args.frames - 1
    per_stage = {s: defaultdict(int) for s in STAGES}

    def on_block(uc, addr, size, _):
        key = (addr, size)
        n = block_n.get(key)
        if n is None:
            n, off = 0, addr - text_lo
            end = off + size
            while off < end:
                off += thumb_len(text_data[off] | (text_data[off + 1] << 8))
                n += 1
            block_n[key] = n
        state["total"] += n
        if state["stage"] is not None:
            state["counts"][key] += 1

    def on_write(uc, access, addr, size, value, _):
        if addr != MMIO + 256:
            return
        if value == 0xD0E:
            state["done"] = True
            uc.emu_stop()
        elif value in (0xDEAD, 0xBAD0):
            print("harness failure mark", hex(value), file=sys.stderr)
            state["done"] = True
            uc.emu_stop()
        elif 0x100 <= value < 0x200:
            state["frame"] = value - 0x100
            state["marks"] = []
        elif 0x200 <= value < 0x300:
            if state["frame"] == last:
                state["stage"] = None
            state["end"] = state["total"]
        elif value == 1:
            state["marks"].append(state["total"])
            if state["frame"] == last:
                k = len(state["marks"]) - 1
                if k < len(STAGES):
                    state["stage"] = STAGES[k]
                    state["counts"] = per_stage[STAGES[k]]

    uc.hook_add(UC_HOOK_BLOCK, on_block)
    uc.hook_add(UC_HOOK_MEM_WRITE, on_write, begin=MMIO, end=MMIO + 0xFFF)
    entry = elf.header["e_entry"] | 1
    try:
        uc.emu_start(entry, 0xFFFF_FFFE)
    except Exception as e:  # noqa: BLE001
        print("emulation error:", e, "pc", hex(uc.reg_read(A.UC_ARM_REG_PC)), file=sys.stderr)
        sys.exit(2)

    # Stats block.
    stats_sym = [s for s in elf.get_section_by_name(".symtab").iter_symbols() if s.name == "STATS"]
    names = "lod chunks tried drawn dropped pts_tried pts_drawn line_spans line_pts poly_spans poly_pts poly_rings hits misses sd_reads bytes evictions refetched malformed read_fail".split()
    st = struct.unpack("<32I", uc.mem_read(stats_sym[0]["st_value"], 128))
    stats = dict(zip(names, st))
    fb_sym = [s for s in elf.get_section_by_name(".symtab").iter_symbols() if s.name == "FB"][0]
    import hashlib
    fb_hash = hashlib.sha256(bytes(uc.mem_read(fb_sym["st_value"], 240 * 320))).hexdigest()[:12]

    m = state["marks"]
    stage_n = {}
    for i, s in enumerate(STAGES[:-1]):
        if i + 1 < len(m):
            stage_n[s] = m[i + 1] - m[i]
    total = (m[-1] - m[0]) if len(m) >= 2 else 0
    if args.text:
        # The text bench reuses the stage marks: the haloed clock, a place name, the scale label.
        print(
            f"haloed text | instr total {total:,} = clock {stage_n.get('clear',0):,} + label {stage_n.get('collect',0):,} + scale {stage_n.get('sort',0):,}"
        )
        return
    print(
        f"mpp {args.mpp} hdg {args.heading} lod {stats['lod']} | instr total {total:,} = clear {stage_n.get('clear',0):,} + collect {stage_n.get('collect',0):,} + sort {stage_n.get('sort',0):,} + draw {stage_n.get('draw',0):,}"
    )
    print(
        f"  tried {stats['tried']} drawn {stats['drawn']} dropped {stats['dropped']} | pts tried {stats['pts_tried']} drawn {stats['pts_drawn']} | lines {stats['line_spans']}/{stats['line_pts']}pts polys {stats['poly_spans']}/{stats['poly_pts']}pts/{stats['poly_rings']}rings | chunks {stats['chunks']} hit {stats['hits']} miss {stats['misses']} sd {stats['sd_reads']} bytes {stats['bytes']} evict {stats['evictions']} refetch {stats['refetched']} | fb {fb_hash}"
    )
    if args.quiet:
        return

    syms = load_symbols(elf)
    starts = [s[0] for s in syms]

    def sym_of(pc):
        i = bisect.bisect_right(starts, pc) - 1
        if i >= 0 and pc < syms[i][0] + syms[i][1]:
            return demangle(syms[i][2])
        return "?"

    imap = InlineMap(load_inlines(elf)) if args.inline else None

    for stage in STAGES[:-1]:
        if args.stage and stage != args.stage:
            continue
        prof = defaultdict(int)
        calls = defaultdict(int)
        sym_starts = set(starts)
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
        print(f"\n== {stage}: {tot:,} instructions")
        for name, n in sorted(prof.items(), key=lambda kv: -kv[1])[: args.top]:
            c = calls.get(name, 0)
            per = f"{n/c:8.1f}/call x{c:<7}" if c and not imap else " " * 22
            print(f"  {n:>12,} {100*n/tot:5.1f}% {per} {name[:150]}")


if __name__ == "__main__":
    main()
