// A branch `tune/region-ID` changes only the files of its region: the look of one region then
// cannot move another. No branch moves a region id of IDS, which the region tiles hold: it only
// appends. CI runs this on each pull request; `obc tune scope` runs it before one.
//
//   node tune/scope.mjs [BASE]      # BASE is the commit to compare with (default origin/develop)

import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const IDS = 'data/trailview/ids.json';

/** The files of `files` that a branch may not change; none for a branch that is not of a region. */
export function outside(branch, files) {
    const region = /^tune\/region-([a-z0-9-]+)$/.exec(branch)?.[1];
    if (!region) return [];
    const own = new RegExp(`^(data/trailview/(regions|packs)/${region}(\\.[a-z0-9-]+)?\\.json|tune/spots/${region}\\.json|data/regions/trailview/${region}/[^/]+\\.toml|data/regions/trailview/all\\.toml|${IDS})$`);
    return files.filter(file => !own.test(file));
}

/** The region ids of `before` that `after` does not hold at the same index, as `ID [REGION, PLACE]`. */
export function moved(before, after) {
    return before.flatMap((pair, id) => (JSON.stringify(after[id]) === JSON.stringify(pair) ? [] : [`${id} ${JSON.stringify(pair)}`]));
}

/** What the current branch changes against `base` and may not: the files outside its region, and the moved region ids. */
export function check(base = 'origin/develop') {
    const git = (...args) => execFileSync('git', args, { encoding: 'utf8' }).trim();
    const branch = process.env.GITHUB_HEAD_REF || git('rev-parse', '--abbrev-ref', 'HEAD');
    const from = git('merge-base', base, 'HEAD');
    const ids = commit => (git('ls-tree', '--full-tree', '--name-only', commit, '--', IDS) ? JSON.parse(git('show', `${commit}:${IDS}`)).ids : []);
    return [...outside(branch, git('diff', '--name-only', from, 'HEAD').split('\n').filter(Boolean)),
        ...moved(ids(from), ids('HEAD')).map(id => `${IDS}: region id ${id} moved; append a new id instead`)];
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
    const problems = check(process.argv[2]);
    if (problems.length) {
        console.error(`A tune region branch changes files outside its region, or a branch moves a region id:\n${problems.join('\n')}`);
        process.exit(1);
    }
}
