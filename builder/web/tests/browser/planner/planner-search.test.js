import { expect, test } from '@playwright/test';
import { CORS_PREFLIGHT, stubHosts } from './stubs.js';

const FOUNTAIN = { source: 'n/1', name: 'Brunnen am Markt', kind: 'drinking_water', lon: 8.12, lat: 47.001, precision: 'place', distance: 1 };
/** The request that the query model reads in the sentence of this test. */
const READ = { 'drinking water in the middle of day 1': { type: 'places', what: ['drinking_water'], where: { day: 1, part: 'middle' } } };

const ENGEL = { source: 'n100', name: 'Engel', kind: 'hotel', precision: 'place', lon: 7.88, lat: 48, city: 'Freiburg' };
const ENGELBERG = { source: 'n28', name: 'Engelberg', kind: 'village', precision: 'place', lon: 7.9, lat: 48 };
const detailsOf = ({ source, lon, lat }) => ({ q: '', source, view: [lon - .01, lat - .01, lon + .01, lat + .01] });

// A pause while typing can request suggestions before Enter submits the search.
async function submittedSearch(page, answer) {
  await stubHosts(page);
  await page.route('**/query', route => {
    const request = route.request();
    if (request.method() === 'OPTIONS') return route.fallback();
    const input = request.postDataJSON();
    if (input.suggest || input.source) return route.fallback();
    return route.fulfill({ ...CORS_PREFLIGHT, status: 200, json: answer(input) });
  });
}

async function liveSearch(page, suggest) {
  const sent = [];
  await stubHosts(page);
  await page.route('**/query', async route => {
    const request = route.request();
    if (request.method() === 'OPTIONS') return route.fulfill(CORS_PREFLIGHT);
    const input = request.postDataJSON();
    sent.push(input);
    if (input.source) return route.fallback();
    const json = input.suggest ? { results: await suggest(input.suggest), attribution: ['OSM contributors'] }
      : { type: 'places', request: { type: 'place', name: input.q }, results: [{ ...ENGEL, distance: 1 }] };
    return route.fulfill({ ...CORS_PREFLIGHT, status: 200, json });
  });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/planner.html#/planner');
  await expect(page.locator('main')).toHaveAttribute('aria-busy', 'false');
  await expect(page.getByLabel('Route map')).toHaveAttribute('aria-busy', 'false');
  return { sent, field: page.getByRole('combobox', { name: 'Find a place or ask about the route' }) };
}

test('typing sends only the words and coarse view, and Enter opens the chosen place without changing the route', async ({ page }) => {
  const { field, sent } = await liveSearch(page, text => text === 'Engelb' ? [ENGELBERG] : [ENGEL, ENGELBERG]);
  const plan = { format: 'openbikecomputer-plan', version: 1, name: PLAN.name, trip: PLAN.trip };
  await page.getByLabel('Import plan or GPX files').setInputFiles({ name: 'tour.obcplan', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(plan)) });
  const distance = page.locator('[aria-label="Whole plan"] dd').first();
  await expect(distance).toHaveText('15.2 km');
  const pins = page.locator('.planner-map-pin.start, .planner-map-pin.finish');
  await expect(pins).toHaveCount(2);
  const positions = () => pins.evaluateAll(pins => pins.map(pin => pin.style.transform));
  const before = await positions();

  const village = page.getByRole('option', { name: /^Engelberg/ });
  await field.pressSequentially('Engelb');
  await expect(village).toBeVisible();
  await field.press('Backspace');
  await expect(page.getByRole('option', { name: /^Engel.*Freiburg/ })).toBeVisible();
  await expect(field).toHaveValue('Engel');
  const view = sent[0].view.map(n => Number(n.toFixed(2)));
  expect(view).toHaveLength(4);
  expect(sent).toEqual([{ suggest: 'Engelb', view }, { suggest: 'Engel', view }]);
  expect(await positions()).toEqual(before);
  await field.press('ArrowUp');
  await expect(village).toHaveAttribute('aria-selected', 'true');
  await expect(field).toHaveAttribute('aria-activedescendant', await village.getAttribute('id'));
  const villageIcon = await village.locator('path').getAttribute('d');
  await field.press('Enter');
  await expect(page.getByRole('dialog', { name: 'Map details' })).toContainText('Engelberg');
  await expect(page.locator('.planner-map-pin.place path')).toHaveAttribute('d', villageIcon);
  await expect(page.getByRole('dialog', { name: 'Map details' }).locator('.place-icon path')).toHaveAttribute('d', villageIcon);
  await expect.poll(() => sent.slice(2)).toEqual([detailsOf(ENGELBERG)]);
  await expect(distance).toHaveText('15.2 km');
});

test('search pins match the list, including a place without a category', async ({ page }) => {
  const forest = { ...ENGEL, kind: 'forest', name: 'Engelwald' };
  await submittedSearch(page, ({ q }) => ({ type: 'places', request: { type: 'place', name: q },
    results: [ENGELBERG, forest].map(place => ({ ...place, distance: 1 })) }));
  await openPlan(page);
  const field = page.getByRole('combobox', { name: 'Find a place or ask about the route' });
  await field.fill('Engel');
  await field.press('Enter');
  for (const { name } of [ENGELBERG, forest]) {
    const icon = page.locator('.place-row').filter({ hasText: name }).locator('.place-icon');
    const pin = page.locator(`.planner-map-pin.place[aria-label="${name}"]`);
    await expect(pin.locator('path')).toHaveAttribute('d', await icon.locator('path').getAttribute('d'));
    if (name === ENGELBERG.name) await expect(pin).toHaveCSS('background-color', await icon.evaluate(el => getComputedStyle(el).backgroundColor));
  }
});

test('Enter without a selection submits the original words whether suggestions are ready or pending', async ({ page }) => {
  const slow = Promise.withResolvers();
  const { field, sent } = await liveSearch(page, text => text === 'Engel' ? slow.promise : [ENGELBERG]);
  await field.fill('Engel');
  await expect.poll(() => sent[0]?.suggest).toBe('Engel');
  await field.press('Enter');
  await expect(page.locator('.results')).toContainText('Engel');
  await field.fill('Engelb');
  await expect(page.getByRole('option', { name: /^Engelberg/ })).toBeVisible();
  slow.resolve([ENGEL]);
  await field.press('Enter');
  await expect(page.locator('[data-slot="find"] b')).toHaveText('Engelb');
  expect(sent.map(({ suggest, q }) => [suggest, q])).toEqual([
    ['Engel', undefined], [undefined, 'Engel'], ['Engelb', undefined], [undefined, 'Engelb'],
  ]);
  await expect(page.getByRole('dialog', { name: 'Map details' })).toHaveCount(0);
});

test.describe('suggestions on a narrow touch screen', () => {
  test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });
  test('a tap completes just the locality and distinguishes a street from an exact house', async ({ page }) => {
    const town = { ...ENGELBERG, source: 'n27', name: 'Brunnen' };
    const street = { source: 's10', name: 'Kaiser-Joseph-Straße', kind: 'street', precision: 'street', lon: 7.85, lat: 47.99, city: 'Freiburg' };
    const house = { source: 'w123', name: 'Kaiser-Joseph-Straße 12', kind: 'address', precision: 'house', lon: 7.851, lat: 47.991, city: 'Freiburg' };
    const rows = { Brun: [town], [street.name + ' 77']: [street], [house.name]: [house] };
    const { field, sent } = await liveSearch(page, text => rows[text] ?? []);
    const details = page.getByRole('dialog', { name: 'Map details' });
    await field.tap();
    await page.keyboard.insertText('restaurants in Brun open now');
    await page.getByRole('option', { name: /^Brunnen/ }).tap();
    await expect(field).toHaveValue('restaurants in Brunnen open now');
    await expect(details).toHaveCount(0);

    await field.fill(street.name + ' 77');
    await page.getByRole('option', { name: /^Kaiser-Joseph-Straße.*street/i }).tap();
    await expect(details).toContainText('Street location only');
    await expect(page.locator('.planner-map-pin.place.selected')).toHaveAttribute('data-marker', 'street');
    await details.getByRole('button', { name: 'Close' }).tap();
    await field.fill(house.name);
    await page.getByRole('option', { name: /^Kaiser-Joseph-Straße 12/ }).tap();
    await expect(details).toContainText(house.name);
    await expect(page.locator('.planner-map-pin.place.selected')).toHaveAttribute('data-marker', 'address');
    await expect.poll(() => sent.filter(input => !input.suggest)).toEqual([detailsOf(house)]);
  });
});

test('a partial search can be corrected in place without exposing normalized tokens', async ({ page }) => {
  const sent = [];
  await submittedSearch(page, ({ q }) => {
    sent.push(q);
    const request = { type: 'places', what: ['cafe'], ...q.endsWith('x') ? { ignored: ['1'] } : { where: { day: 1, before: { day: 1, part: 'middle' } } } };
    return { type: 'places', request, results: [] };
  });
  await openPlan(page);
  const field = page.getByRole('combobox', { name: 'Find a place or ask about the route' });
  const q = 'coffee first half day one';
  await field.fill(q + 'x');
  await field.press('Enter');
  await expect(page.locator('.results')).toContainText('Only part of your search was understood.');
  await expect(field).toHaveValue(q + 'x');
  await field.press('Backspace');
  await field.press('Enter');
  await expect(page.locator('[data-slot="where"] b')).toHaveText('First half of Day 1');
  await expect(page.locator('.results')).not.toContainText('Only part of your search was understood.');
  await expect(field).toHaveValue(q);
  await field.press('Tab');
  await expect(field).not.toBeFocused();
  expect(sent).toEqual([q + 'x', q]);
});

test('the planner search: a sentence marks its words, and Enter puts what the model read in Find, Where and When', async ({ page }) => {
  const errors = [], sent = [];
  page.on('pageerror', error => errors.push(error.message));
  await submittedSearch(page, input => {
    sent.push([input.q, input.request]);
    return { type: 'places', request: input.request ?? READ[input.q], results: [FOUNTAIN] };
  });
  await page.goto('/planner.html#/planner');
  // The side panel takes no input until the planner has loaded.
  await expect(page.locator('main')).toHaveAttribute('aria-busy', 'false');
  const field = page.getByRole('combobox', { name: 'Find a place or ask about the route' });
  const slot = id => page.locator(`[data-slot="${id}"] b`);

  // The words stay in the field while the rider types; the words in progress get their mark at Enter.
  await field.pressSequentially('drinking water in the middle of day 1');
  await expect(page.locator('.mirror .m-value')).toHaveText(['drinking water', 'middle']);
  await field.press('Enter');
  await expect(slot('find')).toHaveText('Drinking water');
  await expect(slot('where')).toHaveText('Middle of Day 1');
  await expect(slot('when')).toHaveText('Any time');
  await expect(field).toHaveValue('drinking water in the middle of day 1');
  await expect(field).toHaveAttribute('aria-expanded', 'false');
  await expect(page.locator('.results')).toContainText('Brunnen am Markt');

  // A sentence of only an area or a time changes its slot with no model, and so does a panel.
  await field.fill('open now');
  await field.press('Enter');
  await expect(slot('when')).toHaveText('Open now');
  await page.setViewportSize({ width: 1280, height: 850 });
  await page.locator('[data-slot="find"]').click();
  // Both resize handles cross the wide panel. Its controls must own the pointer there.
  const sidebar = await page.getByLabel('Sidebar width').boundingBox();
  const elevation = await page.getByLabel('Elevation height').boundingBox();
  await expect.poll(() => page.locator('#search-panel').evaluate((panel, [x, y]) =>
    [[x, y - 24], [x + 24, y]].every(([left, top]) => panel.contains(document.elementFromPoint(left, top))),
    [sidebar.x, elevation.y])).toBe(true);
  await page.getByRole('button', { name: 'Food', exact: true }).click();
  await expect(slot('find')).toHaveText('Food');
  const where = { day: 1, part: 'middle' }, now = { now: true };
  await expect.poll(() => sent).toEqual([
    ['drinking water in the middle of day 1', undefined],
    ['drinking water in the middle of day 1', { type: 'places', what: ['drinking_water'], where, open: now }],
    ['drinking water in the middle of day 1', { type: 'places', what: ['food'], where, open: now }],
  ]);
  // In a short window the open panel ends over the bottom of the page. The panel of "Find" is wider than the side panel.
  await page.setViewportSize({ width: 1280, height: 600 });
  const panel = page.locator('#search-panel');
  await expect(panel.getByRole('button', { name: 'Done' })).toBeInViewport({ ratio: 1 });
  expect((await panel.boundingBox()).width).toBeGreaterThan((await page.locator('.search-bar').boundingBox()).width);
  expect(errors).toEqual([]);
});

// A plan of two days with drawn legs, so its line needs no routing request: 15.2 km along the parallel 47.
const PLAN = {
  id: 'two', name: 'Two days', updatedAt: 0, summary: null,
  trip: { mode: 'trip', bike: 'touring', days: 2, daysSet: true, routeOrder: ['night-1'], points: [
    { id: 'start', kind: 'start', label: 'Freiburg', coordinate: [8, 47] },
    { id: 'night-1', kind: 'night', night: 1, label: 'Inn', coordinate: [8.1, 47], leg: 'drawn', drawn: [[8.05, 47, 500], [8.1, 47, 600]] },
    { id: 'finish', kind: 'finish', label: 'Konstanz', coordinate: [8.2, 47], leg: 'drawn', drawn: [[8.15, 47, 500], [8.2, 47, 400]] },
  ] },
};
async function openPlan(page) {
  await page.goto('/planner.html?cover=none');
  await page.waitForFunction(() => window.coverTest);
  await page.evaluate(async record => {
    const { library } = window.coverTest;
    await library.saveRoute(record);
    await library.setState('active', record.id);
  }, PLAN);
  await page.goto('/planner.html#/planner');
  await expect(page.locator('main')).toHaveAttribute('aria-busy', 'false');
}

test('switches the same search from the finish circle to the final section and back', async ({ page }) => {
  const sent = [];
  const lookup = { type: 'places', what: ['restaurant'], where: { scope: 'route', part: 'end' } };
  await submittedSearch(page, input => {
    sent.push(input.request);
    const asked = input.request ?? lookup;
    const section = asked.where.section;
    const result = { ...FOUNTAIN, name: section ? 'Adler' : 'Sonne', kind: 'restaurant', distance: .45,
      position: { along: 14, distance: .18 } };
    const area = section ? { widths: [.5], area: 'Last section' }
      : { endpoint: { coordinate: [8.2, 47], radius: 1 }, area: 'Within 1 km of the route end' };
    return { type: 'places', request: asked, results: [result], ...area };
  });
  await openPlan(page);
  const field = page.getByRole('combobox', { name: 'Find a place or ask about the route' });
  await field.fill('restaurants at the end');
  await field.press('Enter');
  const row = page.locator('.results .place-row');
  await expect(row).toContainText('450 m');
  expect(sent).toEqual([undefined]);
  const near = page.getByRole('radio', { name: 'Near finish' });
  await expect(near).toBeChecked();
  await page.getByRole('radio', { name: 'Last 3 km' }).click();
  await expect(row).toContainText('Adler');
  await expect(row).toContainText('180 m off');
  await near.click();
  await expect(row).toContainText('Sonne');
  expect(sent).toEqual([undefined, { ...lookup, where: { ...lookup.where, section: true } }, lookup]);
});

// A popup may schedule a pan on the frame after a flight ends.
const camera = page => page.evaluate(async () => {
  const map = window.plannerMap;
  for (let still = 0; still < 2;) {
    await new Promise(resolve => requestAnimationFrame(resolve));
    still = map.isMoving() ? 0 : still + 1;
  }
  return [...map.getCenter().toArray(), map.getZoom()].map(value => Number(value.toFixed(6)));
});

test('the rider keeps the latest search view, even after selecting another place, until the next search', async ({ page }) => {
  const sent = [];
  await submittedSearch(page, ({ q }) => {
    sent.push(q);
    const place = { ...FOUNTAIN, name: q, source: q === 'Alpha' ? 'n/1' : 'n/2', lon: q === 'Alpha' ? 8.55 : 9.3, lat: 48.2 };
    return { type: 'places', request: { type: 'place', name: q }, results: [place] };
  });
  await openPlan(page);
  const field = page.getByRole('combobox', { name: 'Find a place or ask about the route' });
  const close = () => page.getByRole('button', { name: 'Clear the search' }).click();
  const row = page.locator('.results .place-row');
  async function find(name) {
    await field.fill(name);
    await field.press('Enter');
    await expect(row).toContainText(name);
  }

  const route = await camera(page);
  // Interrupt the flight on the first frame, while the popup is waiting to pan to its destination.
  await find('Alpha');
  const interrupted = await row.evaluate(async row => {
    row.click();
    await new Promise(resolve => requestAnimationFrame(resolve));
    const map = window.plannerMap;
    if (!map.isMoving()) throw new Error('Expected a flight to the search result');
    document.querySelector('[aria-label="Zoom in"]').click();
    return map.getCenter().toArray().map(value => Number(value.toFixed(6)));
  });
  const zoomed = await camera(page);
  expect(zoomed.slice(0, 2)).toEqual(interrupted);
  await close();
  expect(await camera(page)).toEqual(zoomed);

  await find('Alpha');
  await row.click();
  const first = await camera(page);
  await page.locator('.maplibregl-canvas').hover({ position: { x: 80, y: 120 } });
  await page.mouse.wheel(0, -300);
  await expect(page.getByRole('button', { name: 'Search this map view' })).toBeVisible();
  expect((await camera(page))[2]).toBeGreaterThan(first[2]);
  expect(sent).toEqual(['Alpha', 'Alpha']);
  await find('Beta');
  await row.click();
  const second = await camera(page);
  expect(second[0]).toBeCloseTo(9.3, 1);
  expect(second[2]).toBe(first[2]);
  await close();
  expect(await camera(page)).toEqual(second);

  await find('Alpha');
  await row.click();
  expect(await camera(page)).toEqual(first);
  await close();
  expect(await camera(page)).toEqual(route);
});

test('the shortcut focuses only a visible planner field and leaves slash to the visible page', async ({ page }) => {
  await stubHosts(page);
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await openPlan(page);
  const field = page.locator('.planner-query [role="combobox"]');
  const hint = page.locator('.planner-query .say kbd');
  await expect(hint).toBeVisible();
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(hint).toBeHidden();
  await page.setViewportSize({ width: 1440, height: 1100 });

  const map = page.locator('.maplibregl-canvas');
  await map.focus();
  await expect(map).toBeFocused();
  const queries = [];
  page.on('request', request => { if (request.url().endsWith('/query')) queries.push(request.url()); });
  await page.keyboard.press('ControlOrMeta+k');
  await expect(field).toBeFocused();
  await expect(hint).toBeHidden();
  await expect(field).toHaveAttribute('aria-expanded', 'true');
  await page.keyboard.type('water');
  await page.keyboard.press('Escape');
  await expect(field).toHaveAttribute('aria-expanded', 'false');
  await expect(field).toHaveValue('water');
  expect(queries).toEqual([]);

  // A hidden input cannot take focus even when its handler cancels the key. Check both outcomes.
  const unhandled = async (from, key) => {
    await from.focus();
    expect(await from.evaluate((node, key) => node.dispatchEvent(new KeyboardEvent('keydown', {
      key, bubbles: true, cancelable: true, ...(key === '/' ? {} : navigator.platform.startsWith('Mac') ? { metaKey: true } : { ctrlKey: true }),
    })), key)).toBe(true);
    await expect(from).toBeFocused();
  };
  await page.getByRole('button', { name: 'Change night 1' }).click();
  await expect(field).toBeHidden();
  await unhandled(map, 'k');
  await unhandled(map, '/');
  await page.keyboard.press('Escape');
  await expect(field).toBeVisible();

  const explore = page.getByRole('link', { name: 'Explore' });
  await explore.click();
  const other = page.getByRole('combobox', { name: 'Say what you want' });
  await expect(other).toBeVisible();
  await expect(field).toBeAttached();
  await expect(field).toBeHidden();
  await expect(other).not.toHaveAttribute('aria-keyshortcuts');
  await unhandled(explore, 'k');
  await page.keyboard.press('/');
  await expect(other).toBeFocused();
});

/** Supermarkets at km 2, 5 and 9 of the plan. */
const SHOPS = [2, 5, 9].map(km => ({ source: `n/${km}`, name: `Markt ${km}`, kind: 'supermarket', lon: 8 + km / 75.9, lat: 47.001, precision: 'place',
  distance: 0.1, position: { along: km, distance: 0.1 } }));

test('the planner search: "route to the next supermarket" lists the supermarkets ahead, the amber button routes to the first, and "Undo" brings the plan back', async ({ page, context }) => {
  const errors = [], sent = [];
  page.on('pageerror', error => errors.push(error.message));
  await context.grantPermissions(['geolocation']);
  await context.setGeolocation({ latitude: 47.001, longitude: 8.005 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await submittedSearch(page, input => {
    const asked = input.request ?? { type: 'route', to: { kind: 'supermarket' } };
    sent.push(asked);
    // As the server: the place of the rider is asked for once a request needs it.
    return asked.type === 'route' ? { type: 'change', request: asked, description: 'Route from Your location to Markt 2', changes: [] }
      : asked.where?.along?.ref === 'here' && !input.here ? { type: 'unresolved', code: 'location', request: asked, results: [] }
      : { type: 'places', request: asked, results: SHOPS, area: 'Ahead of you' };
  });
  await openPlan(page);
  const field = page.getByRole('combobox', { name: 'Find a place or ask about the route' });
  const distance = page.locator('[aria-label="Whole plan"] dd').first();
  await expect(distance).toHaveText('15.2 km');

  // The action marks as the action, not as "Whole route"; "next" marks as the nearest one ahead once a kind follows it.
  await field.pressSequentially('route to the next supermarket');
  await expect(page.locator('.mirror .m-value')).toHaveText(['route to']);
  await field.press('Enter');
  await expect(page.locator('[data-slot="find"] .label')).toHaveText('Route to');
  await expect(page.locator('[data-slot="find"] b')).toHaveText('Supermarket');
  await expect(page.locator('[data-slot="where"] b')).toHaveText('Ahead of me');
  const near = { along: { ref: 'here', from: { value: 0, unit: 'km' }, to: { value: 20, unit: 'km' } } };
  expect(sent.at(-1)).toEqual({ type: 'places', what: ['supermarket'], where: near });

  // The list of refinements leaves the first action clear until the rider asks for it.
  await expect(field).toHaveAttribute('aria-expanded', 'false');
  await field.press('ArrowDown');
  await expect(field).toHaveAttribute('aria-expanded', 'true');
  await field.press('Escape');
  const actions = page.locator('.result .act');
  await expect(actions).toHaveText(['Route here', 'Route here', 'Route here']);
  await expect(page.locator('.result .act.obc-amber')).toHaveCount(1);
  await expect(actions.first()).toHaveClass(/obc-amber/);
  await expect(distance).toHaveText('15.2 km');
  await actions.first().click();
  await expect(page.locator('.done')).toContainText('The route now ends at Markt 2');
  await expect(distance).not.toHaveText('15.2 km');
  // The list stays, also when the plan of two days becomes a route of one; "Undo" undoes the change of the plan and takes
  // the line away.
  await expect(actions).toHaveCount(3);
  await page.locator('.done').getByRole('button', { name: 'Undo' }).click();
  await expect(distance).toHaveText('15.2 km');
  await expect(page.locator('.done')).toHaveCount(0);
  await expect(actions).toHaveCount(3);
  expect(errors).toEqual([]);
});
