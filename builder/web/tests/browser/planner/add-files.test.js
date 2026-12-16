import { readFileSync } from 'node:fs';
import { crc32, deflateRawSync, gzipSync } from 'node:zlib';
import { expect, test } from '@playwright/test';
import { initSync, obc_fit_write_course, obc_fit_write_ride } from '../../../src/lib/core/pkg/obc_builder_bridge.js';
import { drawnJpeg, photoFile } from './photos.js';

initSync({ module: readFileSync(new URL('../../../src/lib/core/pkg/obc_builder_bridge_bg.wasm', import.meta.url)) });

const start = Date.UTC(2026, 7, 1, 7) / 1000;
const line = (lon, n) => Array.from({ length: n }, (_, i) => [lon + i * 0.001, 47.9 + 0.001 * Math.sin(i / 5)]);

const gpx = (points, times) => `<?xml version="1.0"?><gpx><trk><trkseg>${points.map(([lon, lat], i) =>
  `<trkpt lat="${lat}" lon="${lon}"><ele>${400 + i}</ele>${times ? `<time>${new Date((times + i * 30) * 1000).toISOString()}</time>` : ''}</trkpt>`).join('')}</trkseg></trk></gpx>`;

function fit(points, t0) {
  const values = new Float64Array(points.length * 10).fill(NaN);
  points.forEach(([lon, lat], i) => values.set([t0 + i * 30, Math.round(lat * 1e6), Math.round(lon * 1e6), i ? 0 : 1], i * 10));
  return Buffer.from(obc_fit_write_ride('bike', values));
}

/** A FIT course with no waypoints; the points are microdegrees and metres. */
const course = points => Buffer.from(obc_fit_write_course('Course', Float64Array.from(points.flatMap(([lon, lat], i) => [Math.round(lat * 1e6), Math.round(lon * 1e6), 400 + i])), new Float64Array(0), [], 3600));

/** A ZIP file of deflated entries. */
function zip(parts) {
  const files = [], central = [];
  let offset = 0;
  for (const [name, data] of parts) {
    const path = Buffer.from(name), packed = deflateRawSync(data), local = Buffer.alloc(30), header = Buffer.alloc(46);
    local.writeUInt32LE(0x04034b50, 0);
    header.writeUInt32LE(0x02014b50, 0);
    for (const [b, at] of [[local, 4], [header, 6]]) {
      [[2, 0x0800], [4, 8]].forEach(([field, value]) => b.writeUInt16LE(value, at + field));
      [[10, crc32(data)], [14, packed.length], [18, data.length]].forEach(([field, value]) => b.writeUInt32LE(value, at + field));
      b.writeUInt16LE(path.length, at + 22);
    }
    header.writeUInt32LE(offset, 42);
    files.push(local, path, packed);
    central.push(header, path);
    offset += 30 + path.length + packed.length;
  }
  const directory = Buffer.concat(central), end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  [[8, parts.length], [10, parts.length]].forEach(([at, value]) => end.writeUInt16LE(value, at));
  [[12, directory.length], [16, offset]].forEach(([at, value]) => end.writeUInt32LE(value, at));
  return Buffer.concat([...files, directory, end]);
}

const files = [
  { name: 'ride.gpx', mimeType: 'application/gpx+xml', buffer: Buffer.from(gpx(line(8, 60), start)) },
  { name: 'route.gpx', mimeType: 'application/gpx+xml', buffer: Buffer.from(gpx(line(8.2, 80))) },
  { name: 'course.fit', mimeType: 'application/octet-stream', buffer: course(line(8.6, 40)) },
  { name: 'old.tcx', mimeType: 'application/xml', buffer: Buffer.from('<TrainingCenterDatabase/>') },
  { name: 'export.zip', mimeType: 'application/zip', buffer: zip([['activities/1.fit.gz', gzipSync(fit(line(8.4, 50), start + 86400))]]) },
];

async function open(page) {
  await page.goto('/planner.html#/routes');
  await page.getByRole('button', { name: 'Add files' }).click();
  await expect(page.getByRole('heading', { name: 'Add files' })).toBeVisible();
  await page.getByLabel('Choose files').setInputFiles(files);
  await expect(page.getByText('5 files read')).toBeVisible();
}

test('adds the rides and the routes of files and a ZIP file once, gives the reason for a file it cannot read, and marks the new ones', async ({ page }) => {
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await open(page);
  // Each file that can be read has a row with its form; a file with no times can only be a planned route.
  const forms = page.getByRole('dialog').getByRole('radio', { checked: true });
  await expect(forms).toHaveText(['Track', 'Planned route', 'Planned route', 'Track']);
  await expect(page.getByRole('radiogroup', { name: 'route: track or planned route' }).getByRole('radio', { name: 'Track' })).toBeDisabled();
  await expect(page.getByRole('listitem').filter({ hasText: 'old.tcx' })).toHaveCount(0);
  await expect(page.getByText('old.tcx is not readable: TCX files cannot be read. It is not added.')).toBeVisible();
  // A GPX file with times can also be a planned route.
  const form = page.getByRole('radiogroup', { name: 'ride: track or planned route' });
  await form.getByRole('radio', { name: 'Planned route' }).click();
  await expect(forms).toHaveText(['Planned route', 'Planned route', 'Planned route', 'Track']);
  await form.getByRole('radio', { name: 'Track', exact: true }).click();
  await expect(forms).toHaveText(['Track', 'Planned route', 'Planned route', 'Track']);
  // The window closes, and the new ones are on top of the list with the tag "New", the others still come in.
  await page.getByRole('button', { name: 'Add 4 to the library' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByRole('tab', { name: 'Planned 2' })).toHaveAttribute('aria-selected', 'true');
  const rows = page.locator('.list .row');
  await expect(rows).toHaveCount(2);
  await expect(rows.getByText('New', { exact: true })).toHaveCount(2);
  await page.getByRole('tab', { name: 'Recorded 2' }).click();
  await expect(rows.first().getByText('New', { exact: true })).toBeVisible();
  // The page of an entry takes its mark; a load of the app takes them all.
  await page.getByRole('tab', { name: 'Planned 2' }).click();
  await rows.first().click();
  const name = await rows.first().locator('.name').textContent();
  await page.getByRole('region', { name }).getByRole('link', { name }).click();
  await expect(page.getByRole('heading', { level: 1, name })).toBeVisible();
  await page.goBack();
  await expect(rows.getByText('New', { exact: true })).toHaveCount(1);
  await expect(rows.filter({ hasText: name })).not.toContainText('New');
  await page.reload();
  await expect(rows).toHaveCount(2);
  await expect(rows.getByText('New', { exact: true })).toHaveCount(0);

  await page.goto('/planner.html?cover=none');
  await page.waitForFunction(() => window.coverTest);
  const stored = await page.evaluate(async () => {
    const { library } = window.coverTest;
    return { rides: (await library.rides()).map(ride => ride.key), routes: (await library.routes()).map(route => [route.id.slice(0, 5), route.summary.days, route.trip.mode]) };
  });
  expect(stored).toEqual({ rides: ['20260801T070000Z', '20260802T070000Z'], routes: [['file-', 1, 'route'], ['file-', 1, 'route']] });

  await open(page);
  await expect(page.getByRole('dialog').getByText('in your library already')).toHaveCount(4);
  await expect(page.getByRole('button', { name: 'Add 0 to the library' })).toBeDisabled();
  expect(errors).toEqual([]);
});

test('adds the photos of a ride file to that ride, and names a photo that fits no ride', async ({ page }) => {
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.goto('/planner.html#/routes');
  const jpeg = await drawnJpeg(page);
  await page.getByRole('button', { name: 'Add files' }).click();
  // The ride starts at `start` and takes 1770 s.
  await page.getByLabel('Choose files').setInputFiles([files[0], photoFile(jpeg, 'top.jpg', start + 600), photoFile(jpeg, 'lake.jpg', start + 1200),
    photoFile(jpeg, 'home.jpg', start + 86_400)]);
  await expect(page.getByText('4 files read')).toBeVisible();
  await expect(page.getByRole('listitem').filter({ hasText: 'top.jpg' })).toContainText('photo of ride');
  await expect(page.getByRole('listitem').filter({ hasText: 'lake.jpg' })).toContainText('photo of ride');
  await expect(page.getByText('home.jpg fits no track. It is not added.')).toBeVisible();
  await page.getByRole('button', { name: 'Add 3 to the library' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);

  await page.goto('/planner.html?cover=none');
  await page.waitForFunction(() => window.coverTest);
  const photos = await page.evaluate(async () => (await window.coverTest.library.photos('20260801T070000Z')).map(photo => photo.time).sort());
  expect(photos).toEqual([start + 600, start + 1200]);
  expect(errors).toEqual([]);
});

test('uses the next matching ride or excludes the photo when its GPX is added as a planned route', async ({ page }) => {
  await page.goto('/planner.html#/routes');
  const jpeg = await drawnJpeg(page);
  await page.getByRole('button', { name: 'Add files' }).click();
  const backup = { name: 'backup.fit', mimeType: 'application/octet-stream', buffer: fit(line(8, 30), start + 300) };
  await page.getByLabel('Choose files').setInputFiles([files[0], backup, photoFile(jpeg, 'top.jpg', start + 60), photoFile(jpeg, 'lake.jpg', start + 600)]);
  const top = page.getByRole('listitem').filter({ hasText: 'top.jpg' });
  const lake = page.getByRole('listitem').filter({ hasText: 'lake.jpg' });
  const form = page.getByRole('radiogroup', { name: 'ride: track or planned route' });
  const ride = form.getByRole('radio', { name: 'Track', exact: true });
  const planned = form.getByRole('radio', { name: 'Planned route' });
  await expect(top).toContainText('photo of ride');
  await expect(lake).toContainText('photo of ride');
  await ride.press('ArrowRight');
  await expect(top).toContainText('fits no track');
  await expect(lake).toContainText('photo of backup');
  await expect(planned).toBeFocused();
  await expect(page.getByText('4 files read')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Add 3 to the library' })).toBeEnabled();
  await ride.click();
  await expect(top).toContainText('photo of ride');
  await expect(lake).toContainText('photo of ride');
  await expect(page.getByRole('button', { name: 'Add 4 to the library' })).toBeEnabled();
  await planned.click();
  await page.getByRole('button', { name: 'Add 3 to the library' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);

  await page.goto('/planner.html?cover=none');
  await page.waitForFunction(() => window.coverTest);
  const photos = await page.evaluate(async () => (await window.coverTest.library.photos('20260801T070500Z')).map(photo => photo.time));
  expect(photos).toEqual([start + 600]);
});

test('on a phone the file picker sits below the description', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/planner.html#/routes');
  await page.getByRole('button', { name: 'Add files' }).click();
  const text = await page.getByText(/^GPX and FIT files/).boundingBox();
  const button = await page.getByRole('button', { name: 'Choose files' }).boundingBox();
  expect(button.y).toBeGreaterThanOrEqual(text.y + text.height);
});
