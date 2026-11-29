// The CPU half of the TrailView census: writes the water samples that census.mjs probes.
//
//   npx vite-node scripts/road-census.ts DIR    # writes DIR/water.bin, float64 rows
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fixtureTiles, waterSamples } from '../test-support/trailview/census';

const out = process.argv[2];
if (!out) throw new Error('usage: npx vite-node scripts/road-census.ts DIR');
mkdirSync(out, { recursive: true });
writeFileSync(join(out, 'water.bin'), waterSamples(fixtureTiles()));
