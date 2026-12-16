import { defineConfig } from '@playwright/test';
import { loopbackPort } from '../../../../tools/loopback_port.mjs';

// The shipped planner build, served from loopback. `pretest:planner` points it at three hosts that
// do not exist, and the journey answers them in the page, so nothing leaves the machine.
const PORT = await loopbackPort('OBC_PLANNER_BROWSER_PORT');
// These run alone, after the others: the request budget counts route previews whose number follows the speed of a
// drag, and the share window of the route page draws a picture of the map before it shows its switches.
const ALONE = ['**/planner-requests.test.js', '**/route-page.test.js'];

export default defineConfig({
  testDir: 'planner',
  testMatch: '*.test.js',
  // One stored image for each screenshot on every system. A pixel differs when its colour moves more than the
  // threshold; the few pixels allowed take the edges that two rasterizers smooth differently, but not a lost mark.
  snapshotPathTemplate: '{testDir}/{testFileName}-snapshots/{arg}{ext}',
  expect: { toHaveScreenshot: { threshold: 0.2, maxDiffPixels: 50 } },
  timeout: 180_000,
  // Each test has its own browser context, so its storage and the requests it counts are its own; the static server
  // and the fixture catalog of a file keep no state.
  workers: 3,
  projects: [
    { name: 'parallel', testIgnore: ALONE },
    { name: 'alone', testMatch: ALONE, dependencies: ['parallel'], workers: 1 },
  ],
  retries: 0,
  forbidOnly: true,
  outputDir: '../../../../.artifacts/web-builder/planner',
  reporter: [
    ['list'],
    ['junit', { outputFile: '../../../../.artifacts/web-builder/planner-junit.xml' }],
  ],
  use: {
    browserName: 'chromium',
    baseURL: `http://127.0.0.1:${PORT}`,
    viewport: { width: 1440, height: 1100 },
    actionTimeout: 15_000,
    navigationTimeout: 15_000,
    screenshot: 'only-on-failure',
    trace: 'retain-on-failure',
  },
  webServer: {
    command: `python3 ../../../../tools/loopback_server.py ${PORT} ../../dist/planner`,
    url: `http://127.0.0.1:${PORT}/planner.html`,
    reuseExistingServer: false,
    timeout: 10_000,
  },
});
