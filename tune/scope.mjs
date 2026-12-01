// A branch `tune/region-ID` changes only the files of its region: the look of one region then
// cannot move another. CI runs this on each pull request; `obc tune scope` runs it before one.
//
//   node tune/scope.mjs [BASE]      # BASE is the commit to compare with (default origin/develop)

import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

/** The files of `files` that a branch may not change; none for a branch that is not of a region. */
export function outside(branch, files) {
    const region = /^tune\/region-([a-z0-9-]+)$/.exec(branch)?.[1];
    if (!region) return [];
    const own = new RegExp(`^(data/trailview/(regions|packs)/${region}(\\.[a-z0-9-]+)?\\.json|tune/spots/${region}\\.json|data/regions/trailview/${region}/[^/]+\\.toml|data/regions/trailview/all\\.toml)$`);
    return files.filter(file => !own.test(file));
}

/** The files that the current branch changes against `base` and may not. */
export function check(base = 'origin/develop') {
    const git = (...args) => execFileSync('git', args, { encoding: 'utf8' }).trim();
    const branch = process.env.GITHUB_HEAD_REF || git('rev-parse', '--abbrev-ref', 'HEAD');
    return outside(branch, git('diff', '--name-only', `${base}...HEAD`).split('\n').filter(Boolean));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
    const files = check(process.argv[2]);
    if (files.length) {
        console.error(`A tune region branch changes files outside its region:\n${files.join('\n')}`);
        process.exit(1);
    }
}
