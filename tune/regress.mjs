// `obc tune regress`: every golden shot rendered again on this checkout. A view that moved is a
// picture of before and after; `--submit` sends them to the owner as a task.

import { execFileSync } from 'node:child_process';
import { readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { ROOT } from './catalog.mjs';
import { call, hub, post, scratch, write } from './client.mjs';
import { studio } from './pictures.mjs';
import { render, rulesOf } from './shoot.mjs';

/**
 * A view moved when more than this share of its pixels differ. Measured on the tune machine's GPU:
 * three renders of `western-europe/kandel` from one build differ in 0 % of the pixels, so 2 % is
 * far above the noise. The command prints the share of every view: lower it if the pilot's views
 * stay as quiet.
 */
const MOVED = 0.02;

export async function regress({ values, extra }) {
    const golden = await call('GET', '/api/golden');
    const names = Object.keys(golden).sort();
    if (!names.length) return console.log('No golden shot yet: a region gets its shots when it lands.');
    const unit = 'task/regress', out = scratch(unit, 'shoot'), renders = join(out, 'renders');
    rmSync(out, { recursive: true, force: true });
    const file = name => name.replace('/', '--');
    const rules = process.env.OBC_TUNE_RELEASE ? ['--rules', await rulesOf(unit, process.env.OBC_TUNE_RELEASE)] : [];
    render(names.map(name => ({ name: file(name), view: golden[name].view })), renders, [...rules, ...extra]);

    const pictures = await studio(), images = [];
    try {
        for (const name of names) {
            const before = await call('GET', `/img/${golden[name].key}`), after = readFileSync(join(renders, `${file(name)}.png`));
            const share = await pictures.differ(before, after);
            console.log(`${(share * 100).toFixed(2).padStart(6)} %  ${name}${share > MOVED ? '  moved' : ''}`);
            if (share <= MOVED) continue;
            const image = { file: `${file(name)}.webp`, render: `${file(name)}.render.webp`, name: `${name}: before and after`, golden: name, view: golden[name].view,
                caption: `${(share * 100).toFixed(1)} % of the picture differs. Left: the golden shot. Right: this checkout.` };
            write(join(out, image.file), await pictures.pair(before, after));
            write(join(out, image.render), await pictures.webp(after));
            images.push(image);
        }
    } finally {
        await pictures.close();
    }
    write(join(out, 'images.json'), JSON.stringify(images, null, 1));
    console.log(`${images.length} of ${names.length} golden shots moved.`);
    if (!images.length) return;
    if (!values.submit) {
        console.log(`The pairs are in ${out}. Send them to the owner with --submit.`);
        process.exitCode = 1;
        return;
    }
    const commit = execFileSync('git', ['rev-parse', '--short', 'HEAD'], { cwd: ROOT, encoding: 'utf8' }).trim();
    const key = `task/golden-shots-at-${commit}`, by = process.env.OBC_TUNE_BY ?? 'obc tune regress';
    await post(key, 'open', { by, title: `Golden shots that moved at ${commit}`,
        brief: 'Approve to make the new renders the golden shots. Ask for changes when a view got worse: the change that moved it needs a fix.' });
    for (const image of images) for (const name of [image.file, image.render]) await call('PUT', `/api/units/${key}/rounds/1/${name}`, new Uint8Array(readFileSync(join(out, name))));
    await post(key, 'rounds', { by, notes: `${images.length} of ${names.length} golden shots differ at ${commit}.`, images, commit });
    console.log(`The owner reviews them: ${hub()}/#/${key}/round/1`);
}
