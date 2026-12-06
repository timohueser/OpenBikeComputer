// @vitest-environment happy-dom
import { mount, tick, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { emptyTrip, type Place } from '../../lib/planner/editor';
import { coordinateAt, cumulative, type Coordinate } from '../../lib/planner/geo';
import PlannerApp from './PlannerApp.svelte';
import { Library } from '../../lib/library/store';
import * as routing from '../../lib/planner/routing';
import { newPlan, type Plan } from '../../lib/planner/library';
import type { RoutingLine } from '../../lib/planner/routing';

import { moves, nightCalls, tiles, weekFits } from '../../../test-support/planner/MapStub.svelte';
import '../../../test-support/planner/animations';
import { routeService } from '../../../test-support/planner/route-service';
import { testTrip } from '../../../test-support/planner/trip';
import { testConfig } from '../../../test-support/planner/config';
vi.mock('./PlannerMap.svelte', async () => ({ default: (await import('../../../test-support/planner/MapStub.svelte')).default }));

let app: ReturnType<typeof mount> | undefined;
const stored = new Map<string, string>();
let savedPlan: Plan | undefined;
// The renames that the page asked for, as [id, name].
const renamed: [string, string][] = [];
// The other routes of the library.
let others: Plan[] = [];
const storedPlan = (): Plan => ({ ...newPlan(emptyTrip()), id: 'stored', trip: JSON.parse(stored.get('trip')!) });
/** The open state of the trip that the page wrote last: its draft, else the stored route. */
const written = () => stored.get('draft') ?? stored.get('trip');

vi.mock('../../lib/library/store', () => ({
    OUTDATED: 'OutdatedError',
    Library: class {
        async state() { return stored.has('trip') ? 'stored' : null; }
        async route(id: string) { return others.find(plan => plan.id === id) ?? storedPlan(); }
        async routes() { return [...savedPlan ? [savedPlan] : stored.has('trip') ? [storedPlan()] : [], ...others]; }
        async unreadableRoutes() { return []; }
        async saveRoute(plan: Plan) {
            stored.set('trip', JSON.stringify(plan.trip));
            stored.delete('draft');
            return savedPlan = plan;
        }
        async draft(id: string) { return stored.has('draft') ? { id, updatedAt: 0, trip: JSON.parse(stored.get('draft')!) } : undefined; }
        async unstoredDrafts() { return []; }
        // The page writes the open state of the trip here at each change.
        async saveDraft(draft: { trip: unknown }) { stored.set('draft', JSON.stringify(draft.trip)); }
        async removeDraft() { stored.delete('draft'); }
        async renameRoute(id: string, name: string) { renamed.push([id, name]); }
        async setSummary() {}
        async setState(_key: string, id: string | null) { if (!id) { stored.delete('trip'); savedPlan = undefined; } }
        onChange() { return () => {}; }
        async close() {}
    },
}));
// The line of the stored plan, from its start to its finish with two bends.
const routeLine: Coordinate[] = [[7.6, 47.56], [7.7, 47.36], [7.55, 47.06], [7.6, 46.76]];
const tilePlace: Place = { id: 'poi-123', kind: 'place', label: 'Tile camp', category: 'camp', description: '', coordinate: coordinateAt(routeLine, .25) };

beforeEach(() => {
    stored.clear();
    sessionStorage.clear();
    // happy-dom has no popover API, which the menu "More" uses.
    HTMLElement.prototype.showPopover ??= () => {};
    savedPlan = undefined;
    others = [];
    renamed.length = 0;
    vi.stubGlobal('confirm', vi.fn(() => true));
    const trip = testTrip();
    const coordinates = routeLine;
    const distance = cumulative(coordinates);
    const line: RoutingLine = {
        profile: 'touring', coordinates,
        elevation: coordinates.map(() => 200), elapsed: distance.map(km => km * 240),
        edges: { pushing: coordinates.slice(1).map(() => false) }, seconds: distance.at(-1)! * 240,
        stops: [{ id: 'start', distance: 0 }, { id: 'finish', distance: distance.at(-1)! }],
        unknownSurfaceKm: 0, pushingKm: 0, unroutedKm: 0, unknownElevationKm: 0, gapLegs: [],
    };
    stored.set('trip', JSON.stringify(trip));
    vi.spyOn(routing, 'calculateLine').mockResolvedValue(line);
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
        if (!_url.startsWith(testConfig.search)) throw new Error('Routing service offline');
        const input = JSON.parse(String(init.body));
        return {ok:true,json:async () => ({type:'places',request:input.request ?? {type:'places',what:['campsite']},results:[{source:tilePlace.id,name:tilePlace.label,kind:'campsite',city:'Tile town',lon:tilePlace.coordinate[0],lat:tilePlace.coordinate[1],precision:'place',distance:0,
            position:{along:distance.at(-1)! * .25,distance:.1}}]})};
    }));
    vi.stubGlobal('localStorage', { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => stored.set(key, value) });
});

afterEach(async () => {
    if (app) await unmount(app!);
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    document.body.replaceChildren();
});

/** The JSON bodies that the page posted, in order; a GET such as the routing region has none. */
const bodies = () => vi.mocked(fetch).mock.calls.flatMap(([, init]) => init?.body ? [JSON.parse(String(init.body))] : []);

// A day's label names its suggested night once the towns arrive.
const dayButton = (day: number) => {
    const found = document.querySelector<HTMLButtonElement>(`button[aria-label^="Open day ${day}:"]`);
    if (!found) throw new Error(`Missing button: Open day ${day}`);
    return found;
};

// The open day: its card is not a button, and the nav names it.
const openTitle = () => document.querySelector('.day > div.main .title strong')?.textContent;
const openDay = () => document.querySelector('[aria-label="Day navigation"] strong')?.textContent;

function button(label: string, scope: ParentNode = document) {
    const found = [...scope.querySelectorAll('button')].find(button => (button.getAttribute('aria-label') ?? button.textContent?.trim()) === label);
    if (!found) throw new Error(`Missing button: ${label}`);
    return found;
}

const escape = (target: Element) => target.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));

/** The checkbox of a kind of place to sleep in the open stay chip. */
function stayBox(label: string, scope: ParentNode = document) {
    return [...scope.querySelectorAll('label')].find(row => row.textContent === label)!.querySelector('input')!;
}

async function startApp(props: { library: Library; active?: boolean } = { library: new Library() }) {
    app = mount(PlannerApp, { target: document.body, props });
    await vi.waitFor(() => expect(document.querySelector('main')?.getAttribute('aria-busy')).toBe('false'));
    await tick();
}

async function search(text: string, label = tilePlace.label) {
    const input = document.querySelector<HTMLInputElement>('[aria-label="Find a place or ask about the route"]')!;
    input.value = text;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await tick();
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await vi.waitFor(() => expect(document.querySelector('.results')?.textContent).toContain(label));
}

const preferencesLine = () => [...document.querySelectorAll('button')].find(found => found.textContent?.trim().startsWith('Route preferences: '))!;

async function openPreferences() {
    if (preferencesLine().getAttribute('aria-expanded') === 'false') preferencesLine().click();
    await tick();
}

async function chooseMore(item: string) {
    button('More ▾').click(); await tick();
    button(item).click(); await tick();
}

async function setRidingDays(days: number) {
    const count = () => Number(document.querySelector('[aria-label="Number of days"] .count')!.textContent!.split(' ')[0]);
    while (count() !== days) { button(count() < days ? 'One day more' : 'One day fewer').click(); await tick(); }
}

describe('planner app transitions', () => {
    it('uses walking access and language for a hiking route', async () => {
        const saved = JSON.parse(stored.get('trip')!);
        saved.bike = 'hiking';
        // A preset that the activity does not have, as in an old plan, shows and routes as Balanced.
        saved.preset = 'Shorter';
        stored.set('trip', JSON.stringify(saved));
        await startApp(); await tick();
        await openPreferences();
        expect(button('Preset').textContent?.trim()).toBe('Balanced');
        expect(button('Pan map').dataset.accessMode).toBe('walking');
        await vi.waitFor(() => expect(document.querySelector('.plan-totals')?.textContent).toContain('Walking time'));
        const surface = document.querySelector<HTMLElement>('[aria-label="Surface along route"]')!;
        surface.focus(); await tick();
        expect(surface.getAttribute('aria-valuetext')).toContain('Walking');
        expect(document.querySelector('.push-track')).toBeNull();
        button('Map settings').click(); await tick();
        expect(document.querySelector('[aria-label="Routes, one at a time"] [aria-pressed="true"]')?.textContent?.trim()).toBe('Hiking');
    });

    it('shows the route network of the activity, and keeps a network that the rider chose or switched off', async () => {
        await startApp();
        button('Map settings').click(); await tick();
        const menu = document.querySelector('[role="dialog"][aria-label="Map settings"]')!;
        const network = () => menu.querySelector('[aria-label="Routes, one at a time"] [aria-pressed="true"]')?.textContent?.trim();
        const activity = async (label: string) => { await openPreferences(); button('Activity').click(); await tick(); button(label).click(); await tick(); };
        expect(network()).toBe('Cycling');
        button('Hiking', menu).click(); await tick();
        await activity('Gravel bike');
        expect(network()).toBe('Hiking');
        await activity('Mountain bike');
        expect(network()).toBe('MTB');
        button('MTB', menu).click(); await tick();
        await activity('Hiking');
        expect(network()).toBeUndefined();
    });

    it('names map visits by address without adding an Undo step, and restores names on Redo', async () => {
        const saved = { ...JSON.parse(stored.get('trip')!), mode: 'route' };
        stored.set('trip', JSON.stringify(saved));
        let finish!: (response: unknown) => void;
        const original = fetch;
        vi.stubGlobal('fetch', vi.fn((url: string, init: RequestInit) => url.endsWith('/reverse')
            ? new Promise(resolve => finish = resolve) : original(url, init)));
        await startApp(); await tick();
        button('Pick map location').click(); await tick();
        button('Visit').click(); await tick();
        expect(JSON.parse(written()!).points).toContainEqual(expect.objectContaining({ kind: 'waypoint', label: '48.00000, 7.84000' }));
        const response = { ok: true, json: async () => ({ label: 'Dorfstraße 12, Teningen' }) };
        finish(response);
        await vi.waitFor(() => expect(document.querySelector('.route')?.textContent).toContain('Dorfstraße 12, Teningen'));
        button('Undo').click(); await tick();
        expect(JSON.parse(written()!)).toEqual(saved);
        button('Redo').click(); await tick();
        finish(response);
        await vi.waitFor(() => expect(JSON.parse(written()!).points).toContainEqual(expect.objectContaining({ label: 'Dorfstraße 12, Teningen' })));
    });

    it('names a start set on the map after its town once, and keeps that name on Undo, Redo and reopening', async () => {
        stored.set('trip', JSON.stringify(emptyTrip()));
        const lookup = vi.spyOn(tiles, 'placeName').mockReturnValue('Sempach');
        await startApp();
        button('Pick map location').click(); await tick();
        button('Start here').click(); await tick();
        await vi.waitFor(() => expect(JSON.parse(written()!).points).toEqual([expect.objectContaining({ kind: 'start', label: 'Sempach', autoLabel: true })]));
        button('Undo').click(); await tick();
        button('Redo').click(); await tick();
        await vi.waitFor(() => expect(written()).toContain('Sempach'));
        await unmount(app!);
        await startApp();
        expect(button('Map point: Sempach')).toBeDefined();
        expect(lookup).toHaveBeenCalledTimes(1);
    });

    it.each(['rename', 'remove', 'leave'] as const)('ignores an address response after %s', async action => {
        let finish!: (response: unknown) => void;
        const original = fetch;
        vi.stubGlobal('fetch', vi.fn((url: string, init: RequestInit) => url.endsWith('/reverse')
            ? new Promise(resolve => finish = resolve) : original(url, init)));
        await startApp(); await tick();
        button('Pick map location').click(); await tick();
        button('Visit').click(); await tick();
        if (action === 'rename') {
            button('Rename point').click(); await tick();
            const input = document.querySelector<HTMLInputElement>('[aria-label="Point name"]')!;
            input.value = 'Picnic'; input.dispatchEvent(new Event('change', { bubbles: true })); await tick();
        } else if (action === 'remove') { button('Remove point').click(); await tick(); }
        else { await unmount(app!); app = undefined; }
        const snapshot = written();
        finish({ ok: true, json: async () => ({ label: 'Late address' }) });
        await tick(); await tick();
        expect(written()).toBe(snapshot);
    });

    it('keeps a resolved address on reload when search is unavailable', async () => {
        const saved = JSON.parse(stored.get('trip')!);
        saved.points.push({ id: 'visit', kind: 'waypoint', autoLabel: true, label: 'Dorfstraße 12, Teningen', coordinate: [7.84, 48] });
        saved.routeOrder = ['visit'];
        stored.set('trip', JSON.stringify(saved));
        vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('Search offline')));
        await startApp(); await tick();
        expect(button('Map point: Dorfstraße 12, Teningen')).toBeDefined();
        expect(vi.mocked(fetch).mock.calls.some(([url]) => String(url).endsWith('/reverse'))).toBe(false);
    });

    it('offers any mapped place as an overnight beyond the suggestion area, and keeps the trip intact', async () => {
        const saved = { ...JSON.parse(stored.get('trip')!), mode: 'trip' };
        stored.set('trip', JSON.stringify(saved));
        vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, json: async () => ({ type: 'places', request: { type: 'place', name: 'Fuxxbau' }, results: [
            { source: 'fuxxbau', name: 'Fuxxbau', kind: 'restaurant', lon: 8.088, lat: 48.279, precision: 'place', distance: 0 },
        ] }) })));
        await startApp(); await tick();
        dayButton(1).click(); await tick();
        await search('Fuxxbau', 'Fuxxbau');
        button('Map place: Fuxxbau').click(); await tick();
        expect(document.querySelector('.callout .stepper span')?.textContent).toBe('Day 1');
        button('Sleep here').click(); await tick();
        const draft = JSON.parse(written()!);
        expect(draft).toMatchObject({ mode: 'trip', days: saved.days });
        expect(draft.points).toContainEqual(expect.objectContaining({ kind: 'night', night: 1, label: 'Fuxxbau', coordinate: [8.088, 48.279] }));
        expect(draft.points.find((p: { kind: string }) => p.kind === 'finish')).toEqual(saved.points.find((p: { kind: string }) => p.kind === 'finish'));
        button('Undo').click(); await tick();
        expect(JSON.parse(written()!)).toEqual(saved);
    });

    it('runs an open search again after a plan edit', async () => {
        await startApp(); await tick();
        await search('campsites');
        const sent = () => bodies().filter(body => body.q === 'campsites');
        const before = sent().length;
        button('Map point: Basel').click(); await tick();
        button('Remove point').click(); await tick();
        await vi.waitFor(() => expect(sent().length).toBe(before + 1));
        expect(sent().at(-1).plan.points.map((p: { label: string }) => p.label)).not.toContain('Basel');
    });

    it('sends no overnight query when the map pans', async () => {
        stored.set('trip', JSON.stringify({ ...JSON.parse(stored.get('trip')!), mode: 'trip' }));
        await startApp(); await tick();
        const overnight = () => bodies().filter(body => body.request?.what?.includes?.('sleep')).length;
        dayButton(1).click(); await tick();
        await vi.waitFor(() => expect(openTitle()).toContain('Tile town'));
        const sent = overnight();
        expect(sent).toBeGreaterThan(0);
        button('Pan map').click(); await tick();
        button('Pan map').click(); await tick();
        expect(overnight()).toBe(sent);
    });

    it('links row and map hover in both directions and searches the map after point inspection', async () => {
        const saved = { ...JSON.parse(stored.get('trip')!), mode: 'route' };
        stored.set('trip', JSON.stringify(saved));
        await startApp(); await tick();
        const row = document.querySelector<HTMLButtonElement>('.route .stop')!;
        const pin = button('Map point: Basel');
        row.dispatchEvent(new MouseEvent('mouseenter')); await tick();
        expect(pin.classList.contains('highlighted')).toBe(true);
        row.dispatchEvent(new MouseEvent('mouseleave')); await tick();
        pin.dispatchEvent(new MouseEvent('mouseenter')); await tick();
        expect(row.classList.contains('highlighted')).toBe(true);
        pin.dispatchEvent(new MouseEvent('mouseleave')); await tick();
        expect(row.classList.contains('highlighted')).toBe(false);
        pin.click(); await tick();
        await search('Döner');
        expect(bodies().find(body => body.q === 'Döner').pointing).toBeUndefined();
        expect(document.querySelector('[data-slot="where"]')?.textContent).toContain('In this map view');
    });

    it('says that a reorder cleared shapes only when it removed a shaping point', async () => {
        const [start, finish] = testTrip().points;
        const stop = (id: string, label: string, lat: number) => ({ id, kind: 'waypoint', label, coordinate: [7.6, lat] });
        stored.set('trip', JSON.stringify({ ...emptyTrip('route'), routeOrder: ['a', 'b', 'c', 'shape'], points: [
            start, stop('a', 'A', 47.4), stop('b', 'B', 47.2), stop('c', 'C', 47), { id: 'shape', kind: 'via', label: 'Shaping point', coordinate: [7.6, 46.9] }, finish,
        ] }));
        await startApp(); await tick();
        const status = () => document.querySelector('.status-line')?.textContent;
        button('Reorder A').dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })); await tick();
        expect(status()).toContain('Stops reordered');
        button('Reorder C').dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true })); await tick();
        expect(status()).toContain('Shapes cleared on the changed legs');
    });

    it.each(['route', 'trip'] as const)('creates and clears a %s without routing incomplete drafts', async mode => {
        stored.set('trip', JSON.stringify(emptyTrip(mode)));
        const calculate = vi.spyOn(routing, 'calculateLine').mockRejectedValue(new Error('Routing service offline'));
        await startApp();
        await tick();
        expect(document.body.textContent).toContain('Where would you like to ride?');
        expect(calculate).not.toHaveBeenCalled();
        button('Pick map location').click(); await tick();
        button('Finish here').click(); await tick();
        expect(document.body.textContent).toContain('Choose your start');
        expect(calculate).not.toHaveBeenCalled();
        button('Pick map location').click(); await tick();
        button('Start here').click(); await tick();
        await vi.waitFor(() => expect(calculate).toHaveBeenCalledTimes(1));
        expect(document.body.textContent).toContain('Routing service offline');
        button('Retry routing').click(); await tick();
        await vi.waitFor(() => expect(calculate).toHaveBeenCalledTimes(2));
        button('Map point: Start').click(); await tick();
        button('Remove point').click(); await tick();
        expect(document.body.textContent).toContain('Choose your start');
        expect(calculate).toHaveBeenCalledTimes(2);
        button('Map point: Finish').click(); await tick();
        button('Remove point').click(); await tick();
        expect(document.body.textContent).toContain('Where would you like to ride?');
        button('Undo').click(); await tick();
        expect(document.body.textContent).toContain('Choose your start');
        await chooseMore('New route');
        await vi.waitFor(() => expect(document.querySelector('dialog h2')?.textContent).toBe('Save changes to ‘To Finish’?'));
        button('Discard').click();
        await vi.waitFor(() => expect(document.body.textContent).toContain('Where would you like to ride?'));
        expect(stored.has('draft')).toBe(false);
        expect(window.confirm).not.toHaveBeenCalled();
        expect(document.body.textContent).toContain('Where would you like to ride?');
        expect(button('Undo').disabled).toBe(true);
        await unmount(app!);
        await startApp();
        expect(document.body.textContent).toContain('Where would you like to ride?');
        expect(calculate).toHaveBeenCalledTimes(2);
    });

    it('uses a search result as the first endpoint', async () => {
        stored.clear();
    savedPlan = undefined;
        const calculate = vi.spyOn(routing, 'calculateLine');
        await startApp(); await tick();
        await search('campsites');
        button(`Map place: ${tilePlace.label}`).click(); await tick();
        button('Finish here').click(); await tick();
        expect(document.body.textContent).toContain('Choose your start');
        const draft = JSON.parse(written()!);
        expect(draft.points).toEqual([expect.objectContaining({ kind: 'finish', label: tilePlace.label, coordinate: tilePlace.coordinate })]);
        expect(calculate).not.toHaveBeenCalled();
    });

    it('ignores an in-flight route after an endpoint is removed', async () => {
        let finish!: (line: RoutingLine) => void;
        const calculate = vi.spyOn(routing, 'calculateLine').mockImplementation(() => new Promise(resolve => finish = resolve));
        await startApp(); await tick();
        button('Map point: Basel').click(); await tick();
        button('Remove point').click(); await tick();
        expect(calculate.mock.calls[0][1].aborted).toBe(true);
        finish({} as RoutingLine); await tick();
        expect(document.body.textContent).toContain('Choose your start');
    });

    it('reads no keys while another page shows', async () => {
        const props = $state({ library: new Library(), active: true });
        await startApp(props);
        button('Map point: Basel').click(); await tick();
        button('Remove point').click(); await tick();
        const edited = written();
        const undoKey = () => document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'z', ctrlKey: true, bubbles: true }));
        props.active = false; await tick();
        undoKey(); await tick();
        expect(written()).toBe(edited);
        props.active = true; await tick();
        undoKey(); await tick();
        expect(written()).not.toBe(edited);
    });

    it('returns to an earlier bike and undoes without a route request', async () => {
        vi.mocked(routing.calculateLine).mockRestore();
        const search = globalThis.fetch, service = routeService();
        const fetch = vi.fn((url: string, init: RequestInit) => url.endsWith('/v1/route') ? service(url, init) : search(url, init));
        vi.stubGlobal('fetch', fetch);
        const routeRequests = () => fetch.mock.calls.filter(([url]) => url.endsWith('/v1/route')).length;
        await startApp();
        for (const [bike, requests] of [['Gravel bike', 1], ['Touring bike', 2]] as const) {
            await vi.waitFor(() => expect(document.querySelector('section.elevation')).not.toBeNull());
            expect(routeRequests()).toBe(requests);
            await openPreferences();
            button('Activity').click(); await tick();
            button(bike).click(); await tick();
        }
        for (const action of ['Undo', 'Undo', 'Redo']) {
            button(action).click(); await tick();
            await vi.waitFor(() => expect(document.querySelector('section.elevation')).not.toBeNull());
        }
        expect(routeRequests()).toBe(2);
    });

    it('opens a tile place from both a search row and its map pin, then adds a visit and shows it on the route', async () => {
        await startApp();
        await tick();
        await search('campsites');
        const plan = bodies().find(body => body.q === 'campsites').plan;
        expect(plan.hours).toHaveLength(plan.coordinates.length);
        expect(plan.hours.at(-1)).toBeGreaterThan(0);
        const row = [...document.querySelectorAll<HTMLButtonElement>('.results button')].find(button => button.textContent?.includes(tilePlace.label))!;
        expect(row).toBeDefined();
        const pin = button(`Map place: ${tilePlace.label}`);
        row.dispatchEvent(new MouseEvent('mouseenter')); await tick();
        expect(pin.classList.contains('highlighted')).toBe(true);
        row.dispatchEvent(new MouseEvent('mouseleave')); await tick();
        expect(pin.classList.contains('highlighted')).toBe(false);
        pin.dispatchEvent(new MouseEvent('mouseenter')); await tick();
        expect(row.classList.contains('hovered')).toBe(true);
        pin.dispatchEvent(new MouseEvent('mouseleave')); await tick();
        expect(row.classList.contains('hovered')).toBe(false);
        const searches = vi.mocked(fetch).mock.calls.length;
        vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
        row.click();
        await tick();
        await vi.advanceTimersByTimeAsync(1000);
        expect(fetch).toHaveBeenCalledTimes(searches);
        expect(row.isConnected).toBe(true);
        expect(document.querySelector('.results')?.getAttribute('aria-busy')).toBe('false');
        expect(document.querySelector('[role="dialog"] h2')?.textContent).toBe(tilePlace.label);
        button('Close').click();
        await tick();
        await vi.waitFor(() => expect(button(`Map place: ${tilePlace.label}`)).toBeDefined());
        button(`Map place: ${tilePlace.label}`).click();
        await tick();
        await vi.advanceTimersByTimeAsync(1000);
        expect(fetch).toHaveBeenCalledTimes(searches);
        expect(row.isConnected).toBe(true);
        expect(document.querySelector('[role="dialog"] h2')?.textContent).toBe(tilePlace.label);
        vi.useRealTimers();
        const moved = moves.count;
        button('Add visit').click();
        await tick();
        expect(JSON.parse(written()!).points).toContainEqual(expect.objectContaining({ label: tilePlace.label, kind: 'waypoint' }));
        // The card closes so that it does not cover the new route, the map moves to it, and the new stop stays lit.
        expect(document.querySelector('[role="dialog"]')).toBeNull();
        expect(moves.count).toBe(moved + 1);
        expect(button(`Map point: ${tilePlace.label}`).classList.contains('highlighted')).toBe(true);
    });

    it('keeps the totals of the whole plan in the title of the closed elevation drawer', async () => {
        await startApp();
        await vi.waitFor(() => expect(document.querySelector('.elevation .title .plan-totals')).not.toBeNull());
        const totals = document.querySelector('.plan-totals')!.textContent;
        button('Elevation').click(); await tick();
        expect(button('Elevation').getAttribute('aria-expanded')).toBe('false');
        expect(document.querySelector('.elevation .title .plan-totals')?.textContent).toBe(totals);
    });

    it('names the drawer button Elevation while the totals hide its label', async () => {
        await startApp();
        await vi.waitFor(() => expect(document.querySelector('.elevation .title .plan-totals')).not.toBeNull());
        const toggle = document.querySelector<HTMLButtonElement>('.elevation .title > button')!;
        expect(toggle.classList.contains('icon-only')).toBe(true);
        expect(toggle.textContent?.trim()).toBe('Elevation');
        expect(toggle.title).toBe('Elevation');
        expect(toggle.getAttribute('aria-expanded')).toBe('true');
    });

    it('restores the focused day after a different-day search', async () => {
        await startApp();
        await tick();
        dayButton(1).click();
        await tick();
        await vi.waitFor(() => expect(openTitle()).toContain('Tile town'));
        const title = openTitle();
        const profile = document.querySelector('.elevation');
        const requests = vi.mocked(fetch).mock.calls.length;
        button('Pan map').click(); await tick();
        expect(fetch).toHaveBeenCalledTimes(requests);
        expect(openTitle()).toBe(title);
        button('All days').click(); await tick();
        expect(document.querySelector('.elevation')).toBe(profile);
        dayButton(1).click(); await tick();
        expect(fetch).toHaveBeenCalledTimes(requests);
        await search('campsites day 2');
        button('Clear the search').click();
        await tick();
        expect([openDay(), openTitle()]).toEqual(['Day 1 of 3', title]);
        expect(document.querySelector('.itinerary')!.textContent).not.toContain('Meadow camp');
    });

    it('keeps the profile mounted while an overnight reroutes and when the reply arrives', async () => {
        const measured = vi.mocked(routing.calculateLine).getMockImplementation()!;
        let line!: RoutingLine, finish!: (line: RoutingLine) => void;
        const calculate = vi.mocked(routing.calculateLine)
            .mockImplementationOnce(async (...args) => line = await measured(...args))
            .mockImplementation(() => new Promise(resolve => finish = resolve));
        await startApp();
        button('Choose night 1').click(); await tick();
        const profile = document.querySelector('.elevation');
        await vi.waitFor(() => button(`Map place: ${tilePlace.label}`).click()); await tick();
        button(`Sleep at ${tilePlace.label}`).click(); await tick();
        expect(document.querySelector('.elevation')).toBe(profile);
        expect(document.querySelector('.route-status')?.textContent).toContain('Calculating route');
        button('Pan map').click(); await tick();
        expect(calculate).toHaveBeenCalledTimes(2);
        finish({ ...line, stops: [line.stops[0], { id: 'night-1', distance: line.stops[1].distance * .25 }, line.stops[1]] });
        await vi.waitFor(() => expect(document.querySelector('.route-status')).toBeNull());
        expect(document.querySelector('.elevation')).toBe(profile);
        expect(document.querySelector('.night strong')?.textContent).toBe(tilePlace.label);
    });

    it('moves the map to a day that opens, and keeps the profile and the totals on the trip', async () => {
        await startApp(); await tick();
        const range = () => document.querySelector('.elevation [role="radio"][aria-checked="true"]')?.textContent?.trim();
        const axis = () => [...document.querySelectorAll('.elevation .ticks span')].map(tick => tick.textContent);
        const totals = document.querySelector('.plan-totals')!.textContent;
        button('Whole route').click(); await tick();
        const trip = axis();
        button('Map view').click(); await tick();
        const moved = moves.count;
        dayButton(2).click(); await tick();
        expect(moves.count).toBe(moved + 1);
        expect([range(), axis(), document.querySelector('.plan-totals')!.textContent]).toEqual(['Whole route', trip, totals]);
        button('All days').click(); await tick();
        expect(range()).toBe('Map view');
    });

    it('Escape closes the map selection before the selected part and the part before the open day, and a new line keeps the part', async () => {
        await startApp();
        await vi.waitFor(() => dayButton(1).click()); await tick();
        const part = () => document.querySelector('.elevation .part');
        const select = async () => {
            const slider = document.querySelector<HTMLElement>('[role="slider"][aria-label="Profile"]')!;
            for (let i = 0; i < 3; i++) { slider.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', shiftKey: true, bubbles: true })); await tick(); }
        };
        const escape = async () => { document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); await tick(); };
        const dayOpen = () => !!openDay();
        await select();
        expect(part()).not.toBeNull();
        button('Map point: Basel').click(); await tick();
        expect(document.querySelector('.callout')).not.toBeNull();

        await escape();
        expect(document.querySelector('.callout')).toBeNull();
        expect(part()).not.toBeNull();
        await escape();
        expect(part()).toBeNull();
        expect(dayOpen()).toBe(true);
        await escape();
        expect(dayOpen()).toBe(false);

        const measured = vi.mocked(routing.calculateLine).getMockImplementation()!;
        vi.mocked(routing.calculateLine).mockImplementation(async (...args) => ({ ...await measured(...args) }));
        await select();
        expect(part()).not.toBeNull();
        await openPreferences();
        button('Activity').click(); await tick();
        const lines = vi.mocked(routing.calculateLine).mock.calls.length;
        button('Gravel bike').click();
        await vi.waitFor(() => expect(vi.mocked(routing.calculateLine).mock.calls.length).toBeGreaterThan(lines));
        await vi.waitFor(() => expect(document.querySelector('.route-status')).toBeNull());
        expect(part()).not.toBeNull();
    });

    it('rejects a malformed cached draft without crashing the planner', async () => {
        stored.set('trip', JSON.stringify({ points: [], days: 3, limit: 50 }));
        await startApp();
        await tick();
        expect(document.body.textContent).toContain('Saved route is invalid.');
        expect(document.body.textContent).toContain('Where would you like to ride?');
    });

    it('loads the website and phone that a list leaves out, also for a night made from the place', async () => {
        const camp = { source: 'n42', name: 'River camp', kind: 'campsite', city: '', region: '', lon: tilePlace.coordinate[0], lat: tilePlace.coordinate[1], precision: 'place', distance: 0 };
        vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
            const input = JSON.parse(String(init.body));
            return { ok: true, json: async () => ({ type: 'places', request: { type: 'places', what: ['campsite'] },
                results: [input.source ? { ...camp, website: 'camp.example', phone: '+49 761 123' } : camp] }) };
        }));
        await startApp();
        dayButton(1).click(); await tick();
        await search('campsites', camp.name);
        button(`Map place: ${camp.name}`).click();
        const contacts = () => document.querySelector('[role="dialog"] .facts')?.innerHTML ?? '';
        await vi.waitFor(() => expect(contacts()).toContain('href="https://camp.example/"'));
        expect(contacts()).toContain('href="tel:+49761123"');
        button('Sleep here').click(); await tick();
        expect(JSON.parse(written()!).points).toContainEqual(expect.objectContaining({ kind: 'night', placeId: 'n42', placeKind: 'campsite' }));
        // A reopened plan has no details yet, so the night asks for its place.
        await unmount(app!);
        await startApp();
        button(`Map point: ${camp.name}`).click();
        await vi.waitFor(() => expect(contacts()).toContain('href="https://camp.example/"'));
    });

    it('opens the stop of a lone place of the chosen night from its pin on the map, with no callout', async () => {
        // The camp lies in the stretch that each search for places to sleep asks for.
        const answer = fetch;
        vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
            const response = await answer(url, init), along = JSON.parse(String(init.body)).request?.where?.along;
            if (!along) return response;
            const { results, ...rest } = await response.json();
            const middle = (along.from.value + along.to.value) / 2;
            return { ok: true, json: async () => ({ ...rest, results: results.map((p: object) => ({ ...p, position: { along: middle, distance: .1 } })) }) };
        }));
        await startApp();
        button('Choose night 2').click();
        await vi.waitFor(() => expect(button(`Map place: ${tilePlace.label}`)).toBeDefined());
        button(`Map place: ${tilePlace.label}`).click(); await tick();
        expect(document.querySelector('.night-seam .confirm')?.textContent?.trim()).toBe(`Sleep at ${tilePlace.label}`);
        expect(document.querySelector('.callout')).toBeNull();
    });

    /** Holds every search for places to sleep open until the returned function releases it, as a failure if `fail`. */
    function holdTownSearch() {
        const answer = fetch;
        let release!: (fail: boolean) => void;
        const gate = new Promise<boolean>(resolve => release = resolve);
        vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
            if (JSON.parse(String(init?.body ?? '{}')).request?.what?.includes('sleep') && await gate) return Response.json({ error: 'Search failed.' }, { status: 500 });
            return answer(url, init!);
        }));
        return release;
    }

    it('moves the map to a night with no towns once its search fails', async () => {
        nightCalls.length = 0;
        const release = holdTownSearch();
        await startApp();
        button('Choose night 1').click(); await tick();
        release(true);
        await vi.waitFor(() => expect(nightCalls).toHaveLength(1));
        expect(nightCalls[0][1]).toEqual([]);
    });

    it('moves the map once for each opening of a night, when its towns are ready, and not when its kinds change or it closes', async () => {
        nightCalls.length = 0;
        const release = holdTownSearch();
        await startApp();
        button('Choose night 1').click(); await tick();
        expect(document.body.textContent).toContain('Finding towns with somewhere to sleep…');
        expect(nightCalls).toEqual([]);
        release(false);
        await vi.waitFor(() => expect(nightCalls).toHaveLength(1));
        expect(nightCalls[0][1]).toEqual([[tilePlace.coordinate]]);
        const seam = document.querySelector('.night-seam')!;
        button('Places to sleep on night 1: All kinds', seam).click(); await tick();
        stayBox('Huts', seam).click(); await tick();
        expect(stayBox('Huts', seam).checked).toBe(false);
        button('All days').click();
        await vi.waitFor(() => expect(document.querySelector('.night-seam')).toBeNull());
        expect(nightCalls).toHaveLength(1);
    });

    it('keeps an open night while the route is recalculated', async () => {
        const measured = vi.mocked(routing.calculateLine).getMockImplementation()!;
        let line!: RoutingLine, finish!: (line: RoutingLine) => void;
        vi.mocked(routing.calculateLine)
            .mockImplementationOnce(async (...args) => line = await measured(...args))
            .mockImplementation(() => new Promise(resolve => finish = resolve));
        await startApp();
        button('Choose night 1').click(); await tick();
        button('Move start').click(); await tick();
        expect(document.querySelector('.route-status')?.textContent).toContain('Calculating route');
        expect(document.querySelector('.night-seam h2')?.textContent).toBe('Where day 1 ends');
        finish(line);
        await vi.waitFor(() => expect(document.querySelector('.route-status')).toBeNull());
        expect(document.querySelector('.night-seam h2')?.textContent).toBe('Where day 1 ends');
    });

    it('goes back one level with Escape wherever the focus is: the pick on the map, the callout, the open stop, then the night', async () => {
        await startApp();
        button('Choose night 1').click(); await tick();
        await vi.waitFor(() => button('Pick on the map').click()); await tick();
        escape(button('Pick on the map')); await tick();
        expect(document.querySelector('.night-seam')).not.toBeNull();
        button('Pick map location').click(); await tick();
        expect(document.querySelector('[role="dialog"] h2')?.textContent).toBe('Add a point');
        escape(button('Pan map')); await tick();
        document.querySelector<HTMLButtonElement>('.night-seam button.row')!.click(); await tick();
        expect(document.querySelector('.night-seam [role="radiogroup"]')).not.toBeNull();
        escape(button('Pan map')); await tick();
        expect(document.querySelector('.night-seam [role="radiogroup"]')).toBeNull();
        expect(document.querySelector('.night-seam')).not.toBeNull();
        escape(button('Pan map'));
        await vi.waitFor(() => expect(document.querySelector('.night-seam')).toBeNull());
        expect(document.activeElement).toBe(button('Choose night 1'));
    });

    it('keeps the open night when the map takes Escape to close its route details', async () => {
        await startApp();
        button('Choose night 1').click(); await tick();
        // As `PlannerMap` does while its details are open: in the capture phase, before the page.
        window.addEventListener('keydown', event => event.preventDefault(), { capture: true, once: true });
        escape(button('Pan map')); await tick();
        expect(document.querySelector('.night-seam')).not.toBeNull();
        escape(button('Pan map'));
        await vi.waitFor(() => expect(document.querySelector('.night-seam')).toBeNull());
    });

    it('selects where to sleep in an open stop with the arrow keys and on the map, with the focus kept in the stop', async () => {
        // A second place makes the stop a town.
        const answer = fetch;
        vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
            const response = await answer(url, init);
            if (!JSON.parse(String(init.body)).request?.what?.includes('sleep')) return response;
            const { results, ...rest } = await response.json();
            return { ok: true, json: async () => ({ ...rest, results: [...results, { ...results[0], source: 'poi-inn', name: 'Tile inn', kind: 'hotel' }] }) };
        }));
        await startApp();
        button('Choose night 1').click(); await tick();
        await vi.waitFor(() => document.querySelector<HTMLButtonElement>('.night-seam button.row')!.click()); await tick();
        const radios = [...document.querySelectorAll<HTMLInputElement>('[role="radiogroup"] input')];
        const confirm = () => document.querySelector('.night-seam .confirm')!.textContent!.trim();
        // An arrow key focuses and checks the next radio, and fires its change.
        const arrow = async (radio: HTMLInputElement) => {
            radio.focus(); radio.checked = true;
            radio.dispatchEvent(new Event('change', { bubbles: true }));
            await tick(); await new Promise(requestAnimationFrame);
        };
        expect([radios.length, document.activeElement, confirm()]).toEqual([3, radios[0], 'Sleep in Tile town']);
        await arrow(radios[1]);
        expect(document.querySelector('[role="dialog"]')).toBeNull();
        expect(document.activeElement).toBe(radios[1]);
        expect(confirm()).toBe(`Sleep at ${tilePlace.label}`);
        const moved = moves.count;
        await arrow(radios[0]);
        expect(document.activeElement).toBe(radios[0]);
        expect(document.querySelector('[role="dialog"]')).toBeNull();
        expect(moves.count).toBe(moved);
        button(`Map place: ${tilePlace.label}`).click(); await tick();
        expect(radios[1].checked).toBe(true);
        expect(confirm()).toBe(`Sleep at ${tilePlace.label}`);
        // Escape in the stop closes the stop only, and its row takes the focus.
        escape(radios[1]); await tick();
        expect(document.activeElement).toBe(document.querySelector('.night-seam button.row'));
    });

    it('shows the stops of an open night on the map as the list does: a town as an area, a lone place as a pin, lit with their rows', async () => {
        // A town of two places further along the route, beside the lone place.
        const answer = fetch;
        vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
            const response = await answer(url, init);
            if (!JSON.parse(String(init.body)).request?.what?.includes('sleep')) return response;
            const { results, ...rest } = await response.json(), position = { along: results[0].position.along * 1.4, distance: .1 };
            const inFar = (name: string, kind: string, [lon, lat]: Coordinate) => ({ ...results[0], source: `poi-${name}`, name, kind, city: 'Far town', lon, lat, position });
            return { ok: true, json: async () => ({ ...rest, results: [...results, inFar('Far camp', 'campsite', coordinateAt(routeLine, .35)), inFar('Far inn', 'hotel', coordinateAt(routeLine, .36))] }) };
        }));
        await startApp();
        button('Choose night 1').click(); await tick();
        const rows = () => [...document.querySelectorAll<HTMLButtonElement>('.night-seam button.row')];
        const town = () => button('Map town: Far town'), lone = () => button(`Map place: ${tilePlace.label}`);
        const pins = () => [...document.querySelectorAll('[aria-label^="Map place"]')].map(pin => pin.textContent);
        await vi.waitFor(() => expect(rows()).toHaveLength(2));
        // The places of a town have no pins.
        expect([pins(), lone().classList.contains('lone'), town().textContent]).toEqual([[tilePlace.label], true, '2']);
        for (const [row, mark] of [[rows()[0], lone], [rows()[1], town]] as const) {
            row.dispatchEvent(new Event('mouseenter')); await tick();
            expect(mark().classList.contains('lit')).toBe(true);
            row.dispatchEvent(new Event('mouseleave')); await tick();
            expect(mark().classList.contains('lit')).toBe(false);
            mark().dispatchEvent(new Event('mouseenter')); await tick();
            expect(document.querySelector('.night-seam .at')).toBe(row);
            mark().dispatchEvent(new Event('mouseleave')); await tick();
        }
        // A click on the area opens the town: it is alone on the map, with a pin for each of its places.
        town().click(); await tick();
        expect(document.querySelector('.night-seam [role="radiogroup"]')?.textContent).toContain('Anywhere in Far town');
        expect([town().classList.contains('open'), pins()]).toEqual([true, ['Far camp', 'Far inn']]);
    });

    it('ends the day at the place of an open stop, lights the night in the day list, and Undo gives the suggestion back', async () => {
        await startApp();
        button('Choose night 1').click(); await tick();
        await vi.waitFor(() => document.querySelector<HTMLButtonElement>('.night-seam button.row')!.click()); await tick();
        button(`Sleep at ${tilePlace.label}`).click();
        await vi.waitFor(() => expect(document.querySelector('.night.flash strong')?.textContent).toBe(tilePlace.label));
        expect(document.querySelector('.night-seam')).toBeNull();
        expect(JSON.parse(written()!).points).toContainEqual(expect.objectContaining({ kind: 'night', night: 1, placeId: tilePlace.id }));
        button('Undo').click(); await tick();
        expect(JSON.parse(written()!).points.map((p: { kind: string }) => p.kind)).not.toContain('night');
        await vi.waitFor(() => expect(button('Choose night 1')).toBeDefined());
    });

    it('chooses the night of an open day on its seam', async () => {
        await startApp();
        dayButton(1).click(); await tick();
        button('Choose night 1').click(); await tick();
        expect(document.querySelector('.night-seam h2')?.textContent).toBe('Where day 1 ends');
        expect(openDay()).toBeUndefined();
    });

    it('does not open a night again that an Undo removed', async () => {
        await startApp();
        await setRidingDays(4);
        button('Choose night 3').click(); await tick();
        expect(document.querySelector('.night-seam h2')?.textContent).toBe('Where day 3 ends');
        document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'z', metaKey: true, bubbles: true }));
        await vi.waitFor(() => expect(document.querySelector('.night-seam')).toBeNull());
        await setRidingDays(4);
        expect(document.querySelector('.night-seam')).toBeNull();
    });

    it('compares two saved routes with a start and a finish, and opens one in the planner', async () => {
        const start = { ...testTrip(), points: testTrip().points.filter(point => point.kind === 'start') };
        others = [{ ...newPlan({ ...testTrip(), days: 4 }, 'Coast'), id: 'coast' },
            { ...newPlan(start, 'Only a start'), id: 'start', updatedAt: Date.now() + 60_000 }];
        await startApp();
        button('More ▾').click(); await tick();
        button('Compare routes…').click();
        await vi.waitFor(() => expect(document.querySelectorAll('.compare .head .totals')).toHaveLength(2));
        expect([...document.querySelectorAll('.compare .head .name strong')].map(name => name.textContent)).not.toContain('Only a start');
        expect(document.querySelector('.compare .head .name strong')?.textContent).not.toBe('Coast');
        expect(document.querySelector('.trip-bar')).toBeNull();
        expect(document.activeElement?.textContent).toBe('Planner');
        button('Open in planner').click();
        await vi.waitFor(() => expect(document.querySelector('.status-line')?.textContent).toContain('Route opened'));
        expect(document.querySelector('.compare')).toBeNull();
        expect(document.querySelector('.trip-bar h1')?.textContent).toBe('Coast');
        expect(document.activeElement).toBe(document.querySelector('.trip-bar .menu > button'));
    });

    it('offers no night that adds a day', async () => {
        stored.set('trip', JSON.stringify({ ...testTrip(), days: 2 }));
        await startApp();
        dayButton(2).click(); await tick();
        await search('campsites day 2');
        button(`Map place: ${tilePlace.label}`).click(); await tick();
        // The rider works on the last day, whose end is the finish: the place can only be the night before it.
        const dialog = document.querySelector('[role="dialog"]')!;
        expect(dialog.querySelector('.stepper span')?.textContent).toBe('Day 1');
        expect(button('Later day', dialog).disabled).toBe(true);
        button('Sleep here', dialog).click(); await tick();
        expect(JSON.parse(written()!)).toMatchObject({ days: 2 });
        expect(JSON.parse(written()!).points).toContainEqual(expect.objectContaining({ kind: 'night', night: 1, label: tilePlace.label }));
    });

    it('offers no night while the line of the trip is calculated', async () => {
        const measured = vi.mocked(routing.calculateLine).getMockImplementation()!;
        vi.mocked(routing.calculateLine).mockImplementationOnce(measured).mockImplementation(() => new Promise(() => {}));
        stored.set('trip', JSON.stringify({ ...testTrip(), days: 2 }));
        await startApp();
        dayButton(2).click(); await tick();
        await search('campsites day 2');
        button('Move start').click(); await tick();
        button(`Map place: ${tilePlace.label}`).click(); await tick();
        // Where the place lies on the trip is unknown until the new line arrives.
        expect(button('Add visit', document.querySelector('[role="dialog"]')!)).toBeTruthy();
        expect(document.querySelector('[role="dialog"] .stepper')).toBeNull();
    });

    it('keeps the week when the rider opens the night before it, at the left edge of the profile', async () => {
        stored.set('trip', JSON.stringify({ ...testTrip(), days: 20 }));
        await startApp();
        const strip = document.querySelector('[role="slider"][aria-label="Week in focus"]')!;
        strip.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageUp', bubbles: true })); await tick();
        expect(strip.getAttribute('aria-valuetext')).toBe('Days 8 to 14');
        button('Day 7 ends here, suggested. Show the day.').click(); await tick();
        expect(document.querySelector('.night-seam h2')?.textContent).toBe('Where day 7 ends');
        expect(strip.getAttribute('aria-valuetext')).toBe('Days 8 to 14');
    });

    it('shows the week on the map when it rests after ›, and not when a day opens before it rests', async () => {
        stored.set('trip', JSON.stringify({ ...testTrip(), days: 20 }));
        await startApp();
        vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
        weekFits.count = 0;
        button('7 days on').click(); await tick();
        await vi.advanceTimersByTimeAsync(400);
        expect(weekFits.count).toBe(1);
        // The map gets the week and the day under the pointer on the strip.
        document.querySelector('[role="slider"][aria-label="Week in focus"]')!.dispatchEvent(new PointerEvent('pointermove', { clientX: 1000, bubbles: true })); await tick();
        expect(document.querySelector('.map-week')?.textContent).toBe('8-14 20');
        button('7 days on').click(); await tick();
        dayButton(16).click(); await tick();
        await vi.advanceTimersByTimeAsync(400);
        expect(weekFits.count).toBe(1);
    });

    it('sets the day count when the rider steps it, even back to the guess, and not when only the stay changes; each step shows the whole trip', async () => {
        stored.set('trip', JSON.stringify({ ...testTrip(), daysSet: undefined }));
        const draft = () => JSON.parse(written()!);
        const count = () => Number(document.querySelector('[aria-label="Number of days"] .count')!.textContent!.split(' ')[0]);
        await startApp();
        // A guess on the route as it opened writes nothing.
        await vi.waitFor(() => expect(count()).not.toBe(3));
        const guessed = count();
        expect(draft().days).toBe(3);
        await openPreferences();
        for (const kind of ['Huts', 'Hostels', 'Hotels', 'Shelters']) { button(kind).click(); await tick(); }
        expect(button('Campsites').disabled).toBe(true);
        expect(draft()).toMatchObject({ days: guessed, stay: ['camp'] });
        expect(draft().daysSet).toBeUndefined();
        const moved = moves.count;
        button('One day more').click(); await tick();
        button('One day fewer').click(); await tick();
        expect(draft()).toMatchObject({ days: guessed, daysSet: true });
        // Each change of days moves every day end, so the map shows the whole trip.
        expect(moves.count).toBe(moved + 2);
    });

    it('suggests the nights again when the preferences change the kinds of place to sleep, and names the kinds in the line', async () => {
        await startApp();
        dayButton(1).click(); await tick();
        await vi.waitFor(() => expect(openTitle()).toContain('Tile town'));
        await openPreferences();
        button('Campsites').click(); await tick();
        expect(openTitle()).not.toContain('Tile town');
        expect(JSON.parse(written()!).stay).toEqual(['hut', 'hostel', 'hotel', 'shelter']);
        expect(document.querySelector('.status-line')?.textContent).toContain('Sleeping in huts, hostels, hotels, shelters');
        expect(preferencesLine().textContent?.trim()).toBe('Route preferences: Touring bike · Balanced · Moderate pace · Huts, Hostels, Hotels, Shelters');
        // All kinds on is any place: the plan stores no choice, and the line names none.
        button('Campsites').click(); await tick();
        expect('stay' in JSON.parse(written()!)).toBe(false);
        expect(preferencesLine().textContent?.trim()).toBe('Route preferences: Touring bike · Balanced · Moderate pace');
        await vi.waitFor(() => expect(openTitle()).toContain('Tile town'));
    });

    it('turns the route there and back and one way again in the trip row, each as one Undo step', async () => {
        await startApp();
        const shapes = () => [...document.querySelectorAll('[aria-label="Route shape"] [role="radio"]')]
            .map(radio => [radio.getAttribute('aria-checked'), radio.textContent?.trim(), radio.getAttribute('aria-label')]);
        const route = () => { const trip = JSON.parse(written()!); return [trip.loop, ...trip.points.map((p: { kind: string; turnaround?: true }) => [p.kind, p.turnaround])]; };
        const status = () => document.querySelector('.status-line')?.textContent;
        const open = route();
        expect(shapes()).toEqual([['true', 'One way', null], ['false', '', 'There and back']]);
        button('There and back').click(); await tick();
        expect(shapes()).toEqual([['false', '', 'One way'], ['true', 'There and back', null]]);
        expect(route()).toEqual([true, ['start', true], ['waypoint', true]]);
        expect(status()).toContain('There and back · the route returns the same way');
        button('Undo').click(); await tick();
        expect(route()).toEqual(open);
        button('Redo').click(); await tick();
        button('One way').click(); await tick();
        expect(route()).toEqual(open);
        expect(status()).toContain('One way · the route ends at the far point');
        // The chosen shape does nothing.
        const edits = vi.mocked(routing.calculateLine).mock.calls.length;
        button('One way').click(); await tick();
        expect([status(), vi.mocked(routing.calculateLine).mock.calls.length]).toEqual([expect.stringContaining('One way · '), edits]);
    });

    it('opens a night of the timeline in the day list and sets the start date in the trip row', async () => {
        // An alpine path gives the route a note.
        const measured = vi.mocked(routing.calculateLine).getMockImplementation()!;
        vi.mocked(routing.calculateLine).mockImplementation(async (...args) => {
            const line = await measured(...args);
            return { ...line, edges: { ...line.edges, sac_scale: line.coordinates.slice(1).map(() => 6) } };
        });
        await startApp();
        await vi.waitFor(() => expect(document.querySelectorAll('.handle')).toHaveLength(2));
        const hidden = ['.trip-row', '.route-notes'];
        for (const row of hidden) expect(document.querySelector(row)).not.toBeNull();
        // The totals of the whole plan stay in the drawer under an open night and with a day open.
        const totals = document.querySelector('.plan-totals')!.textContent;
        document.querySelector<HTMLButtonElement>('.handle')!.click(); await tick(); await tick();
        expect(document.querySelector('.night-seam h2')?.textContent).toBe('Where day 1 ends');
        expect(document.querySelector('.plan-totals')?.textContent).toBe(totals);
        expect(document.activeElement).toBe(button('All days'));
        for (const row of hidden) expect(document.querySelector(row)).toBeNull();
        // The other days leave the list.
        await vi.waitFor(() => expect(document.querySelectorAll('[data-day]')).toHaveLength(2));
        expect(document.querySelector<HTMLElement>('.query-slot')!.style.display).toBe('none');
        button('All days').click(); await tick(); await tick();
        expect(document.activeElement).toBe(button('Choose night 1'));
        button('Trip dates: Any date').click(); await tick();
        const date = document.querySelector<HTMLInputElement>('.trip-row input[type="date"]')!;
        date.value = '2027-06-19';
        date.dispatchEvent(new Event('change', { bubbles: true })); await tick();
        expect(JSON.parse(written()!).startDate).toBe('2027-06-19');
        // The trip row changes the rider's trip, so the suggested nights do not become day ends.
        expect(JSON.parse(written()!).splits).toBeUndefined();
        expect(button('Trip dates: Sat 19 – Mon 21 Jun')).toBeDefined();
        expect(document.querySelector('[data-day="2"] .title small')?.textContent).toBe('Sun 20 Jun');
        dayButton(2).click(); await tick();
        expect(document.querySelector('.trip-row')).toBeNull();
        expect(document.querySelector('.plan-totals')?.textContent).toBe(totals);
    });
});

describe('planner side panel', () => {
    const asRoute = (change: object = {}) => stored.set('trip', JSON.stringify({ ...testTrip(), mode: 'route', ...change }));
    const dayOpen = () => !!openDay();

    it('makes the view follow the type after Undo and Redo', async () => {
        asRoute();
        await startApp();
        button('One day more').click(); await tick();
        await vi.waitFor(() => dayButton(1).click()); await tick();
        expect(dayOpen()).toBe(true);
        await search('campsites');
        button('Undo').click(); await tick();
        expect([!!document.querySelector('ol.route'), dayOpen(), !!document.querySelector('.results')]).toEqual([true, false, false]);
        button('Redo').click(); await tick();
        expect([!!document.querySelector('ol.route'), dayOpen()]).toEqual([false, false]);
        expect(document.querySelector('[aria-label="Number of days"]')?.textContent).toContain('3 days');
    });

    it('closes the map selection and the open night when the type changes', async () => {
        stored.set('trip', JSON.stringify({ ...testTrip(), days: 2 }));
        await startApp();
        await vi.waitFor(() => expect(document.querySelectorAll('.handle')).toHaveLength(1));
        button('One day fewer').click(); await tick();
        button('Map point: Basel').click(); await tick();
        expect(document.querySelector('.callout')).not.toBeNull();
        button('One day more').click(); await tick();
        expect(document.querySelector('.callout')).toBeNull();
        // The open night hides the day count; Undo changes the type there.
        await vi.waitFor(() => expect(document.querySelector('.handle')).not.toBeNull());
        document.querySelector<HTMLButtonElement>('.handle')!.click(); await tick();
        expect(document.querySelector('.night-seam')).not.toBeNull();
        button('Undo').click(); await tick();
        expect(document.querySelector('.night-seam')).toBeNull();
    });

    it('opens the preferences line in the page, keeps it open after a pick, and closes it on Escape only', async () => {
        await startApp();
        expect(preferencesLine().textContent?.trim()).toBe('Route preferences: Touring bike · Balanced · Moderate pace');
        button('Map point: Basel').click(); await tick();
        await openPreferences();
        const choices = () => document.querySelector('[role="group"][aria-label="Choose route preferences"]');
        expect(choices()).not.toBeNull();
        button('Pace').click(); await tick();
        button('Fast').click(); await tick();
        expect([choices() !== null, JSON.parse(written()!).pace]).toEqual([true, 'fast']);
        expect(preferencesLine().textContent).toContain('Fast pace');
        button('Pace').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); await tick();
        expect([choices(), document.activeElement === preferencesLine(), !!document.querySelector('.callout')]).toEqual([null, true, true]);
    });

    it('keeps the preferences line open at a save and a rename, and closes it when another route opens', async () => {
        await startApp();
        await openPreferences();
        const choices = () => document.querySelector('[role="group"][aria-label="Choose route preferences"]');
        button('Pace').click(); await tick();
        button('Fast').click(); await tick();
        document.querySelector<HTMLButtonElement>('.trip-bar .save > button')!.click();
        await vi.waitFor(() => expect(document.querySelector('.trip-bar .save > button')?.textContent?.trim()).toBe('Saved'));
        document.querySelector<HTMLButtonElement>('.trip-bar h1 button')!.click(); await tick();
        const name = document.querySelector<HTMLInputElement>('dialog input')!;
        name.value = 'Lake round';
        name.dispatchEvent(new Event('input', { bubbles: true }));
        name.form!.requestSubmit();
        await vi.waitFor(() => expect(renamed.map(([, name]) => name)).toEqual(['Lake round']));
        await vi.waitFor(() => expect(document.querySelector('main')?.getAttribute('aria-busy')).toBe('false'));
        expect(choices()).not.toBeNull();
        await chooseMore('New route');
        await vi.waitFor(() => expect(document.body.textContent).toContain('Where would you like to ride?'));
        expect(choices()).toBeNull();
    });


    it('makes the side panel with the preferences line inert while the planner is busy', async () => {
        await startApp();
        let finish!: () => void;
        vi.spyOn(Library.prototype, 'setState').mockReturnValue(new Promise(resolve => finish = () => resolve(undefined)));
        await chooseMore('New route');
        await vi.waitFor(() => expect(preferencesLine().closest('[inert]')?.getAttribute('aria-label')).toBe('Trip planning'));
        finish();
        await vi.waitFor(() => expect(preferencesLine().closest('[inert]')).toBeNull());
    });
});

