// Renders each frame of index.html to shots/NAME.png at device scale 2, and prints the words,
// fields and buttons of each of the three screens. Run: node builder/web/mocks/data-page/shoot.cjs
const { chromium } = require("playwright");
const path = require("node:path");

(async () => {
    const browser = await chromium.launch();
    const page = await browser.newPage({ viewport: { width: 1320, height: 900 }, deviceScaleFactor: 2 });
    const errors = [];
    page.on("console", (message) => message.type() === "error" && errors.push(message.text()));
    await page.goto(`file://${path.join(__dirname, "index.html")}`);
    await page.waitForFunction(() => document.querySelectorAll(".mark").length > 0);
    for (const frame of await page.locator(".frame[data-shot]").all()) {
        const name = await frame.getAttribute("data-shot");
        await frame.screenshot({ path: path.join(__dirname, "shots", `${name}.png`) });
    }
    const counts = await page.evaluate(() =>
        ["screen-data", "screen-bake", "screen-releases"].map((shot) => {
            const main = document.querySelector(`[data-shot="${shot}"] main`);
            return {
                shot,
                words: main.innerText.split(/\s+/).filter((word) => /[A-Za-z]/.test(word)).length,
                fields: main.querySelectorAll("input, .combo").length,
                buttons: main.querySelectorAll("button").length,
            };
        }),
    );
    console.log(JSON.stringify(counts));
    if (errors.length) console.error(errors.join("\n"));
    await browser.close();
    process.exit(errors.length ? 1 : 0);
})();
