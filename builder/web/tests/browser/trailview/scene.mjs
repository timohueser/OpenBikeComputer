import { readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';

const required = {
    'trailview-features': 'trailview-features.pmtiles',
    'trailview-ground': 'ground.pmtiles',
    ...Object.fromEntries(['q1', 'q2', 'q3', 'q4'].map(q => [`trailview-colour-${q}`, `${q}.pmtiles`])),
};

const optional = ['trailview-canopy', 'snow'];

/** A box supplies every layer. An exported scene names just the archives it contains. */
export function sceneConfig(bounds, names = [...Object.keys(required), ...optional]) {
    const fixture = JSON.parse(readFileSync(new URL('./fixture/config.json', import.meta.url), 'utf8'));
    const layers = Object.fromEntries(names.map(name => [name, `https://tiles.test/${name}.pmtiles`]));
    return { ...fixture, name: 'TrailView box', bounds, layers };
}

/** Only the files declared by the completed export can supply layers. */
export function readScene(dir, rules) {
    const { bounds, files, identity } = JSON.parse(readFileSync(join(dir, 'scene.json'), 'utf8'));
    if (!Array.isArray(bounds) || bounds.length !== 4 || !bounds.every(Number.isFinite)
        || bounds[0] < -180 || bounds[0] >= bounds[2] || bounds[2] > 180
        || bounds[1] < -90 || bounds[1] >= bounds[3] || bounds[3] > 90) throw new Error('invalid scene bounds');
    if (!identity || !Array.isArray(files)) throw new Error('incomplete scene');
    const layers = { ...required };
    for (const name of optional) {
        const path = `${name}.pmtiles`;
        if (files.some(file => file.path === path)) layers[name] = path;
    }
    for (const path of ['terrain.mbtiles', 'rules.json', ...Object.values(layers)]) {
        const size = files.find(file => file.path === path)?.size;
        const stat = statSync(join(dir, path), { throwIfNoEntry: false });
        if (!size || !stat?.isFile() || stat.size !== size) throw new Error(`incomplete scene: missing or truncated ${path}`);
    }
    if (rules) {
        const baked = JSON.parse(readFileSync(join(dir, 'rules.json'), 'utf8')), live = JSON.parse(rules);
        if (live.format !== baked.format || !Array.isArray(baked.ids) || JSON.stringify(live.ids) !== JSON.stringify(baked.ids)) {
            throw new Error('the rules format or the numbering of regions and places changed. Bake the box again, then shoot.');
        }
    }
    return { bounds, layers };
}
