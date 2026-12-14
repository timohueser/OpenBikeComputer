// Makes the house records of a part of a feature tile off the main thread.
import { decodedTile, onTile, tileBudget } from '../stream/features';
import type { Node } from '../terrain/bins';
import { tileHouses } from './house-records';

/** `bytes` is the worker's cap of the heap that its feature tiles hold. */
self.onmessage = async ({ data: { id, tile, owned, body, bytes } }: MessageEvent<{ id: number; tile: Node; owned: Node; body: ArrayBuffer; bytes: number }>) => {
    tileBudget(bytes);
    try {
        const name = `${tile.level}/${tile.x}/${tile.y}`, features = await decodedTile(name, body);
        const result = onTile(name, () => tileHouses(features, tile, owned));
        self.postMessage({ id, result }, { transfer: [result.records.buffer, result.outlines.buffer] });
    } catch (error) {
        self.postMessage({ id, error: error instanceof Error ? error.message : String(error) });
    }
};
