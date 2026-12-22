import { expect, test } from '@playwright/test';

test('the demo downloads at the first press, which then acts on the device', async ({ page }) => {
  const demo = [];
  page.on('request', request => { if (/obc-web-demo/.test(request.url())) demo.push(request.url()); });
  await page.goto('/', { waitUntil: 'networkidle' });
  await expect(page.locator('#device_poster')).toBeVisible();
  await expect(page.getByText('Press to start')).toBeVisible();
  expect(demo).toEqual([]);

  await page.getByRole('button', { name: /Quick settings/ }).click();
  await page.waitForFunction(() => window.wasmBindings?.obc_demo_state() === 'QuickDrawer');
  await expect(page.locator('#device_poster')).toBeHidden();
  await expect(page.locator('#loading_text')).toBeHidden();
  expect(demo).toHaveLength(2);
});

test('a key on the device and a link to a part start the demo', async ({ page }) => {
  await page.goto('/');
  await page.locator('#device_stage').press('q');
  await page.waitForFunction(() => window.wasmBindings?.obc_demo_state() === 'QuickDrawer');

  await page.goto('about:blank');
  await page.goto('/#demo/peaks');
  await expect(page.locator('#step_label')).toContainText('Stopped for a look around');
  // The link gives the keyboard no control of the device: an arrow key scrolls the page.
  await page.keyboard.press('ArrowDown');
  await expect(page.locator('#step_label')).toContainText('Hold Back for the menu');
});

test('the keyboard starts the demo from a device control, and a copy does not', async ({ page }) => {
  await page.goto('/');
  await page.locator('#device_stage').press('Control+c');
  await expect(page.locator('#tour_card')).toHaveAttribute('data-mode', 'resting');
  await page.getByRole('button', { name: 'Back', exact: true }).press('Enter');
  await page.waitForFunction(() => window.wasmBindings?.obc_demo_state() === 'Statistics');
  await page.getByRole('button', { name: 'Back', exact: true }).press('Enter');
  await page.waitForFunction(() => window.wasmBindings.obc_demo_state() === 'Map');
});

test('a demo that cannot load says so, keeps the picture and starts at the next try', async ({ page }) => {
  await page.route(/obc-web-demo.*\.wasm$/, route => route.abort(), { times: 1 });
  await page.goto('/');
  await page.getByRole('button', { name: 'Start the demo' }).click();
  await expect(page.locator('#step_label')).toContainText('could not load');
  await expect(page.locator('#device_poster')).toBeVisible();
  await page.getByRole('button', { name: 'Try again' }).click();
  await expect(page.locator('#tour_card')).toHaveAttribute('data-mode', 'live');
});
