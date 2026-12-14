import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';

const fixture = name => JSON.parse(readFileSync(new URL(`../../../test-support/data/${name}.json`, import.meta.url), 'utf8'));
const [status, running, failed, planned] = [fixture('status'), fixture('run-running'), fixture('run-failed'), fixture('run-planned')];
const ANSWERS = {
  '[]': status,
  '["setup"]': fixture('setup'),
  '["runs"]': { runs: fixture('runs').runs.slice(-1) },
  '["areas"]': fixture('areas'),
  [JSON.stringify(['runs', running.id])]: running,
  [JSON.stringify(['runs', failed.id])]: failed,
  [JSON.stringify(['runs', planned.id])]: planned,
};
const BY_COMMAND = { sources: fixture('sources-region'), get: fixture('get-review') };
const DATA = '#/data?region=germany';
// Each screen, and a text that it shows once its answers came.
const SCREENS = [
  ['#/', 'Review road update'],
  ['#/bake?new', 'Choose an area'],
  ['#/bake?region=germany', 'Review local bake'],
  [DATA, 'Source details'],
  ['#/bake', 'Past bakes'],
  ['#/releases', 'Kept for roll back'],
  [`#/bake?plan=${planned.id}`, 'Local changes'],
  [`#/bake?run=${running.id}`, 'Where the time went'],
  [`#/runs/${running.id}`, 'Layers in this run'],
  [`#/runs/${failed.id}`, 'The next update reuses them'],
];

test.use({ viewport: { width: 390, height: 844 } });

test('every screen fits a phone with no horizontal page scroll', async ({ page }) => {
  await page.route('**/api/cli', route => {
    const args = route.request().postDataJSON().args;
    const output = ANSWERS[JSON.stringify(args)] ?? BY_COMMAND[args[0]];
    return output ? route.fulfill({ json: { exit: 0, output } }) : route.abort();
  });
  await page.goto('/data.html');
  await expect(page.getByText('free', { exact: false }).first()).toBeVisible();
  for (const [hash, shows] of SCREENS) {
    await page.evaluate(next => { location.hash = next; }, hash);
    // A bake and the view of a run belong to Bake, whose link holds the last bake.
    const first = hash.replace(/^#\/?/, '').split(/[/?]/)[0];
    const tab = { '': 'Bake', data: 'Sources', bake: 'Bake', runs: 'Bake', releases: 'Releases' }[first];
    await expect(page.locator('nav a[aria-current="page"]')).toHaveText(tab);
    await expect(page.getByText(shows).first()).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth), hash).toBeLessThanOrEqual(390);
    if (hash === DATA) {
      await page.getByRole('button', { name: 'Get the 3 missing' }).click();
      await expect(page.getByText('Get the 3 missing sources of Germany')).toBeVisible();
      expect(await page.evaluate(() => document.documentElement.scrollWidth), 'the review of a get').toBeLessThanOrEqual(390);
    }
  }
});

for (const width of [390, 1366]) {
  test(`landing actions at ${width}px work with details closed`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const [local, prod] = structuredClone(status.targets);
    const runs = fixture('runs').runs;
    let listed = [];
    let targets = [local, prod].map(t => ({ ...t, serving: null, release: null, lock: null, actions: [], publish: null, area: null }));
    const posts = [];
    await page.route('**/api/cli', route => {
      const args = route.request().postDataJSON().args;
      const key = JSON.stringify(args);
      if (args[0] === 'update') posts.push(args);
      const output = !args.length ? { ...status, targets } : key === '["runs"]' ? { runs: listed }
        : args[0] === 'update' ? { run: planned.id } : ANSWERS[key] ?? BY_COMMAND[args[0]];
      return route.fulfill({ json: { exit: 0, output } });
    });
    const open = async (label) => {
      await page.goto('about:blank');
      await page.goto('/data.html');
      await expect(page.getByText(label).first()).toBeVisible();
      await expect(page.locator('details[open]')).toHaveCount(0);
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    };
    await open('Choose an area');
    const search = page.getByRole('combobox');
    await search.fill('Freiburg');
    await search.press('Enter');
    await page.getByRole('button', { name: 'Use this area' }).click();
    await expect(page.getByText(/Local preview only/)).toBeVisible();
    await expect(page.getByLabel('Snow')).toBeDisabled();
    await page.getByRole('button', { name: 'Review local bake' }).click();
    await expect(page.getByText(/Time excludes unmeasured steps/)).toBeVisible();
    await expect(page.getByText('The long steps')).toBeHidden();
    await page.getByText('Technical details').click();
    await expect(page.getByText('The long steps')).toBeVisible();
    expect(posts[0]).toEqual(['update', 'local', '--region', 'freiburg', '--source', 'geofabrik-extracts@2026-12-01', '--dry-run']);

    for (const t of [local, prod]) Object.assign(t.serving, { area: 'Europe', region: 'europe' });
    local.serving.contents.push('partial-trailview');
    targets = [local, prod];
    await open('Published · Europe');
    await expect(page.getByText(/Partial TrailView/)).toBeVisible();
    await page.getByRole('button', { name: 'Review road update' }).click();
    await expect(page.getByText(/Publishing later would replace Europe with Freiburg/)).toBeVisible();
    await page.getByRole('button', { name: 'Start local bake' }).click();
    await expect.poll(() => posts.length).toBe(3);
    expect(posts.slice(1)).toEqual([local.actions[0].args, planned.review.args]);

    listed = runs;
    await open('Baking Freiburg');
    await expect(page.getByText('4 of 8 steps')).toBeVisible();
    await expect(page.getByText('Published · Europe')).toBeVisible();
    listed = runs.slice(1);
    await open('Review again');
    await page.getByRole('button', { name: 'Review again' }).click();
    await expect.poll(() => posts.at(-1)).toEqual(failed.intent.review_args);
  });
}

test('resolves each edit on the server and reviews just the requested additions', async ({ page }) => {
  const local = { ...status.targets[0], serving: null, release: null };
  const form = fixture('sources-region');
  const choices = form.choices.additions;
  const device = choices.find(c => c.name === 'device');
  const tv = choices.find(c => c.name === 'trailview');
  const forest = choices.find(c => c.name === 'trailview-canopy');
  const edits = [];
  let review;
  await page.route('**/api/cli', route => {
    const args = route.request().postDataJSON().args;
    if (args[0] === 'sources') edits.push(args);
    if (args[0] === 'update') review = args;
    const output = !args.length ? { ...status, targets: [local] }
      : args[0] === 'sources' ? form : args[0] === 'update' ? { run: planned.id } : ANSWERS[JSON.stringify(args)];
    return route.fulfill({ json: { exit: 0, output } });
  });
  await page.goto('/data.html#/bake?region=germany');
  await expect(page.getByLabel('Forest')).toBeDisabled();
  await expect(page.getByLabel('Snow')).toBeDisabled();
  device.selected = ['device'];
  form.choices.preview = false;
  await page.getByLabel('Device maps').click();
  await expect(page.getByText('Publishing needs a separate review on Releases.')).toBeVisible();
  tv.selected = ['trailview-features', 'trailview-rules', 'trailview-ground', 'trailview-colour'];
  Object.assign(forest, { missing: null, add_blocked: null });
  await page.getByLabel('TrailView').click();
  await expect(page.getByLabel('Forest')).toBeEnabled();
  forest.selected = ['trailview-canopy'];
  tv.remove_blocked = 'Remove forest first.';
  await page.getByLabel('Forest').click();
  await expect(page.getByLabel('TrailView')).toBeDisabled();
  await expect(page.getByText('Remove forest first.')).toBeVisible();
  await page.getByRole('button', { name: 'Review local bake' }).click();
  const flags = ['--region', 'germany', '--source', 'geofabrik-extracts@2026-12-01',
    '--add', 'device', '--add', 'trailview', '--add', 'trailview-canopy'];
  expect(edits.at(-1)).toEqual(['sources', ...flags]);
  await expect.poll(() => review).toEqual(['update', 'local', ...flags, '--dry-run']);
});
