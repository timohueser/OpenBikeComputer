/**
 * Disk needed by one streamed assembly.
 *
 * Removed scratch streams are truncated immediately, so the physical scratch area follows the
 * concurrent streams. The factor is the assembler memory model's conservative bound for those
 * streams (`SPILL_PER_NAV_BYTE` in `builder/wasm/src/estimate.rs`).
 */
const SCRATCH_PER_CORE_BYTE = 2.5;
/** Map bytes per downloaded terrain byte: a published cell rebuilds to about 1.5 times its size
 *  (OBCT §11.1). `OUTPUT_PER_TERRAIN_BYTE` in `builder/wasm/src/estimate.rs` is the same factor. */
const OUTPUT_PER_TERRAIN_BYTE = 1.5;

export interface DiskLedger {
    totalBytes: number;
    core: { bytes: number };
    terrain: { bytes: number } | null;
}

/** New downloaded cells, assembled output, and peak retained merge scratch. */
export function projectedRunDiskBytes(ledger: DiskLedger): number {
    const terrain = ledger.terrain?.bytes ?? 0;
    const newCellBytes = Math.max(0, ledger.totalBytes - terrain);
    const output = newCellBytes + OUTPUT_PER_TERRAIN_BYTE * terrain;
    return newCellBytes + output + SCRATCH_PER_CORE_BYTE * ledger.core.bytes;
}
