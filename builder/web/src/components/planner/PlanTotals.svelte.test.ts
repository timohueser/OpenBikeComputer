// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, onTestFinished } from 'vitest';
import { settings } from '../../lib/settings/settings.svelte';
import PlanTotals from './PlanTotals.svelte';

let totals: ReturnType<typeof mount> | undefined;
afterEach(async () => { if (totals) await unmount(totals); document.body.replaceChildren(); });

/** The text of `element` without the parts that `skip` selects. */
function text(element: Element, skip: string) {
    const copy = element.cloneNode(true) as Element;
    copy.querySelectorAll(skip).forEach(part => part.remove());
    return copy.textContent!.replace(/\s+/g, ' ').trim();
}
const seen = () => [...document.querySelectorAll('.plan-totals dd')].map(value => text(value, '.spoken')).join(' · ');
const heard = () => [...document.querySelectorAll('.plan-totals .obc-fig')]
    .map(figure => `${figure.querySelector('dt')!.textContent} ${text(figure.querySelector('dd')!, '[aria-hidden="true"]')}`).join(' · ');

describe('plan totals', () => {
    it('shows the totals as four figures under the name of the plan, and a dash for a total that is not known', async () => {
        totals = mount(PlanTotals, { target: document.body, props: { distance: 138.31, ascent: 4128, descent: 2351, hours: 10.13 } });
        flushSync();
        expect(document.querySelector('dl')?.getAttribute('aria-label')).toBe('Whole plan');
        expect(seen()).toBe('138.3 km · 4128 m · 2351 m · 10:08h');
        expect(heard()).toBe('Distance 138.3 km · Ascent 4128 m · Descent 2351 m · Riding time 10 h 8 m');
        settings.units = 'mi';
        onTestFinished(() => { settings.units = 'km'; });
        flushSync();
        expect(seen()).toBe('85.9 mi · 13543 ft · 7713 ft · 10:08h');
        settings.units = 'km';
        await unmount(totals);

        totals = mount(PlanTotals, { target: document.body, props: { distance: 3, ascent: null, descent: null, hours: null, walking: true } });
        flushSync();
        expect(seen()).toBe('3.0 km · — · — · —');
        expect(heard()).toBe('Distance 3.0 km · Ascent unknown · Descent unknown · Walking time unknown');
    });
});
