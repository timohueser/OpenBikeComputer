// One review in a real browser: a note, a drawn line, and the verdict reach the service with the
// marked picture. Playwright comes from the browser tests of the web app.

import assert from 'node:assert/strict';
import { mkdtempSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { environment, serve } from '../../src/local.mjs';

const browserTests = createRequire(new URL('../../../../builder/web/tests/browser/package.json', import.meta.url));
const { chromium } = (() => {
    try {
        return browserTests('@playwright/test');
    } catch {
        return createRequire(import.meta.url)('playwright');
    }
})();
const PIXEL = Uint8Array.from(atob('UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA=='), c => c.charCodeAt(0));

test('the owner marks a picture and asks for changes', async () => {
    const env = environment(mkdtempSync(join(tmpdir(), 'tune-hub-')));
    const { origin, close } = await serve(env);
    const call = async (role, method, path, body) => {
        const response = await fetch(origin + path, { method, headers: { authorization: `Basic ${btoa(`x:${role}`)}` }, body: body instanceof Uint8Array ? body : body && JSON.stringify(body) });
        assert.equal(response.status, 200, `${method} ${path}`);
        return response.json();
    };
    await call('agent', 'PUT', '/api/catalog', { regions: [], countries: [] });
    await call('owner', 'POST', '/api/units/task/shots/start', { title: 'Golden shots that moved', brief: 'Look at them.' });
    await call('agent', 'POST', '/api/units/task/shots/claim', { by: 'claude' });
    await call('agent', 'PUT', '/api/units/task/shots/rounds/1/one.webp', PIXEL);
    await call('agent', 'POST', '/api/units/task/shots/rounds', { by: 'claude', notes: 'One view moved.', images: [{ file: 'one.webp', name: 'Sedlo pass' }] });

    const browser = await chromium.launch({ executablePath: process.env.OBC_CHROMIUM || undefined });
    try {
        const page = await browser.newPage({ viewport: { width: 1000, height: 800 }, httpCredentials: { username: 'x', password: 'owner' } });
        await page.goto(`${origin}/#/task/shots/round/1`);
        const stage = page.locator('.stage');
        await stage.click({ position: { x: 300, y: 200 } });
        await page.getByLabel('Note 1', { exact: true }).fill('Pale rock here');
        await page.getByRole('button', { name: 'Draw' }).click();
        const box = await stage.boundingBox();
        await page.mouse.move(box.x + 500, box.y + 300);
        await page.mouse.down();
        await page.mouse.move(box.x + 600, box.y + 350, { steps: 4 });
        await page.mouse.up();
        await page.getByText('1 note and 1 line on 1 picture.').waitFor();
        await page.getByRole('button', { name: 'Request changes' }).click();
        await page.waitForURL(`${origin}/#/task/shots`);

        const { unit, rounds } = await call('agent', 'GET', '/api/units/task/shots');
        assert.equal(unit.status, 'changes');
        const marks = rounds[0].feedback.images['one.webp'];
        assert.equal(marks.pins.length, 1);
        assert.equal(marks.pins[0].text, 'Pale rock here');
        assert.ok(Math.abs(marks.pins[0].x - 300 / box.width) < 0.01, 'the pin is where the click was');
        assert.equal(marks.strokes.length, 1);
        const marked = await fetch(`${origin}/img/units/task/shots/rounds/1/${marks.marked}`, { headers: { authorization: `Basic ${btoa('x:agent')}` } });
        assert.match(marked.headers.get('content-type'), /^image\//);
    } finally {
        await browser.close();
        await close();
    }
});
