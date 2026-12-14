import './names.css';
import type { PlannerConfig } from '../planner/config';
import type { TrailView } from './engine';
import type { Pointer } from './frame/controls';
import { venueCard } from './venue-card';
import { nearby, type Landmark } from './landmarks';

const REST_MS = 600, HOVER_MS = 250, PREFETCH_MS = 120, REACH_PX = 28, PRECISE_PX = 5;
const mountain = (place: Landmark) => place.kind === 'summit' || place.kind === 'pass';
type Anchor = { place: Landmark; x: number; y: number; score: number };

/** In a cluster, keep the path from the dot to its label clear. A precise hit can still pick a side summit. */
export function landmarkAt(anchors: readonly Anchor[], shown: ReadonlyMap<Anchor, DOMRectReadOnly>, x: number, y: number): Anchor | undefined {
    let best: Anchor | undefined, reach = REACH_PX;
    for (const [a, rect] of shown) {
        if (x >= rect.left - PRECISE_PX && x <= rect.right + PRECISE_PX && y >= rect.top - PRECISE_PX && y <= rect.bottom + PRECISE_PX) return mountain(a.place) ? a : undefined;
        if (!mountain(a.place)) continue;
        if (Math.hypot(a.x - x, a.y - y) <= 3) return a;
        if (Math.abs(x - a.x) <= PRECISE_PX && y > rect.bottom && y < a.y - PRECISE_PX) return a;
    }
    for (const a of anchors) {
        if (!mountain(a.place)) continue;
        const d = Math.hypot(a.x - x, a.y - y);
        if (d >= reach) continue;
        if (d > PRECISE_PX && !shown.has(a) && [...shown.keys()].some(b => mountain(b.place) && Math.hypot(b.x - a.x, b.y - a.y) < REACH_PX)) continue;
        best = a;
        reach = d;
    }
    return best;
}

function label({ x, y, place }: Anchor, focus: boolean): HTMLElement {
    const node = document.createElement('div');
    node.className = focus ? 'landmark focus' : 'landmark';
    node.style.left = x + 'px';
    node.style.top = y + 'px';
    node.textContent = place.name;
    node.classList.add(place.kind);
    if (focus) {
        // Shorten the stem where the elevation would otherwise fall outside the view.
        node.style.setProperty('--stem', Math.min(24, Math.max(4, y - 46)) + 'px');
        const detail = document.createElement('small');
        const kind = place.kind === 'pass' ? 'Pass' : '';
        detail.textContent = [kind, place.ele != null && place.ele + ' m'].filter(Boolean).join(' · ');
        if (detail.textContent) node.append(detail);
    }
    return node;
}

type Placed = { anchor: Anchor; rect: DOMRect; node: HTMLElement };

function overlaps(a: Placed, b: Placed, gap: number): boolean {
    const [upper, lower] = a.rect.top <= b.rect.top ? [a, b] : [b, a];
    const r = upper.rect, s = lower.rect;
    if (r.left >= s.right + gap || r.right <= s.left - gap) return false;
    if (r.bottom + gap > s.top) return true;
    // Below the text only the narrow stem can cover the lower name.
    const { x, y } = upper.anchor;
    return y + gap > s.top && x > s.left - gap && x < s.right + gap;
}

/** A summit stands out when the sky or a more distant ridge shows above it and down both flanks.
 * Sample the depth image already read for picking, only once the camera has stopped. */
export function prominence(x: number, y: number, ahead: number, height: number, depthAt: (x: number, y: number) => number) {
    const above = depthAt(x, y - 6);
    // At the skyline measure the drop against sky. On a near ridge look for a step in depth.
    const skyline = above >= 120000;
    const behind = skyline ? 120000 : ahead * 1.08;
    const step = Math.max(12, height / 40);
    function flank(side: number) {
        let open = 0;
        for (let i = 1; i <= 3; i++) {
            const dx = step * i;
            if (depthAt(x + side * dx, y + dx * 0.2) > behind) open++;
            if (depthAt(x + side * dx, y + dx * 0.5) > behind) open++;
        }
        return open / 6;
    }
    const left = flank(-1), right = flank(1);
    const crest = skyline ? 1 : above > behind ? 0.65 : 0;
    return crest + 0.75 * Math.min(left, right) + 0.25 * Math.max(left, right);
}

/** Only labels that actually made it onto the image reserve space. Give minor ridges more space than distinct summits. */
export function candidates(labels: Placed[], height: number) {
    const kept: Placed[] = [];
    for (const item of labels) {
        const a = item.anchor;
        // The clearest summits can sit about one label apart. A shoulder needs an open stretch of ridge.
        const radius = Math.max(76, height * Math.max(0.115, Math.min(0.3, 0.45 - 0.16 * a.score)));
        if (kept.some(other => {
            const b = other.anchor;
            if (!mountain(a.place) || !mountain(b.place)) return overlaps(item, other, 12);
            return Math.hypot(a.x - b.x, (a.y - b.y) / 1.4) < radius || overlaps(item, other, 6);
        })) continue;
        kept.push(item);
    }
    return kept;
}

export type Overlays = { peaks: 'off' | 'point' | 'rest'; towns: boolean; poi: boolean };

export function landmarkNames(canvas: HTMLCanvasElement, config: PlannerConfig, signal?: AbortSignal) {
    const layer = document.createElement('div');
    layer.className = 'landmarks';
    const poi = venueCard(canvas, config, HOVER_MS, signal);
    canvas.after(layer);
    let peaks: Overlays['peaks'] = 'off', towns = false;
    const atRest = () => peaks === 'rest' || towns;

    // The pointer and the projected landmarks are relative to the canvas inside the planner dialog.
    function bounds(node: HTMLElement, origin: DOMRect) {
        const rect = node.getBoundingClientRect();
        return new DOMRect(rect.left - origin.left, rect.top - origin.top, rect.width, rect.height);
    }

    let engine: TrailView, revision = 0, requested = false;
    let anchors: Anchor[] = [], focus: Anchor | undefined, revealAt = 0, pointer: [number, number] | undefined;
    let resting: Placed[] = [], popup: HTMLElement | undefined;
    let timer: ReturnType<typeof setTimeout>, hover: ReturnType<typeof setTimeout>;
    const shown = new Map<Anchor, DOMRect>();

    function fits({ rect }: Placed) {
        return rect.left >= 4 && rect.right <= canvas.clientWidth - 4 && rect.top >= 4 && rect.bottom <= canvas.clientHeight - 4;
    }

    function draw() {
        // In an overhead view even a tall mountain can have no visible silhouette.
        const threshold = Math.max(0, 1 + Math.min(0, engine.view.pitch) / 45);
        const names = anchors.filter(a => !mountain(a.place) || (peaks === 'rest' && a.score >= threshold));
        const nodes = names.map(a => label(a, false));
        layer.append(...nodes);
        const origin = layer.getBoundingClientRect();
        const labels = nodes.map((node, i) => ({ anchor: names[i], node, rect: bounds(node, origin) }));
        resting = candidates(labels.filter(fits), canvas.clientHeight);
        for (const item of resting) {
            shown.set(item.anchor, item.rect);
            item.node.classList.add('resting');
        }
        for (const item of labels) if (!shown.has(item.anchor)) item.node.remove();
    }

    // Hover never reruns the layout. Only the card and the names it covers change.
    function highlight(anchor?: Anchor) {
        popup?.remove();
        popup = undefined;
        focus = anchor;
        shown.clear();
        let card: Placed | undefined;
        if (anchor) {
            popup = label(anchor, true);
            if (resting.some(item => item.anchor === anchor)) popup.classList.add('expanded');
            layer.append(popup);
            const item = { anchor, node: popup, rect: bounds(popup, layer.getBoundingClientRect()) };
            if (fits(item)) {
                card = item;
                shown.set(anchor, item.rect);
            } else popup.remove();
        }
        for (const item of resting) {
            item.node.hidden = !!card && (item.anchor === anchor || overlaps(card, item, 4));
            if (!item.node.hidden) shown.set(item.anchor, item.rect);
        }
    }

    function point() {
        clearTimeout(hover);
        const best = pointer && landmarkAt(anchors, shown, ...pointer);
        if (best === focus) return best;
        if (focus) highlight();
        if (best) {
            const remaining = shown.has(best) ? 0 : revealAt - performance.now();
            if (remaining > 0) hover = setTimeout(() => highlight(best), remaining);
            else highlight(best);
        }
        return best;
    }

    async function settle(version: number) {
        await engine.eyeReady();
        if (version !== revision) return;
        const view = await poi.snapshot();
        if (!view || version !== revision) return;
        const nearbyPlaces = await nearby(view, peaks !== 'off' ? config.places : undefined, towns ? config.basemap : undefined);
        if (version !== revision || !nearbyPlaces) return;
        const { places, centres } = nearbyPlaces;
        const points = places.length ? await view.project(places.map(p => [p.lon, p.lat])) : [];
        if (version !== revision) return;
        const { width, height } = view;
        // As the view tilts down, favour the centre of the image over the skyline.
        const centre = Math.max(0, -engine.view.pitch / 90);
        anchors = [...places, ...centres.keys()].flatMap((place, i) => {
            const p = points[i] ?? centres.get(place);
            if (!p) return [];
            const { x, y, distance } = p, { kind } = place;
            const offset = Math.hypot(x / width - 0.5, y / height - 0.5);
            let score: number;
            if (mountain(place)) {
                const relief = peaks === 'rest' && 'ahead' in p ? prominence(x, y, p.ahead, height, view.depthAt) : 0;
                const position = (1 - centre) * y / height + centre * offset;
                score = relief + (place.ele ?? 0) / 6500 + 0.35 / (1 + distance / 12000) - 0.4 * position;
                if (kind === 'pass') score -= 0.25;
            } else if (kind === 'lake') {
                score = 5;
            } else {
                const near = kind === 'city' ? 2000 : kind === 'town' ? 1000 : 500;
                const far = kind === 'city' ? Infinity : kind === 'town' ? 32000 : 18000;
                if (distance < near || distance > far) return [];
                const rank = kind === 'city' ? 3 : kind === 'town' ? 2 : 1;
                score = rank + Math.log10(1 + (place.population || 500)) / 8 - distance / 60000;
            }
            return [{ place, x, y, score }];
        }).sort((a, b) => b.score - a.score);
        draw();
        point();
    }

    function load(delay: number) {
        if (!engine || requested) return;
        requested = true;
        const version = revision;
        timer = setTimeout(() => settle(version).catch(error => {
            if (version === revision) { requested = false; console.warn('Landmark names unavailable', error); }
        }), delay);
    }

    function reset() {
        if (!requested && !atRest()) return;
        revision++;
        clearTimeout(timer);
        clearTimeout(hover);
        shown.clear();
        if (layer.firstChild) layer.replaceChildren();
        anchors.length = resting.length = 0;
        popup = undefined;
        pointer = focus = undefined;
        requested = false;
        if (atRest() && !signal?.aborted) load(REST_MS);
    }

    function inspect(x: number, y: number, click: boolean) {
        // Measure from the last movement, even within a single target or while labels load.
        pointer = [x, y];
        revealAt = click ? 0 : performance.now() + HOVER_MS;
        const peak = peaks !== 'off' && point();
        poi.point(x, y, click, !!peak);
        if (peaks === 'point') load(click ? 0 : PREFETCH_MS);
    }
    const controls: Pointer = {
        onhover: (x, y) => inspect(x, y, false),
        onclick: (x, y) => inspect(x, y, true),
    };
    canvas.addEventListener('pointerleave', event => {
        if (event.pointerType === 'touch') return;
        pointer = undefined;
        point();
    }, { signal });
    function moved() {
        poi.moved();
        reset();
    }
    function set(options: Overlays) {
        poi.set(options.poi);
        if (peaks === options.peaks && towns === options.towns) return;
        peaks = options.peaks;
        towns = options.towns;
        reset();
    }
    addEventListener('resize', moved, { signal });
    signal?.addEventListener('abort', () => {
        reset();
        layer.remove();
    });
    return { controls, moved, set, start(viewer: TrailView) { engine = viewer; poi.start(viewer); } };
}
