// `obc tune shoot`: the spots of a region as pictures. The TrailView shoot script of the web app
// renders the views; each render is then paired with the photograph of its spot.

import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { DEFAULT_VIEW, ROOT, commonsPage, spotsOf } from './catalog.mjs';
import { Failure, scratch, unitOf, write } from './client.mjs';
import { RENDER, frames, studio } from './pictures.mjs';

const USER_AGENT = 'OpenBikeComputer-tune/1 (https://github.com/timohueser/OpenBikeComputer)';
/** The eye of a spot that names no height, in metres above the ground: `WALK_EYE` of frame/camera.ts. */
const EYE_M = 1.6;

/** The address of a spot's view in the TrailView page. */
export function viewOf(spot) {
    const where = { ...DEFAULT_VIEW, ...spot };
    const height = spot.alt !== undefined ? `alt=${spot.alt}` : `eye=${spot.eye ?? EYE_M}`;
    return `?lat=${spot.lat}&lon=${spot.lon}&heading=${spot.heading}&pitch=${spot.pitch}&${height}&date=${where.date}&time=${where.time}&weather=${where.weather}`;
}

/** The checkout whose built TrailView page and browser tests draw the shots: a worktree of a unit has neither. */
const main = () => process.env.OBC_TUNE_MAIN ?? ROOT;

/**
 * The rules of this checkout as a file for the shoot script's `--rules`, in place of the rules of
 * the release that OBC_TUNE_RELEASE, a planner catalogue, serves. Throws when they number the
 * regions in another way than the release, whose region tiles were baked with its rules.
 */
async function rulesOf(unit, catalog) {
    const bundle = execFileSync('uv', ['run', '--locked', '--group', 'trailview', 'python', '-c',
        'import sys\nfrom tools.trailview import rules\nruleset = rules.load()\nproblems = rules.validate(ruleset)\nif problems: sys.exit("\\n".join(problems))\nsys.stdout.buffer.write(rules.encoded(rules.bundle(ruleset)[0]))'],
        { cwd: ROOT, maxBuffer: 1 << 28 });
    const served = await fetch(catalog).then(r => r.json()).then(({ active }) => fetch(active.trailview_rules)).then(r => r.text())
        .catch(error => { throw new Failure(`no release with TrailView rules at ${catalog} (${error.message}): start \`obc data serve TARGET\` with a box of the spots`); });
    const ids = text => JSON.stringify(JSON.parse(text).ids);
    if (ids(bundle) !== ids(served)) {
        throw new Failure('the rules of this checkout number the regions and places in another way than the served release (a new subregion or a new place in a pack). Bake the boxes again, then shoot.');
    }
    return write(scratch(unit, 'rules.json'), bundle);
}

/**
 * The shoot script's arguments that draw the served release of this session's slot, else of
 * OBC_TUNE_RELEASE, with the rules of this checkout; none without either.
 */
export async function servedOf(unit) {
    const catalog = process.env.OBC_TUNE_SLOT_RELEASE || process.env.OBC_TUNE_RELEASE;
    return catalog ? ['--catalog', catalog, '--rules', await rulesOf(unit, catalog)] : [];
}

/** The photograph of a spot, kept on this machine after the first request. */
async function photographOf(spot) {
    const file = join(process.env.OBC_TUNE_SCRATCH ?? join(ROOT, '.artifacts/tune'), 'photographs', `${createHash('sha256').update(spot.photo.url).digest('hex').slice(0, 16)}.jpg`);
    if (existsSync(file)) return readFileSync(file);
    const response = await fetch(spot.photo.url, { headers: { 'user-agent': USER_AGENT } });
    if (!response.ok) throw new Failure(`the photograph of ${spot.id} answered ${response.status}: ${spot.photo.url}`);
    return readFileSync(write(file, new Uint8Array(await response.arrayBuffer())));
}

/** Renders `views` (`{name, view}`) into `dir` with the shoot script; `extra` are more of its arguments. */
export function render(views, dir, extra = []) {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, 'views.json'), JSON.stringify(views));
    const args = [join(main(), 'builder/web/tests/browser/trailview/shoot.mjs'), '--views', join(dir, 'views.json'), '--out', dir,
        '--width', String(RENDER.width), '--height', String(RENDER.height), ...(process.env.OBC_TUNE_SHOOT ?? '').split(/\s+/).filter(Boolean), ...extra];
    // The TrailView scripts take turns on the GPU of a machine through this lock.
    const gpu = args.includes('--gpu');
    const done = spawnSync(gpu ? 'flock' : 'node', gpu ? ['/tmp/trailview-gpu.lock', 'node', ...args] : args, { stdio: ['ignore', 'inherit', 'inherit'] });
    if (done.status !== 0) throw new Failure(`the shoot script ended with ${done.status ?? done.signal}. It needs the built TrailView page of ${main()}: see tune/README.md`);
}

export async function shoot({ positionals: [text], values, extra }) {
    const unit = unitOf(text), [kind, region] = unit.split('/');
    if (kind !== 'region') throw new Failure('shoot renders the spots of a region');
    const wanted = values.spot?.split(',');
    const spots = spotsOf(ROOT, region).filter(spot => !wanted || wanted.includes(spot.id));
    if (!spots.length) throw new Failure(`no spot of ${region}${wanted ? ` is named ${values.spot}` : ''}: see tune/spots/${region}.json`);
    const out = scratch(unit, 'shoot'), renders = join(out, 'renders'), list = join(out, 'images.json');
    // A target serves one box: a region of several boxes is shot box by box, each with `--spot`, and keeps the pictures of the other boxes.
    const kept = wanted && existsSync(list) ? JSON.parse(readFileSync(list, 'utf8')).filter(image => !spots.some(spot => image.golden === `${region}/${spot.id}`)) : [];
    if (!kept.length) rmSync(out, { recursive: true, force: true });
    render(spots.map(spot => ({ name: spot.id, view: viewOf(spot) })), renders, [...await servedOf(unit), ...extra]);

    const pictures = await studio(), images = [];
    try {
        for (const spot of spots) {
            const drawn = readFileSync(join(renders, `${spot.id}.png`));
            const image = { file: `${spot.id}.webp`, render: `${spot.id}.render.webp`, name: spot.name, golden: `${region}/${spot.id}`, view: viewOf(spot) };
            write(join(out, image.render), await pictures.webp(drawn));
            if (spot.photo) {
                const photograph = await photographOf(spot), { width, height } = await pictures.size(photograph);
                const frame = frames(width / height, spot.photo.vfov);
                write(join(out, image.file), await pictures.pair(photograph, drawn, { leftCrop: frame.photo, rightCrop: frame.render, roll: spot.photo.roll }));
                image.photo = { credit: spot.photo.credit, page: commonsPage(spot.photo.url) };
            } else {
                write(join(out, image.file), await pictures.webp(drawn, 0.86));
            }
            images.push(image);
        }
    } finally {
        await pictures.close();
    }
    const order = spotsOf(ROOT, region).map(spot => `${region}/${spot.id}`);
    const all = [...kept, ...images].filter(image => order.includes(image.golden)).sort((a, b) => order.indexOf(a.golden) - order.indexOf(b.golden));
    write(list, JSON.stringify(all, null, 1));
    console.log(`${images.length} pictures of ${region}, the photograph on the left and the render on the right. Look at each:`);
    for (const image of images) console.log(`  ${join(out, image.file)}`);
    if (all.length < order.length) console.log(`The round still lacks ${order.length - all.length} of ${order.length} spots: ${order.filter(golden => !all.some(image => image.golden === golden)).map(golden => golden.split('/')[1]).join(', ')}`);
}
