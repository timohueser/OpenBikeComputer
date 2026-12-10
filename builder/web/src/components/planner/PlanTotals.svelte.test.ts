// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, onTestFinished } from 'vitest';
import { settings } from '../../lib/settings/settings.svelte';
import PlanTotals from './PlanTotals.svelte';

let totals: ReturnType<typeof mount> | undefined;
afterEach(async () => { if (totals) await unmount(totals); document.body.replaceChildren(); });

const line = () => [...document.querySelectorAll('.obc-fig > b')].map(value => value.textContent).join(' · ');
// The figures are hidden from a screen reader, which reads each name and its figure written out.
const heard = () => [...document.querySelectorAll('.obc-fig')].map(fig => [...fig.querySelectorAll('span')].map(text => text.textContent).join(' ')).join(' · ');

describe('plan totals', () => {
    it('shows the totals as four figures that a screen reader hears written out, and a dash for a total that is not known', async () => {
        totals = mount(PlanTotals, { target: document.body, props: { distance: 138.31, ascent: 4128, descent: 2351, hours: 10.13 } });
        flushSync();
        expect(line()).toBe('138.3km · 4128m · 2351m · 10:08h');
        expect(heard()).toBe('Distance 138.3 km · Ascent 4128 m · Descent 2351 m · Riding time 10 h 8 m');
        expect([...document.querySelectorAll('.obc-fig > b')].every(figure => figure.getAttribute('aria-hidden') === 'true')).toBe(true);
        settings.units = 'mi';
        onTestFinished(() => { settings.units = 'km'; });
        flushSync();
        expect(line()).toBe('85.9mi · 13543ft · 7713ft · 10:08h');
        settings.units = 'km';
        await unmount(totals);

        totals = mount(PlanTotals, { target: document.body, props: { distance: 3, ascent: null, descent: null, hours: null, walking: true } });
        flushSync();
        expect(line()).toBe('3.0km · — · — · —');
        expect(heard()).toBe('Distance 3.0 km · Ascent unknown · Descent unknown · Walking time unknown');
    });
});
