// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { expect, it } from 'vitest';
import PlaceDetails from './PlaceDetails.svelte';
import { withDetails, type SearchPlace } from '../../lib/planner/search/types';
import type { Place } from '../../lib/planner/editor';

it('names the height of a pass with its kind', () => {
    const place: Place = { id: 'n1', kind: 'place', placeKind: 'pass', label: 'Albulapass', coordinate: [9.83, 46.58], category: 'pass', description: 'Pass' };
    const found = { source: 'n1', name: 'Albulapass', kind: 'pass', city: 'Bergün', ele: 2315 } as SearchPlace;
    const shown = mount(PlaceDetails, { target: document.body, props: { place: withDetails(place, found) } });
    flushSync();
    expect(document.querySelector('.kind')!.textContent).toBe('pass · 2,315 m · Bergün');
    unmount(shown);
});
