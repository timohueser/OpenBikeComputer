import { readFile } from 'node:fs/promises';
import { expect, test } from '@playwright/test';
import { stubHosts } from './stubs.js';

const trip = {
  mode: 'route', bike: 'touring', days: 3, budget: 'days', target: 3, limit: 50, routeOrder: [],
  points: [
    { id: 'start', kind: 'start', coordinate: [7.8, 48], label: 'Home' },
    { id: 'finish', kind: 'finish', coordinate: [7.9, 48.1], label: 'Camp' },
  ],
};

const planFile = name => ({ format: 'openbikecomputer-plan', version: 1, name, trip });

async function start(page) {
  await stubHosts(page);
  await page.goto('/planner.html#/planner');
  await expect(page.locator('main')).toHaveAttribute('aria-busy', 'false');
}

async function importFile(page, file) {
  await page.getByLabel('Import plan or GPX files').setInputFiles({ name: 'tour.obcplan', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(file)) });
}

/** The records of a store of the library database. */
const records = (page, store) => page.evaluate(store => new Promise((resolve, reject) => {
  const request = indexedDB.open('obc-library');
  request.onerror = () => reject(request.error);
  request.onsuccess = () => {
    const db = request.result, all = db.transaction(store).objectStore(store).getAll();
    all.onsuccess = () => { db.close(); resolve(all.result); };
    all.onerror = () => reject(all.error);
  };
}), store);

const saveButton = page => page.locator('.trip-bar .save > button');
const dialog = page => page.getByRole('dialog');
const dayCount = page => page.getByRole('group', { name: 'Number of days' });
/** A change of the open route that needs no map: a one-day route becomes a multi-day trip. */
const toTrip = page => dayCount(page).getByRole('button', { name: 'One day more' }).click();
async function toRoute(page) {
  while ((await dayCount(page).textContent()).trim() !== '1 day') await dayCount(page).getByRole('button', { name: 'One day fewer' }).click();
}
async function more(page, item) {
  await page.getByRole('button', { name: 'More', exact: true }).click();
  await page.getByRole('button', { name: item, exact: true }).click();
}
const openLibrary = page => more(page, 'Open route…');

const library = page => page.getByRole('region', { name: 'My routes', exact: true });
const row = (page, name) => library(page).locator('li').filter({ has: page.locator('strong').filter({ hasText: new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`) }) });

test('plans survive new, switch and reload, and a downloaded file opens again', async ({ page }, testInfo) => {
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await start(page);
  await openLibrary(page);
  await expect(library(page)).toContainText('Saved in this browser');
  await importFile(page, planFile('Weekend tour'));
  await expect(row(page, 'Weekend tour')).toBeVisible();
  await library(page).getByRole('button', { name: 'Close My routes' }).click();
  await more(page, 'New route');
  await expect(page.getByRole('heading', { name: 'New route', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeDisabled();
  await openLibrary(page);
  await expect(library(page).locator('li')).toHaveCount(1);
  await importFile(page, planFile('Next ride'));
  await expect(library(page).locator('li')).toHaveCount(2);
  await row(page, 'Next ride').getByRole('button', { name: 'Rename', exact: true }).click();
  await page.getByRole('textbox', { name: 'Route name' }).fill('Autumn ride');
  await library(page).locator('form').getByRole('button', { name: 'Rename', exact: true }).click();
  await expect(row(page, 'Autumn ride')).toBeVisible();
  await row(page, 'Weekend tour').getByRole('button', { name: /^Weekend tour/ }).click();
  await expect(page.getByRole('heading', { name: 'Weekend tour', exact: true })).toBeVisible();
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Weekend tour', exact: true })).toBeVisible();
  await openLibrary(page);
  const downloadEvent = page.waitForEvent('download');
  await row(page, 'Weekend tour').getByRole('button', { name: 'Download', exact: true }).click();
  const download = await downloadEvent;
  const backup = JSON.parse(await readFile(await download.path(), 'utf8'));
  expect(backup).toMatchObject({ format: 'openbikecomputer-plan', name: 'Weekend tour', trip: { points: trip.points } });
  expect(backup).not.toHaveProperty('versions');
  await row(page, 'Weekend tour').getByRole('button', { name: 'Duplicate', exact: true }).click();
  await expect(library(page).locator('li')).toHaveCount(3);
  await expect(page.getByRole('heading', { name: 'Weekend tour (copy)', exact: true })).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath('library-desktop.png') });
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(library(page)).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.screenshot({ path: testInfo.outputPath('library-phone.png') });
  // A delete happens at once, and the line at the place of the route has "Undo". A second delete takes its place.
  const deleted = library(page).getByRole('status');
  await row(page, 'Weekend tour (copy)').getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(deleted).toContainText('Weekend tour (copy) was deleted.');
  await expect(deleted.getByRole('button', { name: 'Undo' })).toBeFocused();
  await expect(deleted.getByRole('button', { name: 'Undo' })).toHaveAccessibleDescription('Weekend tour (copy) was deleted.');
  await expect(page.getByRole('heading', { name: 'New route', exact: true })).toBeVisible();
  await row(page, 'Autumn ride').getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(deleted).toHaveCount(1);
  await expect(deleted).toContainText('Autumn ride was deleted.');
  // "Undo" puts the route back at its place with the focus, and the new route stays open.
  await deleted.getByRole('button', { name: 'Undo' }).click();
  await expect(library(page).locator('li strong')).toHaveText(['Autumn ride', 'Weekend tour']);
  await expect(row(page, 'Autumn ride').getByRole('button', { name: /^Autumn ride/ })).toBeFocused();
  await expect(page.getByRole('heading', { name: 'New route', exact: true })).toBeVisible();
  await importFile(page, backup);
  await expect(library(page).locator('li')).toHaveCount(3);
  await expect(page.getByRole('heading', { name: 'Weekend tour', exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test('a point preview leaves the saved trip alone and Visit reuses its route', async ({ page }) => {
  const routes = [];
  page.on('request', request => {
    if (request.method() === 'POST' && request.url().endsWith('/v1/route')) routes.push(request.postDataJSON());
  });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await start(page);
  await importFile(page, planFile('Preview'));
  await expect(page.locator('.planner-map-pin.start')).toBeVisible();
  await expect(page.getByLabel('Route map')).toHaveAttribute('aria-busy', 'false');
  const map = await page.locator('.map-area').boundingBox();
  await page.mouse.click(map.x + map.width * .32, map.y + map.height * .25);
  const action = name => dialog(page).getByRole('button', { name, exact: true });
  await action('Visit').hover();
  await expect.poll(() => routes.at(-1)?.turnarounds).toEqual([1]);
  await expect(saveButton(page)).toHaveAccessibleName('Saved');
  await action('Marker').hover();
  await expect(page.locator('.action-preview.marker')).toBeVisible();
  await expect(page.locator('.planner-map-pin.waypoint')).toHaveCount(0);
  await action('Visit').click();
  await expect(page.locator('.planner-map-pin.waypoint:not(.action-preview)')).toBeVisible();
  await expect(saveButton(page)).toHaveAccessibleName('Save');
  expect(routes).toHaveLength(2);
});

test('the selected point keeps its keys after a drag of its pin, and Backspace removes it', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await start(page);
  await importFile(page, planFile('Drag'));
  await expect(page.getByLabel('Route map')).toHaveAttribute('aria-busy', 'false');
  const map = await page.locator('.map-area').boundingBox();
  await page.mouse.click(map.x + map.width * .32, map.y + map.height * .25);
  await dialog(page).getByRole('button', { name: 'Visit', exact: true }).click();
  const pin = page.locator('.planner-map-pin.waypoint');
  await expect(pin).toHaveText('1');
  await expect(page.locator('.route .sign.visit')).toHaveText('1');
  await pin.click();
  await expect(dialog(page).getByRole('button', { name: 'Remove point' })).toBeVisible();
  const { x, y, width, height } = await pin.boundingBox();
  await page.mouse.move(x + width / 2, y + height / 2);
  await page.mouse.down();
  // Safari takes the focus from the callout at the press on the pin; Chromium leaves it there.
  await page.evaluate(() => (document.activeElement)?.blur());
  await page.mouse.move(x + width / 2 + 30, y + height / 2 + 20, { steps: 4 });
  await page.mouse.move(x + width / 2 + 60, y + height / 2 + 40, { steps: 4 });
  await page.mouse.up();
  await expect.poll(async () => (await pin.boundingBox())?.x).toBeGreaterThan(x + 30);
  await page.keyboard.press('Backspace');
  await expect(pin).toHaveCount(0);
});

test('GPX files open as a new trip and leave the open plan in the library', async ({ page }) => {
  const gpx = (name, line) => ({ name, mimeType: 'application/gpx+xml', buffer: Buffer.from(`<gpx><trk><name>${name.replace('.gpx', '')} ride</name><trkseg>${
    line.map(([lon, lat]) => `<trkpt lat="${lat}" lon="${lon}"/>`).join('')}</trkseg></trk></gpx>`) });
  await start(page);
  await openLibrary(page);
  await importFile(page, planFile('Keep me'));
  await expect(row(page, 'Keep me')).toBeVisible();
  await library(page).getByRole('button', { name: 'Close My routes' }).click();
  const chooser = page.waitForEvent('filechooser');
  await more(page, 'Import GPX or plan…');
  await (await chooser).setFiles([
    gpx('north.gpx', [[7.8, 48], [7.82, 48.01], [7.85, 48]]), gpx('south.gpx', [[7.9, 47.95], [7.92, 47.96]])]);
  await expect(library(page).getByRole('region', { name: 'Import GPX' })).toContainText('New trip · 2 days');
  await page.getByRole('button', { name: "Keep the file's line", exact: true }).click();
  await expect(page.getByRole('heading', { name: 'north ride', exact: true })).toBeVisible();
  await openLibrary(page);
  await expect(library(page).locator('li')).toHaveCount(2);
  await expect(row(page, 'north ride')).toContainText('2 days · 12.9 km');
  await expect(row(page, 'Keep me')).toBeVisible();
});

test('invalid imports and failed writes preserve the open plan and offer a download', async ({ page }) => {
  await start(page);
  await openLibrary(page);
  await importFile(page, planFile('Keep me'));
  await expect(row(page, 'Keep me')).toBeVisible();
  await importFile(page, { ...planFile('Broken'), trip: {} });
  await expect(library(page).getByRole('alert')).toContainText('invalid plan');
  await expect(library(page).locator('li')).toHaveCount(1);
  await expect(page.getByRole('heading', { name: 'Keep me', exact: true })).toBeVisible();
  await library(page).getByRole('button', { name: 'Close My routes' }).click();
  await page.evaluate(() => {
    const put = IDBObjectStore.prototype.put;
    globalThis.restorePlanWrites = () => { IDBObjectStore.prototype.put = put; };
    IDBObjectStore.prototype.put = function () { throw new DOMException('Full', 'QuotaExceededError'); };
  });
  await toTrip(page);
  await expect(page.getByRole('button', { name: 'Download plan file', exact: true })).toBeVisible();
  await expect(page.locator('.map-note')).toContainText('Browser storage is full. Delete routes you do not need, then save again.');
  await saveButton(page).click();
  await expect(page.getByRole('button', { name: 'Download plan file', exact: true })).toBeVisible();
  await expect(saveButton(page)).toHaveAccessibleName('Save');
  await page.evaluate(() => globalThis.restorePlanWrites());
  await saveButton(page).click();
  await expect(saveButton(page)).toHaveAccessibleName('Saved');
  await expect(page.getByRole('button', { name: 'Download plan file', exact: true })).toHaveCount(0);
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Keep me', exact: true })).toBeVisible();
  await expect(page.getByRole('group', { name: 'Number of days' })).toContainText('days');
});

test('a new route is stored only at Save, with the name of the window, and a reload continues its changes', async ({ page }) => {
  await start(page);
  await expect(saveButton(page)).toBeDisabled();
  const canvas = page.locator('.maplibregl-canvas');
  for (const [fx, choice] of [[0.3, /Start here/], [0.7, /Finish here/]]) {
    const { x, y, width, height } = await canvas.boundingBox();
    await page.mouse.click(x + width * fx, y + height * 0.5);
    await page.getByRole('button', { name: choice }).click();
  }
  await expect(saveButton(page)).toBeEnabled();
  await expect.poll(() => records(page, 'drafts')).toHaveLength(1);
  await page.reload();
  await expect(saveButton(page)).toBeEnabled();
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeDisabled();
  expect(await records(page, 'routes')).toEqual([]);

  await saveButton(page).click();
  await expect(dialog(page).getByRole('heading')).toHaveText('Save route');
  const name = dialog(page).getByRole('textbox', { name: 'Name' });
  await expect(name).toBeFocused();
  await name.fill('');
  await expect(dialog(page).getByRole('button', { name: 'Save', exact: true })).toBeDisabled();
  await name.fill('Lake test');
  await name.press('Enter');
  await expect(saveButton(page)).toHaveAccessibleName('Saved');
  await expect(saveButton(page)).toBeDisabled();
  await expect(saveButton(page)).toBeFocused();
  await expect(page.getByRole('heading', { name: 'Lake test', exact: true })).toBeVisible();
  expect((await records(page, 'routes')).map(route => [route.name, route.trip.mode])).toEqual([['Lake test', 'route']]);
  expect(await records(page, 'drafts')).toEqual([]);

  await toTrip(page);
  await expect(saveButton(page)).toHaveAccessibleName('Save');
  await expect.poll(async () => (await records(page, 'drafts')).map(draft => draft.trip.mode)).toEqual(['trip']);
  await page.reload();
  await expect(page.getByRole('group', { name: 'Number of days' })).toContainText('days');
  await expect(saveButton(page)).toHaveAccessibleName('Save');
  expect((await records(page, 'routes'))[0].trip.mode).toBe('route');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(saveButton(page)).toHaveAccessibleName('Saved');
  await expect.poll(() => records(page, 'drafts')).toEqual([]);
});

test('a page that leaves in the task of its edits keeps the last edit in the draft, and a discard of that task deletes the draft', async ({ page }) => {
  /** Clicks the buttons in one task of the page and leaves the page in that task, to `url` or with a reload, with a
   * busy main thread while it goes: the page handles no event after the clicks. */
  const leaveAfter = async (url, ...buttons) => {
    const handles = await Promise.all(buttons.map(button => button.elementHandle()));
    await Promise.all([page.waitForEvent('load'), page.evaluate(async ([url, ...buttons]) => {
      for (const button of buttons) button.click();
      // The writes of the clicks start in microtasks.
      for (let i = 0; i < 50; i++) await null;
      if (url) location.assign(url); else location.reload();
      const end = performance.now() + 400;
      while (performance.now() < end);
    }, [url, ...handles]).catch(() => {})]);
    await expect(page.locator('main')).toHaveAttribute('aria-busy', 'false');
  };
  const oneDayMore = dayCount(page).getByRole('button', { name: 'One day more' });
  await start(page);
  await openLibrary(page);
  await importFile(page, planFile('First'));
  await library(page).getByRole('button', { name: 'Close My routes' }).click();
  await leaveAfter('planner.html?again#/planner', oneDayMore, oneDayMore, oneDayMore);
  await expect(dayCount(page)).toContainText('4 days');
  expect((await records(page, 'drafts')).map(draft => draft.trip.days)).toEqual([4]);
  await page.getByRole('button', { name: 'More', exact: true }).click();
  await leaveAfter(null, oneDayMore, page.getByRole('button', { name: 'Discard changes', exact: true }));
  await expect(page.getByRole('heading', { name: 'First', exact: true })).toBeVisible();
  await expect(dayCount(page)).toHaveText('1 day');
  await expect(saveButton(page)).toHaveAccessibleName('Saved');
  expect(await records(page, 'drafts')).toEqual([]);

  // The first edit of a new route: the draft is its only copy.
  await more(page, 'New route');
  await expect(page.getByRole('heading', { name: 'New route', exact: true })).toBeVisible();
  const { x, y, width, height } = await page.locator('.maplibregl-canvas').boundingBox();
  await page.mouse.click(x + width * 0.3, y + height * 0.5);
  await leaveAfter(null, page.getByRole('button', { name: /Start here/ }));
  await expect(saveButton(page)).toBeEnabled();
  expect((await records(page, 'drafts')).map(draft => draft.trip.points.map(point => point.kind))).toEqual([['start']]);
});

test('before another route opens, the question keeps the route at Cancel, deletes its draft at Discard, and stores it at Save', async ({ page }) => {
  await start(page);
  await openLibrary(page);
  await importFile(page, planFile('First'));
  await importFile(page, planFile('Second'));
  await row(page, 'First').getByRole('button', { name: /^First/ }).click();
  await expect(page.getByRole('heading', { name: 'First', exact: true })).toBeVisible();
  await toTrip(page);
  const openSecond = async () => {
    await openLibrary(page);
    await row(page, 'Second').getByRole('button', { name: /^Second/ }).click();
    await expect(dialog(page).getByRole('heading')).toHaveText('Save changes to ‘First’?');
    await expect(dialog(page).getByRole('button', { name: 'Save', exact: true })).toBeFocused();
  };
  const first = async () => (await records(page, 'routes')).find(route => route.name === 'First');

  await openSecond();
  await page.keyboard.press('Escape');
  await expect(dialog(page)).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'First', exact: true })).toBeVisible();
  await expect(saveButton(page)).toHaveAccessibleName('Save');

  await openSecond();
  await dialog(page).getByRole('button', { name: 'Discard', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Second', exact: true })).toBeVisible();
  expect((await first()).trip.mode).toBe('route');
  await expect.poll(() => records(page, 'drafts')).toEqual([]);

  await openLibrary(page);
  await row(page, 'First').getByRole('button', { name: /^First/ }).click();
  await expect(saveButton(page)).toHaveAccessibleName('Saved');
  await toTrip(page);
  await openSecond();
  await dialog(page).getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Second', exact: true })).toBeVisible();
  expect((await first()).trip.mode).toBe('trip');
  expect(await records(page, 'drafts')).toEqual([]);
});

test('"Save a copy…" stores the changes as a new route, and "Discard changes" has Undo', async ({ page }) => {
  await start(page);
  await openLibrary(page);
  await importFile(page, planFile('First'));
  await library(page).getByRole('button', { name: 'Close My routes' }).click();
  await toTrip(page);
  await more(page, 'Save a copy…');
  await expect(dialog(page).getByRole('heading')).toHaveText('Save a copy');
  await expect(dialog(page).getByRole('textbox', { name: 'Name' })).toHaveValue('First (copy)');
  await dialog(page).getByRole('button', { name: 'Save copy', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'First (copy)', exact: true })).toBeVisible();
  await expect(saveButton(page)).toHaveAccessibleName('Saved');
  await expect(page.getByRole('button', { name: 'More', exact: true })).toBeFocused();
  expect((await records(page, 'routes')).map(route => [route.name, route.trip.mode]).sort()).toEqual([['First (copy)', 'trip'], ['First', 'route']]);

  await toRoute(page);
  await more(page, 'Discard changes');
  await expect(page.getByRole('group', { name: 'Number of days' })).toContainText('days');
  await expect(saveButton(page)).toHaveAccessibleName('Saved');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(page.getByRole('group', { name: 'Number of days' })).toHaveText('1 day');
  await expect(saveButton(page)).toHaveAccessibleName('Save');
});


test('a new page continues the unsaved changes of a closed page on the stored route, and Undo goes back to the stored route', async ({ page, context }) => {
  await start(page);
  await openLibrary(page);
  await importFile(page, planFile('First'));
  await library(page).getByRole('button', { name: 'Close My routes' }).click();
  await toTrip(page);
  await expect.poll(async () => (await records(page, 'drafts')).map(draft => draft.trip.mode)).toEqual(['trip']);

  const next = await context.newPage();
  await start(next);
  // The draft stays with the page that writes it while that page is open.
  await expect(next.getByRole('group', { name: 'Number of days' })).toHaveText('1 day');
  await page.close();
  await next.reload();
  await expect(next.locator('main')).toHaveAttribute('aria-busy', 'false');
  await expect(next.getByRole('heading', { name: 'First', exact: true })).toBeVisible();
  await expect(next.getByRole('group', { name: 'Number of days' })).toContainText('days');
  await expect(saveButton(next)).toHaveAccessibleName('Save');
  await next.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(next.getByRole('group', { name: 'Number of days' })).toHaveText('1 day');
  await expect(saveButton(next)).toHaveAccessibleName('Saved');
  await expect.poll(() => records(next, 'drafts')).toEqual([]);
});

test('deleting a route in another tab leaves live edits in a separate draft that can be saved', async ({ page, context }) => {
  await start(page);
  await openLibrary(page);
  await importFile(page, planFile('First'));
  await library(page).getByRole('button', { name: 'Close My routes' }).click();
  await toTrip(page);
  const [{ id }] = await records(page, 'routes');
  await expect.poll(async () => (await records(page, 'drafts')).map(draft => draft.id)).toEqual([id]);

  const other = await context.newPage();
  await start(other);
  await openLibrary(other);
  await row(other, 'First').getByRole('button', { name: 'Delete', exact: true }).click();
  await expect.poll(async () => (await records(page, 'drafts')).filter(d => d.id !== id).map(d => d.trip.mode)).toEqual(['trip']);
  await library(other).getByRole('button', { name: 'Undo' }).click();
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeEnabled();
  await saveButton(page).click();
  const name = dialog(page).getByRole('textbox', { name: 'Name' });
  await name.fill('Edited');
  await name.press('Enter');
  await expect(saveButton(page)).toHaveAccessibleName('Saved');
  expect((await records(page, 'routes')).map(r => [r.name, r.trip.mode]).sort()).toEqual([['Edited', 'trip'], ['First', 'route']]);
});

test('the bar is one row of buttons at each width, with a short and a long title', async ({ page }) => {
  await start(page);
  /** The height of the bar in rows of its tallest button. */
  const rows = () => page.locator('.trip-bar').evaluate(bar => {
    const style = getComputedStyle(bar), inner = bar.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom);
    return inner / Math.max(...[...bar.querySelectorAll('button')].map(button => button.getBoundingClientRect().height));
  });
  for (const [name, widths] of [['Short', [1024]], ['From the Rhine valley over the Feldberg and the Belchen to the lakes of the southern Black Forest', [390, 760, 1024, 1280, 1440]]]) {
    await openLibrary(page);
    await importFile(page, planFile(name));
    await library(page).getByRole('button', { name: 'Close My routes' }).click();
    await expect(page.getByRole('heading', { name, exact: true })).toBeVisible();
    for (const width of widths) {
      await page.setViewportSize({ width, height: 800 });
      expect(await rows(), `${width} px`).toBeLessThan(2);
    }
  }
});
