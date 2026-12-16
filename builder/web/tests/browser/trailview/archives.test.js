import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { expect, test } from '@playwright/test';
import { PMTiles } from 'pmtiles';
import { sceneFiles } from './harness.js';
import { sceneConfig } from './scene.mjs';

test('the box requests terrain and all eight data layers from the local scene', async ({}, info) => {
    const dir = info.outputPath('ground');
    mkdirSync(join(dir, 'colour/webp-12'), { recursive: true });
    for (const file of ['ground', 'trailview-canopy', 'snow', ...[1, 2, 3, 4].map(q => 'colour/webp-12/q' + q)]) {
        writeFileSync(join(dir, file + '.pmtiles'), 'PMTiles');
    }
    const config = sceneConfig([7.60, 46.46, 8.95, 47.25]);
    const answer = await sceneFiles(undefined, dir);
    expect(Object.keys(config.layers)).toHaveLength(8);
    for (const url of [config.terrain, ...Object.values(config.layers)]) {
        const { origin, pathname } = new URL(url);
        expect(origin).toBe('https://tiles.test');
        expect(answer(pathname, 'bytes=0-6')?.body.toString(), url).toBe('PMTiles');
    }
});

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
