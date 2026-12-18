import * as maplibregl from 'maplibre-gl';
import { placeCallout, TIP, type Box } from './callout-placement';
import type { Coordinate } from './map-types';

export type MapCallout = { show(at: Coordinate | null): void; refit(pan: boolean): void; keepView(): void; remove(): void };

/**
 * A popup with `content` on `map`, anchored where it fits inside `free()`, the free box of the map. Above and below its
 * point, its tip is under the part of the content marked `data-aim`, so that part is straight over the point. The content gets
 * the room of that box, less the offset, the tip and the outline of the popup, as `--callout-width` and `--callout-room`.
 * Content that this room would cut gets `free(true)`, the box with the room of what can give way to a popup, and the
 * popup has the class `whole`. A move of the map
 * anchors it again; a change of the size of the content, and the end of the move that `show` starts, also pan the map
 * the least distance when it fits nowhere. A pan never starts from a move, so one pan does not start another.
 */
export function mapCallout(map: maplibregl.Map, content: HTMLElement, { free, offset }: { free: (whole?: boolean) => Box; offset: number }): MapCallout {
    let popup: maplibregl.Popup | undefined, at: Coordinate | null = null, shown: string | undefined;

    let pending = false, keepView = false;
    function refit(pan: boolean) {
        if (!popup || !at) return;
        const { x, y } = map.project(at);
        // The popup is the content in its outline: the outline counts in the room and in the size.
        const frame = content.parentElement ?? content;
        const outline = [frame.offsetWidth - content.offsetWidth, frame.offsetHeight - content.offsetHeight];
        const room = (box: Box) => box.bottom - box.top - offset - TIP - outline[1];
        let box = free();
        content.style.setProperty('--callout-width', `${box.right - box.left - outline[0]}px`);
        // The first part of the content is what the room limits: its full height says whether the room cuts it.
        const whole = (content.firstElementChild?.scrollHeight ?? 0) > room(box);
        if (whole) box = free(true);
        popup.getElement()?.classList.toggle('whole', whole);
        content.style.setProperty('--callout-room', `${room(box)}px`);
        const width = frame.offsetWidth, aim = content.querySelector<HTMLElement>('[data-aim]');
        const tip = aim ? aim.getBoundingClientRect().left + aim.offsetWidth / 2 - frame.getBoundingClientRect().left : width / 2;
        const placed = placeCallout([x, y], [width, frame.offsetHeight], box, offset, tip);
        const key = `${placed.anchor} ${tip} ${width}`;
        if (key !== shown) {
            shown = key;
            popup.options.anchor = placed.anchor;
            // A number offset as MapLibre spreads it over the anchors, with the shift of the tip above and below.
            const corner = Math.round(offset / Math.SQRT2), shift = width / 2 - tip;
            popup.setOffset({ center: [0, 0], top: [shift, offset], bottom: [shift, -offset], left: [offset, 0], right: [-offset, 0],
                'top-left': [corner, corner], 'top-right': [-corner, corner], 'bottom-left': [corner, -corner], 'bottom-right': [-corner, -corner] });
            popup.getElement()?.style.setProperty('--callout-tip', `${tip}px`);
        }
        if (!pan || keepView) return;
        const duration = matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 400;
        // A pan cancels a flight to the selected place. Measure again at the destination instead.
        if (map.isMoving()) pending = true;
        else if (placed.pan[0] || placed.pan[1]) map.panBy(placed.pan, { duration }, { preserveSearch: true });
    }

    const move = () => refit(false);
    const settle = () => requestAnimationFrame(() => refit(true));
    const end = () => {
        if (pending) settle();
        pending = false;
    };
    const observer = new ResizeObserver(settle);
    map.on('move', move);
    map.on('moveend', end);
    observer.observe(content);

    return {
        // A rider can interrupt a flight while a pan to its popup is still queued.
        keepView() { keepView = true; },
        show(next) {
            keepView = pending = false;
            at = next;
            if (!at) {
                popup?.remove();
                [popup, shown] = [undefined, undefined];
                return;
            }
            // Callout manages focus. A place preview must leave the arrow keys in the overnight list.
            popup ??= new maplibregl.Popup({ focusAfterOpen: false, closeButton: false, closeOnClick: false, offset, maxWidth: 'none', anchor: 'bottom', className: 'map-callout' })
                .setDOMContent(content);
            // Adding an open popup again takes it out of the page first, and the focus in it with it.
            popup.setLngLat(at);
            if (!popup.isOpen()) popup.addTo(map);
            refit(false);
            settle();
        },
        refit,
        remove() {
            map.off('move', move);
            map.off('moveend', end);
            observer.disconnect();
            popup?.remove();
            // A frame or a moveend that is still queued then pans nothing.
            [popup, at] = [undefined, null];
        },
    };
}
