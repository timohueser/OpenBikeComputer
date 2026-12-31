// @vitest-environment happy-dom
import { mount, unmount } from 'svelte';
import { expect, it } from 'vitest';
import RouteList from './RouteList.svelte';
import type { RoutePoint } from '../../lib/planner/editor';

it('gives a night of a trip of more days its own sign, so the visits have the numbers of the map', () => {
    const kinds: RoutePoint['kind'][] = ['start', 'waypoint', 'night', 'waypoint', 'finish'];
    const stops = kinds.map((kind, i) => ({ distance: i, point: { id: `p${i}`, kind, label: `p${i}`, coordinate: [8, 47] as [number, number] } }));
    const target = document.createElement('div'), none = () => {};
    const list = mount(RouteList, { target, props: { stops, multi: true, onInspect: none, onReorder: none, onRename: none, onRemove: none } });
    expect([...target.querySelectorAll('.sign')].map(sign => sign.textContent)).toEqual(['', '1', '', '2', '']);
    expect(target.querySelectorAll('.sign.night svg')).toHaveLength(1);
    void unmount(list);
});
