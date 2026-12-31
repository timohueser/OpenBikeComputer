// Loads each build with a cold shader cache and warm tiles, and tests the ground for cliffs: node cold.mjs LOADS BUILD… (names in work/builds)
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import { readFileSync, rmSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { serve } from '../moving-power/rig/serve.mjs';
const { chromium } = createRequire(new URL('../../builder/web/tests/browser/package.json', import.meta.url))('playwright');
const here = fileURLToPath(new URL('.', import.meta.url)), [loads, ...builds] = process.argv.slice(2);
const { origin, close } = await serve(9542), lib = readFileSync(`${here}../moving-power/rig/page.js`, 'utf8');
const Q = 'lat=46.8160&lon=8.3850&height=1350&mode=fly&heading=80&pitch=-12&date=2026-08-15&time=15:00';
for (let i = 0; i < +loads; i++) for (const build of builds) {
    const dir = `${here}../work/profile-cold`;
    rmSync(dir, { recursive: true, force: true });
    execFileSync('cp', ['-Rc', `${here}../work/profile-seed`, dir]);
    const context = await chromium.launchPersistentContext(dir, { channel: 'chromium', headless: true, viewport: { width: 1512, height: 858 }, deviceScaleFactor: 2, args: ['--enable-webgpu-developer-features'] });
    const page = context.pages()[0] ?? await context.newPage(), t = Date.now();
    page.setDefaultTimeout(60000);
    try {
        await page.goto(`${origin}/${build}/trailview.html?${Q}`);
        await page.waitForFunction(() => window.trailView, null, { timeout: 60000 });
        await page.evaluate(lib);
        if (process.env.SETTLE) await page.waitForTimeout(+process.env.SETTLE); const found = await page.evaluate('(async () => { await trailView.waitForIdle(); return await cliffs(); })()');
        console.log(build, i, found.join(' '), `${Date.now() - t} ms`);
        if (found[0] > 60 || found[2] - found[1] < 20) { await page.screenshot({ path: `${here}../work/broken-${build}-${i}.png` }); }
    } catch (error) { console.log(build, i, String(error).slice(0, 200)); }
    await context.close();
}
rmSync(`${here}../work/profile-cold`, { recursive: true, force: true });
close();
