/** Reads the rides that the card marks as taken from its Metadata object (`specs/ride-archive-metadata.md`). */

import { core } from "../core/bridge";

/** The exact source of a ride that a row of the Metadata object marks. */
export interface ArchivedRow {
    objectId: bigint;
    revision: bigint;
    payloadLength: bigint;
    payloadCrc32: number;
}

/** Proof rows from a complete metadata image bound to the mounted card. */
export function archivedRows(bytes: Uint8Array, card: string): ArchivedRow[] {
    const values = core().obc_archived_rows(bytes, card);
    const rows: ArchivedRow[] = [];
    for (let i = 0; i < values.length; i += 4) {
        rows.push({ objectId: values[i], revision: values[i + 1], payloadLength: values[i + 2], payloadCrc32: Number(values[i + 3]) });
    }
    return rows;
}
