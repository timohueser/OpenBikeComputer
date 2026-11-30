import { readFileSync } from 'node:fs';
import { it, expect } from 'vitest';
import { archivedRows } from './metadata';

it('accepts proof only from a complete, valid image of the mounted card', () => {
    const image = readFileSync(new URL('../../../../../specs/vectors/ride-archive-metadata/two-rides.bin', import.meta.url));
    const card = '42'.repeat(16);
    expect(archivedRows(image, card)).toHaveLength(2);
    expect(() => archivedRows(image, '41'.repeat(16))).toThrow();
    const invalid = new Uint8Array(image);
    invalid.copyWithin(72, 32, 40); // Duplicate the first ride ID in the second proof row.
    expect(() => archivedRows(invalid, card)).toThrow();
    expect(() => archivedRows(new Uint8Array([...image, 0]), card)).toThrow();
});
