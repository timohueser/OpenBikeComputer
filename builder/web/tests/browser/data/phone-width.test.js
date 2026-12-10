import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';

const fixture = name => JSON.parse(readFileSync(new URL(`../../../test-support/data/${name}.json`, import.meta.url), 'utf8'));
const [status, running, failed, planned] = [fixture('status'), fixture('run-running'), fixture('run-failed'), fixture('run-planned')];
const ANSWERS = {
  '[]': status,
  '["setup"]': fixture('setup'),
  '["runs"]': fixture('runs'),
  '["areas"]': fixture('areas'),
  [JSON.stringify(['runs', running.id])]: running,
  [JSON.stringify(['runs', failed.id])]: failed,
  [JSON.stringify(['runs', planned.id])]: planned,
};
// Data names the road data day of today to `sources` and to the review of a get.
const BY_COMMAND = { sources: fixture('sources-region'), get: fixture('get-review') };
const DATA = '#/data?region=germany';
// Each screen, and a text that it shows once its answers came.
const SCREENS = [
  ['#/', 'Choose an area'],
  [DATA, 'Sources of Germany'],
  ['#/bake', 'Past bakes'],
  ['#/releases', 'Kept for roll back'],
  [`#/bake?plan=${planned.id}`, 'The long steps'],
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
    const tab = { '': 'Data', data: 'Data', bake: 'Bake', runs: 'Bake', releases: 'Releases' }[first];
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
