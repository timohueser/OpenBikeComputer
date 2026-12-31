import { expect, test } from '@playwright/test';
import { stubHosts } from './stubs.js';

test('Planned and My routes read summaries, and only the recorded view or a run count needs tracks', async ({ context, page }) => {
  const writer = await context.newPage();
  await stubHosts(writer);
  await writer.goto('/planner.html?cover=none');
  await writer.waitForFunction(() => window.coverTest);
  await writer.evaluate(async () => {
    const { library } = window.coverTest;
    const summary = { line: [8, 48, 8.2, 48], heights: [400, 420], bounds: [8, 48, 8.2, 48], lengthM: 15000,
      climbM: 20, highestM: 420, seconds: 3600, bike: 'road' };
    const trip = { days: 1, routeOrder: [], points: [
      { id: 'a', kind: 'start', coordinate: [8, 48], label: 'Lake' },
      { id: 'b', kind: 'finish', coordinate: [8.2, 48], label: 'Hill', leg: 'drawn', drawn: [[8.1, 48, 410]] },
    ] };
    await library.addRoute({ id: 'one', name: '', updatedAt: 1, trip, summary: { ...summary, days: 1 } });
    await library.addRoute({ id: 'two', name: 'Other', updatedAt: 2, trip, summary: null });
    await library.addRide({ key: '20260101T080000Z', name: 'Ride', format: 'gpx', source: 'file', maxHr: null, ftp: null,
      summary: { ...summary, movingS: 3600, start: 1767254400 } }, new Blob(['ride']));
  });
  await stubHosts(page);
  await page.addInitScript(() => {
    window.reads = [];
    for (const method of ['get', 'getAll', 'openCursor', 'count']) {
      const read = IDBObjectStore.prototype[method];
      IDBObjectStore.prototype[method] = function (...args) {
        if (['routes', 'rides', 'ride-keys', 'photos', 'ride-files'].includes(this.name)) window.reads.push([this.name, method, ...args]);
        return read.apply(this, args);
      };
    }
  });
  await page.goto('/planner.html#/routes');
  const list = page.locator('.list .row');
  await expect(list).toHaveText([/Other/, /Lake → Hill/]);
  await expect(page.getByRole('tab', { name: 'Recorded 1' })).toBeVisible();
  await list.first().click();
  await expect(page.getByRole('region', { name: 'Other' })).toBeVisible();
  // One count for each of the two libraries of rides: the recorded ones, and the ones on the trainer.
  const counts = [['ride-keys', 'count'], ['ride-keys', 'count']];
  await expect.poll(() => page.evaluate(() => window.reads)).toEqual(counts);

  await list.last().click();
  await expect(page.getByRole('region', { name: 'Lake → Hill' })).toContainText('recorded once');
  await writer.evaluate(() => window.coverTest.library.renameRoute('one', 'Lake tour'));
  await expect(page.getByRole('region', { name: 'Lake tour' })).toContainText('recorded once');
  expect(await page.evaluate(() => window.reads)).toEqual([...counts, ['rides', 'getAll']]);

  await page.goto('/planner.html?picker#/planner');
  await page.getByRole('button', { name: 'More', exact: true }).click();
  await page.getByRole('button', { name: 'Open route…' }).click();
  const picker = page.getByRole('region', { name: 'My routes', exact: true });
  await expect(picker.locator('strong')).toHaveText(['Lake tour', 'Other']);
  expect(await page.evaluate(() => window.reads)).toEqual([]);
  await picker.getByRole('button', { name: /^Lake tour/ }).click();
  await expect(page.getByRole('heading', { name: 'Lake tour', exact: true })).toBeVisible();
  expect(await page.evaluate(() => window.reads)).toEqual([['routes', 'get', 'one']]);
});
