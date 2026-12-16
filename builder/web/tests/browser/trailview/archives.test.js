import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { expect, test } from '@playwright/test';
import { PMTiles } from 'pmtiles';
import { sceneFiles } from './harness.js';

test('a range reader gets every terrain and feature tile of the scene byte for byte', async () => {
    const answer = await sceneFiles();
    for (const [dir, name] of [['terrain', 'terrain'], ['features', 'trailview-features']]) {
        const archive = new PMTiles({
            getKey: () => name,
            async getBytes(start, length) {
                const part = answer('/' + name + '.pmtiles', `bytes=${start}-${start + length - 1}`);
                expect(part.status).toBe(206);
                return { data: Uint8Array.from(part.body).buffer };
            },
        });
        const folder = new URL('./fixture/' + dir, import.meta.url).pathname;
        const paths = readdirSync(folder, { recursive: true }).filter(path => /\.(webp|bin)$/.test(path));
        expect(paths.length).toBeGreaterThan(0);
        for (const path of paths) {
            const tile = await archive.getZxy(...path.split('.')[0].split(/[\\/]/).map(Number));
            const bytes = readFileSync(join(folder, path));
            expect(Buffer.from(tile.data).equals(dir === 'features' ? gunzipSync(bytes) : bytes), path).toBe(true);
        }
    }
});
