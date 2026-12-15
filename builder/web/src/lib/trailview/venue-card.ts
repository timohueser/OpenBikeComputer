import { openingHoursRows } from '../planner/search/opening-hours';
import { websiteLink } from '../planner/contact-links';
import type { PlannerConfig } from '../planner/config';
import { fetchPlaceDetails } from '../planner/search/details';
import type { TrailView } from './engine';
import { NEAR_M } from './terrain/lod';
import { venues, type Venue } from './venues';

function showHours(info: HTMLElement, hours: string) {
    info.replaceChildren();
    if (!hours) return;
    const heading = document.createElement('strong');
    const rows = openingHoursRows(hours);
    heading.textContent = rows ? 'Opening hours' : 'Hours as listed in OpenStreetMap';
    info.append(heading);
    if (!rows) {
        info.append(hours);
        return;
    }
    const schedule = document.createElement('dl');
    for (const { days, periods } of rows) {
        const day = document.createElement('dt'), times = document.createElement('dd');
        day.textContent = days;
        times.textContent = periods.join('\n');
        schedule.append(day, times);
    }
    info.append(schedule);
}

export function venueCard(canvas: HTMLCanvasElement, config: PlannerConfig, hoverMs: number, signal?: AbortSignal) {
    let enabled = false;
    let engine: TrailView, sites: ReturnType<typeof venues>;
    let origin: [number, number] | undefined;
    let revision = 0, request = 0, pinned = false, details: AbortController | undefined;
    let rest: ReturnType<typeof setTimeout>, hover: ReturnType<typeof setTimeout>;
    let ready: Promise<void> | undefined, image: ReturnType<TrailView['landmarkView']>;
    const card = document.createElement('aside');
    card.className = 'venue';
    card.hidden = true;
    canvas.after(card);

    function close() {
        request++;
        clearTimeout(hover);
        details?.abort();
        details = undefined;
        pinned = false;
        origin = undefined;
        if (!card.hidden) {
            card.hidden = true;
            canvas.style.cursor = '';
        }
    }

    function show(place: Venue, x: number, y: number, open: boolean) {
        pinned = open;
        origin = [x, y];
        card.hidden = false;
        card.classList.toggle('open', open);
        canvas.style.cursor = open ? '' : 'pointer';
        const title = document.createElement('strong');
        title.textContent = place.name;
        card.replaceChildren(title);
        if (place.type !== place.name) {
            const type = document.createElement('small');
            type.textContent = place.type;
            card.append(type);
        }
        const position = () => {
            const w = card.offsetWidth, h = card.offsetHeight;
            card.style.left = Math.max(8, Math.min(x - w / 2, canvas.clientWidth - w - 8)) + 'px';
            card.style.top = Math.max(8, y > h + 24 ? y - h - 16 : Math.min(y + 16, canvas.clientHeight - h - 8)) + 'px';
        };
        if (open) {
            const button = document.createElement('button');
            button.setAttribute('aria-label', 'Close place details');
            button.textContent = '×';
            button.onclick = close;
            card.append(button);
            const info = document.createElement('div');
            card.append(info);
            const link = (href: string) => {
                const a = document.createElement('a');
                a.textContent = new URL(href).hostname.replace(/^www\./, '') + ' ↗';
                a.href = href;
                a.target = '_blank';
                a.rel = 'noopener noreferrer';
                card.append(a);
            };
            if (place.source) {
                details = new AbortController();
                const { signal } = details;
                info.textContent = 'Looking up details…';
                fetchPlaceDetails(config.search, place.source, place.at, signal).then(result => {
                    if (signal.aborted) return;
                    showHours(info, result?.opening_hours ?? '');
                    const url = websiteLink(result?.website);
                    if (url) link(url);
                    position();
                }).catch(() => {
                    if (signal.aborted) return;
                    info.textContent = 'Details unavailable';
                    position();
                });
            }
        }
        position();
    }

    // Labels can arrive before buildings. Reuse depth for picking only once the near scene has drawn.
    function snapshot() {
        if (image) return image;
        const view = engine.landmarkView();
        if (enabled && engine.near()) image = view;
        return view;
    }

    function moved() {
        if (!enabled) return;
        if (ready) close();
        image = ready = undefined;
        clearTimeout(rest);
        const version = ++revision;
        rest = setTimeout(() => {
            const { lon, lat } = engine.view;
            ready = engine.nearReady().then(() => {
                if (version === revision) return sites.prepare([lon, lat], () => version === revision);
            }).catch(error => console.warn('Nearby places unavailable', error));
        }, 600);
    }

    function point(x: number, y: number, open: boolean, blocked: boolean) {
        if (!enabled || (pinned && !open)) return;
        if (open || blocked || (origin && Math.hypot(x - origin[0], y - origin[1]) > 8)) close();
        if (!ready || blocked) return;
        pinned = open;
        const id = ++request;
        clearTimeout(hover);
        hover = setTimeout(async () => {
            try {
                await ready;
                if (id !== request) return;
                const view = await (image ??= engine.landmarkView());
                if (id !== request) return;
                const p = view?.surface(x, y);
                const place = p && p.distance < NEAR_M && await sites.pick(p.at);
                if (id !== request) return;
                if (place) show(place, x, y, open);
                else close();
            } catch { if (id === request) close(); }
        }, open ? 0 : hoverMs);
    }
    function set(active: boolean) {
        if (enabled === active) return;
        enabled = active;
        if (enabled) moved();
        else {
            revision++;
            clearTimeout(rest);
            close();
            image = ready = undefined;
            sites.clear();
        }
    }
    canvas.addEventListener('pointerleave', () => { if (!pinned) close(); }, { signal });
    canvas.parentElement!.addEventListener('keydown', event => {
        if (event.key !== 'Escape' || card.hidden || event.defaultPrevented) return;
        if (pinned) {
            event.preventDefault();
            canvas.focus();
        }
        close();
    }, { signal });
    signal?.addEventListener('abort', () => {
        revision++;
        clearTimeout(rest);
        close();
        card.remove();
    });
    return { point, moved, set, snapshot, start(viewer: TrailView) { engine = viewer; sites = venues(engine, config.places); } };
}
