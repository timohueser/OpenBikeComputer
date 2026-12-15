// The journeys of the measurement run. A journey is a list of phases on one page of a fresh browser.
import { denseRoutes, fill, gpxRide } from '../planner/library.js';

/** The area of the release of the capture, Central Switzerland, and a library a rider fills in some years. */
const AREA = [7.6, 46.47, 8.95, 47.25];
const LIBRARY = { routes: denseRoutes(300, AREA), rides: [gpxRide([8.3, 46.9], 1500)] };

const PAGES = {
  planner: { hash: '#/planner', controls: page => page.getByLabel('Find a place or ask about the route'), map: page => page.locator('.map-area .maplibregl-canvas') },
  routes: { hash: '#/routes', controls: page => page.getByRole('searchbox', { name: 'Search your routes' }), map: page => page.locator('.routes-map .maplibregl-canvas') },
  explore: { hash: '#/explore', controls: page => page.getByRole('combobox', { name: 'Say what you want' }), map: page => page.locator('.routes-map .maplibregl-canvas') },
};

/** A clean direct visit, an immediate reload, then two rounds through the other pages by the links of the top bar. */
const visit = first => async ({ page, phase, emptyCache, address }) => {
  await fill(page, address, LIBRARY);
  await emptyCache();
  const reach = name => ({ controls: PAGES[name].controls(page), map: PAGES[name].map(page) });
  await phase(`${first} cold`, () => page.goto(address + PAGES[first].hash, { waitUntil: 'commit' }), { cache: 'cold', reach: reach(first) });
  await phase(`${first} reload`, () => page.reload({ waitUntil: 'commit' }), { cache: 'warm, reload', reach: reach(first) });
  const others = Object.keys(PAGES).filter(name => name !== first);
  for (const round of [1, 2]) for (const name of [...others, first]) {
    const link = page.getByRole('navigation', { name: 'Pages' }).getByRole('link', { name: name[0].toUpperCase() + name.slice(1) });
    await phase(`${first} round ${round}: to ${name}`, null, { press: link, cache: round === 1 && name !== first ? 'warm, first time on this page' : 'warm', reach: reach(name) });
  }
};

/** The pinned Explore view around Engelberg: small enough for day results, also at the width of a phone. */
const DAY_VIEW = '#/explore?view=8.25,46.95,8.45,47.08';

/** Planning: a callout, a start and a finish, a dragged finish, undo, another activity, then a look around and highlighted places. */
async function plan({ page, phase, address }) {
  const canvas = PAGES.planner.map(page), probes = { map: canvas };
  const at = async (fx, fy) => {
    const { x, y, width, height } = await canvas.boundingBox();
    return [x + width * fx, y + height * fy];
  };
  const drag = async (from, to, steps = 8) => {
    await page.mouse.move(...from);
    await page.mouse.down();
    await page.mouse.move(...to, { steps });
    // A held pointer throws nothing: the map stops where it was let go, the same in every run.
    await page.waitForTimeout(200);
    await page.mouse.up();
  };
  const callout = page.getByRole('dialog', { name: 'Map details' });
  const choose = async (fx, fy, choice) => {
    await page.mouse.click(...await at(fx, fy));
    await page.getByRole('button', { name: choice }).click();
  };

  await phase('plan: cold', () => page.goto(address + PAGES.planner.hash, { waitUntil: 'commit' }), { cache: 'cold', reach: { controls: PAGES.planner.controls(page), map: canvas } });
  await phase('plan: open the map callout', async () => page.mouse.click(...await at(0.3, 0.5)), { probes: { callout: page.locator('.map-area') }, service: ['reverse'] });
  await phase('plan: set the start', null, { press: callout.getByRole('button', { name: /Start here/ }), probes });
  await phase('plan: set the finish', () => choose(0.7, 0.45, /Finish here/), { probes, service: ['route'] });
  await phase('plan: drag the finish', async () => {
    const { x, y, width, height } = await page.getByRole('button', { name: /^Finish:/ }).boundingBox();
    // Two steps: the router is asked on the way, and each place on the way is a question the capture must hold.
    await drag([x + width / 2, y + height / 2], [x + width / 2 - 60, y + height / 2 + 40], 2);
  }, { probes, service: ['route'] });
  await phase('plan: undo', null, { press: page.getByRole('button', { name: 'Undo', exact: true }), probes, service: ['route'] });
  await phase('plan: switch the activity', async () => {
    await page.getByRole('button', { name: /^Route preferences:/ }).click();
    await page.getByRole('combobox', { name: 'Activity' }).click();
    await page.getByRole('option', { name: /Gravel/ }).click();
  }, { probes, service: ['route'] });
  // The look around comes last: the questions to the router above start from the view of the visit, the same in every run.
  await phase('plan: pan out and back', async () => {
    await drag(await at(0.5, 0.5), await at(0.2, 0.4));
    await drag(await at(0.5, 0.5), await at(0.8, 0.6));
  }, { probes });
  // The contour lines change their step with the zoom: three levels in pass their thresholds, and three levels out come back.
  // The keys of the map, each after the one before has come to rest: a wheel zooms by its speed, another way in every run.
  for (const name of ['in', 'out']) {
    const key = page.getByRole('button', { name: `Zoom ${name}`, exact: true });
    await phase(`plan: zoom ${name}`, async () => { for (let level = 0; level < 3; level++) { await key.click(); await page.waitForTimeout(1500); } }, { probes });
  }
  await phase('plan: highlight a kind of place', async () => {
    await page.getByRole('button', { name: 'Kinds of places' }).click();
    await page.getByRole('button', { name: 'Highlight Water' }).click();
  }, { probes });
}

/** The library: a dense list, a filter that changes the rows in view and its clearing, a selected row with its card, and a recorded ride. */
async function library({ page, phase, emptyCache, address }) {
  await fill(page, address, LIBRARY);
  await emptyCache();
  const search = PAGES.routes.controls(page), map = PAGES.routes.map(page), row = page.getByRole('button', { name: /^Route 002/ }), list = page.getByRole('list');
  await phase('library: cold, 300 routes', () => page.goto(address + PAGES.routes.hash, { waitUntil: 'commit' }), { cache: 'cold', reach: { controls: search, results: row, map } });
  await phase('library: filter', () => search.pressSequentially('Route 29'), { probes: { list } });
  await phase('library: clear the filter', async () => { for (let key = 0; key < 8; key++) await search.press('Backspace'); }, { probes: { list } });
  await phase('library: select a row', null, { press: row, probes: { map } });
  await phase('library: close the card', () => page.keyboard.press('Escape'), { probes: { map } });
  await phase('library: recorded rides', null, { press: page.getByRole('tab', { name: /^Recorded/ }), probes: { map } });
  await phase('library: open the ride', null, { press: page.getByRole('button', { name: /^Recorded ride/ }), probes: { map } });
}

/** Explore: day results of a pinned view, a row with its card and its line on the map, filters, an activity, a long trail. */
async function explore({ page, phase, line, address }) {
  const map = PAGES.explore.map(page), rows = page.locator('.cards > .list .row'), probes = { list: page.locator('.cards'), map };
  await phase('explore: cold, day results', () => page.goto(address + DAY_VIEW, { waitUntil: 'commit' }), { cache: 'cold', reach: { controls: PAGES.explore.controls(page), results: page.getByRole('radio', { name: /^All \d/ }), map } });
  await phase('explore: all results', null, { press: page.getByRole('radio', { name: /^All \d/ }), probes });
  await phase('explore: open a card', null, { press: rows.first(), probes, service: ['pictures', 'facts'] });
  await phase('explore: close the card', () => page.keyboard.press('Escape'), { probes });
  // The optional details two seconds late: the first answer on the screen must not wait for them.
  const usual = line.delays;
  line.delays = { ...usual, pictures: 2000, facts: 2000 };
  // The line is the run's: a journey that stops here must not leave the next sample late.
  try {
    await phase('explore: open another card, details 2 s late', null, { press: rows.nth(1), probes, service: ['pictures', 'facts'] });
  } finally {
    line.delays = usual;
  }
  await phase('explore: close the card again', () => page.keyboard.press('Escape'), { probes });
  await phase('explore: filter by shape', async () => {
    await page.locator('.search-bar [data-slot="hike"]').click();
    await page.locator('#search-panel').getByRole('button', { name: /^Shape/ }).click();
    await page.getByRole('button', { name: 'There and back', exact: true }).click();
    await page.keyboard.press('Escape');
  }, { probes });
  await phase('explore: clear the search', null, { press: page.getByRole('button', { name: 'Clear the search' }), probes });
  await phase('explore: switch to cycling', null, { press: page.getByRole('radio', { name: 'Cycling' }), probes, service: ['routes', 'facts'] });
  await phase('explore: switch to hiking', null, { press: page.getByRole('radio', { name: 'Hiking' }), probes });
  await phase('explore: long trails', null, { press: page.getByRole('tab', { name: /^Long trails/ }), probes, service: ['trails'] });
  await phase('explore: open a long trail', null, { press: rows.first(), probes, service: ['trail', 'pictures'] });
}

export const JOURNEYS = {
  'visit-planner': visit('planner'),
  'visit-routes': visit('routes'),
  'visit-explore': visit('explore'),
  plan, library, explore,
};
