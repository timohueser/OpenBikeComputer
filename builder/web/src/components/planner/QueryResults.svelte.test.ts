// @vitest-environment happy-dom
import { settings } from '../../lib/settings/settings.svelte';
import { mount, tick, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import QueryResults from './QueryResults.svelte';
import { dayColor } from '../../lib/planner/day-colors';
import { ICON_PATHS } from '../../lib/ui/Icon.svelte';
import { placeIcon } from '../../lib/planner/poi-kinds';
import type { SearchPlace } from '../../lib/planner/search/types';

const days = [{ number: 1, from: 0, to: 60 }, { number: 3, from: 60, to: 120 }];
const place = (source: string, kind: string, position?: SearchPlace['position']): SearchPlace =>
    ({ source, name: source, kind, lon: 8, lat: 47, city: 'Eich', region: '', distance: 2.34, position, precision: 'place' });
let component: ReturnType<typeof mount> | undefined;
afterEach(async () => { if (component) await unmount(component); component = undefined; document.body.replaceChildren(); });
/** Each row as its second line and its distance column. */
async function show(results: SearchPlace[], props: Record<string, unknown> = {}) {
    if (component) await unmount(component);
    document.body.replaceChildren();
    component = mount(QueryResults, { target: document.body, props: { attribution: 'OSM', days, theme: 'light', selectedId: null,
        state: { loading: false, error: '', answer: { type: 'places', request: { type: 'places', what: ['hotel'] }, results, area: 'Along the route' } },
        onSelect() {}, onApply() {}, onMore() {}, onRetry() {}, onStretch() {}, ...props } });
    await tick();
    return [...document.querySelectorAll('.place-row')].map(row => [...row.querySelectorAll('small, .distance b, .distance span')].map(line => line.textContent));
}
describe('search results', () => {
    it('groups results along a trip by riding day and shows their km marks', async () => {
        const rows = await show([place('a', 'hotel', { along: 5.84, distance: 0.21 }), place('b', 'hotel', { along: 60, distance: 0.04 }), place('c', 'hotel', { along: 61, distance: 0 })]);
        const heads = [...document.querySelectorAll<HTMLElement>('.day-head')];
        expect(heads.map(head => head.textContent)).toEqual(['Day 1', 'Day 3']);
        expect(heads[1].nextElementSibling?.querySelector('strong')?.textContent).toBe('c');
        expect(heads[1].querySelector('span')!.style.background).toBe(dayColor(2, 'light'));
        expect(rows).toEqual([['Hotel · Eich', 'km 5.8', '210\u00a0m off'], ['Hotel · Eich', 'km 60.0', '40\u00a0m off'], ['Hotel · Eich', 'km 61.0', 'on route']]);
    });
    it('shows short offsets in the rider’s units', async ({ onTestFinished }) => {
        settings.units = 'mi';
        onTestFinished(() => { settings.units = 'km'; });
        expect(await show([place('a', 'hotel', { along: 1.61, distance: .25 })]))
            .toEqual([['Hotel · Eich', 'mi 1.0', '0.2\u00a0mi off']]);
    });
    it('shows no day headings for results ranked out of route order', async () => {
        await show([place('a', 'campsite', { along: 70, distance: 0.1 }), place('b', 'campsite', { along: 50, distance: 0.1 }), place('c', 'campsite', { along: 80, distance: 0.1 })]);
        expect(document.querySelector('.day-head')).toBeNull();
    });
    it('names the kind even for a single kind, and shows distance without a route', async () => {
        expect(await show([place('a', 'hotel'), place('b', 'hotel')])).toEqual([['Hotel · Eich', '2.3 km'], ['Hotel · Eich', '2.3 km']]);
        expect(document.querySelector('.day-head')).toBeNull();
        expect(await show([place('a', 'hotel'), place('b', 'campsite')])).toEqual([['Hotel · Eich', '2.3 km'], ['Campsite · Eich', '2.3 km']]);
    });
    it('distinguishes namesakes and selects the source described by each row', async () => {
        const onSelect = vi.fn();
        const places = ['village', 'train_station', 'restaurant', 'street', 'address'].map((kind, i) => ({
            ...place('n' + i, kind), name: 'Engelberg', lon: 8 + i / 100, country: 'ch', city: 'Engelberg', region: 'Obwalden',
        }));
        Object.assign(places[3], { precision: 'street', city: 'Eriz', region: 'Bern' });
        Object.assign(places[4], { precision: 'house', name: 'Dorfstrasse 5' });
        const rows = await show(places, { onSelect });
        expect(rows.map(row => row[0])).toEqual(['Village · Obwalden · CH', 'Station · Obwalden · CH', 'Restaurant · Obwalden · CH',
            'Street location only · Eriz · Bern · CH', 'Address · Engelberg · Obwalden · CH']);
        const icons = [...document.querySelectorAll('.place-row .place-icon')];
        expect(icons.map(icon => icon.querySelector('path')?.getAttribute('d'))).toEqual([
            ICON_PATHS.settlement, placeIcon('station'), placeIcon('food'), ICON_PATHS.street, ICON_PATHS.address,
        ]);
        expect(icons.map(icon => icon.classList.contains('geographic'))).toEqual([true, false, false, true, true]);
        expect(icons[3].classList.contains('street')).toBe(true);
        expect([...document.querySelectorAll('.place-row small b')].map(b => b.textContent))
            .toEqual(['Village', 'Station', 'Restaurant', 'Street location only', 'Address']);
        document.querySelectorAll<HTMLButtonElement>('.place-row').forEach(button => button.click());
        expect(onSelect.mock.calls.map(([p]) => [p.id, p.placeKind, p.coordinate, p.label]))
            .toEqual(places.map(p => [p.source, p.kind, [p.lon, p.lat], p.name]));
        expect(onSelect.mock.calls[3][0].description).toBe('Street location only');
    });
    it('keeps locality secondary when the name already says the kind', async () => {
        expect(await show([{ ...place('n1', 'restaurant'), name: 'Restaurant' }])).toEqual([['Eich', '2.3 km']]);
        expect(document.querySelector('.place-row small b')).toBeNull();
    });
    it('gives each place the action of "Find", amber on the first where it applies, and says what an action changed with "Undo"', async () => {
        const onAct = vi.fn(), onUndo = vi.fn(), none = () => ({});
        const actions = () => [...document.querySelectorAll<HTMLButtonElement>('.result .act')]
            .map(button => [button.getAttribute('aria-label'), button.classList.contains('obc-amber'), button.disabled]);
        await show([place('a', 'hotel'), place('b', 'hotel')], { action: { button: 'Add as a stop', chosen: false, check: none } });
        expect(actions()).toEqual([['Add as a stop: a, Hotel · Eich', false, false], ['Add as a stop: b, Hotel · Eich', false, false]]);
        // A place where the action cannot apply has it off, with the reason once, over the first such place; a place that
        // is a stop already has none.
        const check = ({ source }: SearchPlace) => source === 'a' ? { reason: 'The last day ends at the finish.' } : source === 'c' ? { point: 'Stop on Day 3' } : {};
        await show([place('c', 'hotel'), place('b', 'hotel'), place('a', 'hotel')], { action: { button: 'End the day here', chosen: true, check }, done: 'Day 1 now ends at b', onAct, onUndo });
        expect(actions()).toEqual([['End the day here: b, Hotel · Eich', true, false], ['End the day here: a, Hotel · Eich', false, true]]);
        const reason = document.querySelector('.reason')!;
        expect([reason.textContent, reason.nextElementSibling!.querySelector('strong')?.textContent, document.querySelector('.result .point')?.textContent]).toEqual(['The last day ends at the finish.', 'a', 'Stop on Day 3']);
        document.querySelector<HTMLButtonElement>('.result .act')!.click();
        expect(onAct).toHaveBeenCalledWith(expect.objectContaining({ source: 'b' }));
        expect(document.querySelector('.done')?.textContent).toBe('Day 1 now ends at bUndo');
        // "Undo" takes its line away, so the focus goes to the row of the place of the action.
        document.querySelector<HTMLButtonElement>('.done button')!.click();
        expect([onUndo.mock.calls.length, document.activeElement]).toEqual([1, document.querySelectorAll('.place-row')[1]]);
        // While the list loads, no action applies to a place that may have moved.
        await show([place('b', 'hotel')], { action: { button: 'Route here', chosen: true, check: none }, state: { loading: true, error: '',
            answer: { type: 'places', request: { type: 'places', what: ['hotel'] }, results: [place('b', 'hotel')] } } });
        expect(actions()).toEqual([['Route here: b, Hotel · Eich', true, true]]);
    });
    it('shows a change of the plan that the slots cannot hold as one action row with "Apply"', async () => {
        const onApply = vi.fn();
        const changes = [{ op: 'route' as const, points: [{ coordinate: [8, 47] as [number, number], label: 'Freiburg' }, { coordinate: [9, 47] as [number, number], label: 'Konstanz', detail: 'Altstadt' }] }];
        component = mount(QueryResults, { target: document.body, props: { attribution: 'OSM', days, theme: 'light', selectedId: null, onApply,
            state: { loading: false, error: '', answer: { type: 'change', request: { type: 'route', from: { name: 'Freiburg' }, to: { name: 'Konstanz' } }, description: 'Route from Freiburg to Konstanz', changes } },
            onSelect() {}, onMore() {}, onRetry() {}, onStretch() {} } });
        await tick();
        expect([...document.querySelectorAll('.action-row :is(strong, small, button)')].map(node => node.textContent)).toEqual(['Route from Freiburg to Konstanz', 'Freiburg · Konstanz, Altstadt', 'Apply']);
        document.querySelector<HTMLButtonElement>('.action-row button')!.click();
        expect(onApply).toHaveBeenCalledOnce();
    });
    it('shows the area of an empty list without a count', async () => {
        await show([]);
        expect(document.querySelector('.result-heading')?.textContent).toBe('Along the route');
    });
    it('gives a stretch of the list as its km from the answer, also where the route passes the same road twice', async () => {
        const onStretch = vi.fn();
        // Out and back: the climb at km 40–45 lies on the road of km 15–20.
        const line: [number, number][] = [[8.02, 47], [8.01, 47]];
        component = mount(QueryResults, { target: document.body, props: { attribution: 'OSM', days, theme: 'light', selectedId: null,
            state: { loading: false, error: '', answer: { type: 'stretches', request: { type: 'stretches', what: 'climb' }, stretches: [{ from: 40, to: 45, label: 'Climb', coordinates: line }] } },
            onSelect() {}, onApply() {}, onMore() {}, onRetry() {}, onStretch } });
        await tick();
        document.querySelector<HTMLButtonElement>('.stretch')!.click();
        expect(onStretch).toHaveBeenCalledWith([40, 45]);
    });
});
