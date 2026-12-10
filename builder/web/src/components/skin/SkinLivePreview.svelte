<script lang="ts">
    import { onMount } from "svelte";
    import type { SkinEntry } from "../../lib/catalog/manifest";
    import { openLiveSkinPreview, type LivePreviewStats, type LiveSkinPreview } from "../../lib/skin/preview";
    import {
        combineWheelZoom,
        keyboardCameraAction,
        PreviewDragSession,
        wheelZoomFactor,
    } from "../../lib/skin/previewInteraction";
    import Icon from "../../lib/ui/Icon.svelte";

    let {
        schemaJson,
        lightSkin,
        darkSkin,
        dark,
    }: { schemaJson: string; lightSkin: SkinEntry; darkSkin: SkinEntry; dark: boolean } = $props();

    let canvas = $state<HTMLCanvasElement>();
    let preview = $state<LiveSkinPreview | null>(null);
    let loading = $state(true);
    let error = $state<string | null>(null);
    let stats = $state<LivePreviewStats | null>(null);
    let announcedStatus = $state("");
    let dragging = $state(false);
    let renderRaf = 0;
    let wheelRaf = 0;
    let wheelFactor = 1;
    let wheelPoint = { x: 120, y: 120 };
    let announceTimer: ReturnType<typeof setTimeout> | undefined;
    const drag = new PreviewDragSession();

    function paint() {
        if (!canvas || !preview) return;
        const pixels = new Uint8ClampedArray(preview.frame());
        const context = canvas.getContext("2d");
        if (!context) {
            error = "This browser cannot draw the live preview.";
            return;
        }
        context.putImageData(new ImageData(pixels, preview.width, preview.height), 0, 0);
        const nextStats = preview.stats();
        stats = nextStats;
        scheduleAnnouncement(nextStats);
    }

    function queuePaint(light: string, darkStyle: string, useDark: boolean) {
        if (!preview) return;
        cancelAnimationFrame(renderRaf);
        renderRaf = requestAnimationFrame(() => {
            try {
                preview?.setStyles(light, darkStyle);
                preview?.setTheme(useDark);
                paint();
                error = null;
            } catch (cause) {
                error = cause instanceof Error ? cause.message : String(cause);
            }
        });
    }

    function logicalPoint(event: { clientX: number; clientY: number }): { x: number; y: number } {
        if (!canvas || !preview) return { x: 0, y: 0 };
        const rect = canvas.getBoundingClientRect();
        return {
            x: ((event.clientX - rect.left) * preview.width) / Math.max(rect.width, 1),
            y: ((event.clientY - rect.top) * preview.height) / Math.max(rect.height, 1),
        };
    }

    function renderCamera(action: () => void) {
        if (!preview) return;
        action();
        paint();
        error = null;
    }

    function pointerDown(event: PointerEvent) {
        if (!preview || !event.isPrimary || (event.pointerType === "mouse" && event.button !== 0)) return;
        const point = logicalPoint(event);
        if (!drag.begin(event.pointerId, point.x, point.y)) return;
        event.currentTarget instanceof HTMLElement && event.currentTarget.focus();
        canvas?.setPointerCapture(event.pointerId);
        dragging = true;
        clearTimeout(announceTimer);
        event.preventDefault();
    }

    function pointerMove(event: PointerEvent) {
        const point = logicalPoint(event);
        const delta = drag.move(event.pointerId, point.x, point.y);
        if (!delta) return;
        event.preventDefault();
        renderCamera(() => preview?.panBy(delta.dx, delta.dy));
    }

    function endPointer(event: PointerEvent) {
        if (!drag.end(event.pointerId)) return;
        if (canvas?.hasPointerCapture(event.pointerId)) canvas.releasePointerCapture(event.pointerId);
        dragging = false;
        if (stats) scheduleAnnouncement(stats);
    }

    function cancelPointer() {
        drag.cancel();
        dragging = false;
    }

    function wheel(event: WheelEvent) {
        if (!preview) return;
        event.preventDefault();
        wheelPoint = logicalPoint(event);
        wheelFactor = combineWheelZoom(wheelFactor, wheelZoomFactor(event.deltaY, event.deltaMode));
        if (wheelRaf) return;
        wheelRaf = requestAnimationFrame(() => {
            wheelRaf = 0;
            const factor = wheelFactor;
            wheelFactor = 1;
            renderCamera(() => preview?.zoomAt(factor, wheelPoint.x, wheelPoint.y));
        });
    }

    function zoom(factor: number) {
        renderCamera(() => preview?.zoomAt(factor, (preview?.width ?? 0) / 2, (preview?.height ?? 0) / 2));
    }

    function resetCamera() {
        cancelAnimationFrame(wheelRaf);
        wheelRaf = 0;
        wheelFactor = 1;
        renderCamera(() => preview?.resetCamera());
    }

    function statusText(value: LivePreviewStats): string {
        const mpp = value.metersPerPixel < 10 ? value.metersPerPixel.toFixed(1) : value.metersPerPixel.toFixed(0);
        return `Teningen preview: ${mpp} meters per pixel, LOD ${value.lodIndex} of ${Math.max(value.lodCount - 1, 0)}`;
    }

    function scheduleAnnouncement(value: LivePreviewStats) {
        clearTimeout(announceTimer);
        if (dragging) return;
        announceTimer = setTimeout(() => (announcedStatus = statusText(value)), 300);
    }

    function keydown(event: KeyboardEvent) {
        const action = keyboardCameraAction(event.key);
        if (!action || !preview) return;
        event.preventDefault();
        if (action.kind === "pan") renderCamera(() => preview?.panBy(action.dx, action.dy));
        else if (action.kind === "zoom") zoom(action.factor);
        else resetCamera();
    }

    onMount(() => {
        let live = true;
        void openLiveSkinPreview(schemaJson, JSON.stringify(lightSkin), JSON.stringify(darkSkin))
            .then((opened) => {
                if (!live) {
                    opened.free();
                    return;
                }
                preview = opened;
                opened.setTheme(dark);
                loading = false;
                paint();
            })
            .catch((cause) => {
                if (!live) return;
                loading = false;
                error = cause instanceof Error ? cause.message : String(cause);
            });
        return () => {
            live = false;
            cancelAnimationFrame(renderRaf);
            cancelAnimationFrame(wheelRaf);
            clearTimeout(announceTimer);
            cancelPointer();
            preview?.free();
            preview = null;
        };
    });

    $effect(() => {
        // JSON.stringify intentionally reads every nested style field, so a
        // swatch or number edit invalidates exactly one animation-frame render.
        queuePaint(JSON.stringify(lightSkin), JSON.stringify(darkSkin), dark);
    });
</script>

<div class="preview" class:dragging aria-busy={loading}>
    <canvas
        bind:this={canvas}
        width="240"
        height="240"
        tabindex="0"
        aria-label="Interactive live device rendering of Teningen. Drag to pan; use the mouse wheel, plus and minus keys to zoom; arrow keys pan; Home resets."
        aria-describedby="skin-preview-status"
        onpointerdown={pointerDown}
        onpointermove={pointerMove}
        onpointerup={endPointer}
        onpointercancel={endPointer}
        onlostpointercapture={cancelPointer}
        onwheel={wheel}
        onkeydown={keydown}
    ></canvas>
    {#if loading}
        <div class="state small">Opening Teningen…</div>
    {:else if error}
        <div class="state error small" role="alert">{error}</div>
    {/if}
</div>
<div class="controls" aria-label="Preview camera controls">
    <button type="button" class="obc-key obc-small obc-square" aria-label="Zoom preview out" onclick={() => zoom(0.8)}><Icon name="minus" size={16} /></button>
    <p id="skin-preview-status" class="caption small faint">
        Teningen
        {#if stats}
            · {stats.metersPerPixel < 10 ? stats.metersPerPixel.toFixed(1) : stats.metersPerPixel.toFixed(0)} m/px
            · LOD {stats.lodIndex}/{Math.max(stats.lodCount - 1, 0)}
        {/if}
        · device colors
    </p>
    <span class="sr-only" aria-live="polite">{announcedStatus}</span>
    <button type="button" class="obc-key obc-small obc-square" aria-label="Zoom preview in" onclick={() => zoom(1.25)}><Icon name="plus" size={16} /></button>
    <button type="button" class="obc-key obc-small reset" onclick={resetCamera}>Reset view</button>
</div>

<style>
    .preview {
        position: relative;
        width: min(100%, 360px);
        aspect-ratio: 1;
        overflow: hidden;
        background: var(--parchment-2);
        border: 1px solid var(--line);
        border-radius: var(--radius-frame);
    }

    canvas {
        display: block;
        width: 100%;
        height: 100%;
        image-rendering: pixelated;
        cursor: grab;
        touch-action: none;
        outline-offset: -3px;
    }

    .dragging canvas {
        cursor: grabbing;
    }

    .state {
        position: absolute;
        inset: 0;
        display: grid;
        place-items: center;
        padding: 22px;
        text-align: center;
        color: var(--ink-faint);
        background: color-mix(in srgb, var(--parchment) 90%, transparent);
    }

    .state.error {
        color: var(--coral);
    }

    .controls {
        display: grid;
        grid-template-columns: 32px minmax(0, 1fr) 32px;
        align-items: center;
        gap: 5px 8px;
        margin-top: 8px;
    }

    .caption {
        margin: 0;
        text-align: center;
    }

    .controls .obc-square {
        width: 32px;
    }

    .reset {
        grid-column: 1 / -1;
        justify-self: center;
    }

    .sr-only {
        position: absolute;
        width: 1px;
        height: 1px;
        padding: 0;
        margin: -1px;
        overflow: hidden;
        clip: rect(0, 0, 0, 0);
        white-space: nowrap;
        border: 0;
    }
</style>
