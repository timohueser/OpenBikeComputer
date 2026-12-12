import type { ProfileAxis } from './profile-axis';

/** Keep the axis fixed while the rider adjusts the selection inside it. A new day, week or route clears the zoom. */
export function profileZoom(base: () => ProfileAxis, selection: () => [number, number] | null, route: () => object | undefined) {
    let zoom = $state<ProfileAxis>();
    const shown = $derived(zoom ?? base());
    const target = $derived.by(() => {
        const part = selection();
        if (!part) return;
        const from = Math.max(shown.from, part[0]), to = Math.min(shown.to, part[1]);
        if (to - from > 1e-6 && to - from < shown.to - shown.from - 1e-6) return { from, to };
    });
    $effect.pre(() => {
        const { from, to } = base();
        void [from, to, route()];
        zoom = undefined;
    });
    $effect.pre(() => {
        const part = selection();
        if (zoom && (!part || part[1] < zoom.from || part[0] > zoom.to)) zoom = undefined;
    });

    return {
        get shown() { return shown; },
        get active() { return !!zoom; },
        get canZoom() { return !!target; },
        apply() { zoom = target; },
        focus([from, to]: [number, number]) { zoom = { from, to }; },
        reset() { zoom = undefined; },
    };
}
