<script lang="ts" module>
    /** The 24 px stroke paths of the named icons; the map draws some of them on its markers. */
    export const ICON_PATHS: Record<string, string> = {
        road: 'M1.6 16.6a3.4 3.4 0 1 0 6.8 0a3.4 3.4 0 1 0 -6.8 0ZM15.6 16.6a3.4 3.4 0 1 0 6.8 0a3.4 3.4 0 1 0 -6.8 0ZM17.1 7.4a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0 -3 0ZM5 16.6L8.4 9.9L15 9.3L17.2 13.2L19 16.6M8.4 9.9L12.8 13L11.4 16.6',
        gravel: 'M1.6 16a3.4 3.4 0 1 0 6.8 0a3.4 3.4 0 1 0 -6.8 0ZM15.6 16a3.4 3.4 0 1 0 6.8 0a3.4 3.4 0 1 0 -6.8 0ZM14.5 2.6a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0 -3 0ZM2 22.3v.01M7 22.3v.01M12 22.3v.01M17 22.3v.01M22 22.3v.01M5 16L8.4 9.2L13.6 5.4L17 10.8L19 16M8.4 9.2L13 12L11.4 16',
        touring: 'M8.4 17.6A3.4 3.4 0 0 1 1.6 17.6M2.9 11.4H6.5a1.1 1.1 0 0 1 1.1 1.1V16.5a1.1 1.1 0 0 1 -1.1 1.1H2.9a1.1 1.1 0 0 1 -1.1 -1.1V12.5a1.1 1.1 0 0 1 1.1 -1.1ZM15.6 17.6a3.4 3.4 0 1 0 6.8 0a3.4 3.4 0 1 0 -6.8 0ZM11.3 2.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0 -3 0ZM8.8 11.2L11.2 6.2L16.4 10.6L19 17.6M8.8 11.2L13.4 13L12 17.6',
        mtb: 'M3.45 13.65a3 3 0 1 0 6 0a3 3 0 1 0 -6 0ZM14.95 17.49a3 3 0 1 0 6 0a3 3 0 1 0 -6 0ZM15.8 4a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0 -3 0ZM1.5 15.17L21.5 21.83M17.5 11L17.95 17.49M11.9 15.4L11.7 11.4L8.9 7.6L14.1 6.4L17.5 11',
        hiking: 'M15 4a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3Zm-3 3 4 4h3M13 6l-3 7 5 3-1 6m-4-9-3 5-4 3M11 7l-3-1-2 6 3 1m11-3-2 12',
        'less-climbing': 'M3 17h18M5 13l4-5 4 5 3-3 3 3',
        calendar: 'M4 5h16v16H4V5Zm0 5h16M8 3v4m8-4v4M8 14h2m4 0h2m-8 3h2',
        clock: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Zm0 4v5l3 2',
        locate: 'M12 7a5 5 0 1 0 0 10 5 5 0 0 0 0-10Zm0-5v3m0 14v3M2 12h3m14 0h3',
        up: 'm6 15 6-6 6 6',
        grip: 'M9 5v.1M15 5v.1M9 12v.1M15 12v.1M9 19v.1M15 19v.1',
        layers: 'm12 3 10 6-10 6L2 9l10-6Zm-10 10 10 6 10-6M2 17l10 6 10-6',
        eye: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12Zm10-3a3 3 0 1 0 0 6 3 3 0 0 0 0-6',
        binoculars: 'M9 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0Zm12 0a3 3 0 1 1-6 0 3 3 0 0 1 6 0ZM3 16V8a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v8m6 0V8a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v8M9 11h6M5 6V4h2v2m10 0V4h2v2',
        turn: 'M7 20V9a5 5 0 0 1 10 0v6m-3-3 3 3 3-3',
        flag: 'M5 22V3m0 1c5-4 9 4 15 0v10c-6 4-10-4-15 0',
        pencil: 'm4 16 12-12 4 4L8 20l-5 1 1-5Zm10-10 4 4',
        train: 'M9 3h6a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3H9a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3ZM6 10h12M9 19l-2 2m8-2 2 2',
        search: 'M21 21l-4.5-4.5M19 10.5a8.5 8.5 0 1 1-17 0 8.5 8.5 0 0 1 17 0',
        arrow: 'M5 12h14m-6-6 6 6-6 6', back: 'M19 12H5m6-6-6 6 6 6',
        chevron: 'm9 5 7 7-7 7', down: 'm6 9 6 6 6-6', close: 'm6 6 12 12M6 18 18 6',
        more: 'M4 12a1 1 0 1 0 2 0 1 1 0 1 0-2 0Zm7 0a1 1 0 1 0 2 0 1 1 0 1 0-2 0Zm7 0a1 1 0 1 0 2 0 1 1 0 1 0-2 0Z', share: 'M12 16V4M7 9l5-5 5 5M4 16v4h16v-4',
        repeat: 'M17 4l3 3-3 3M20 7H8a4 4 0 0 0-4 4v1M7 20l-3-3 3-3M4 17h12a4 4 0 0 0 4-4v-1',
        pin: 'M19 10c0 5-7 11-7 11S5 15 5 10a7 7 0 1 1 14 0ZM12 7v6m-3-3h6',
        place: 'M19 10c0 5-7 11-7 11S5 15 5 10a7 7 0 1 1 14 0Zm-7-2.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5Z',
        settlement: 'M2 20h20M3 20V10l5-5 5 5v10M11 8l5-5 5 5v12M7 20v-6h3v6m6-10h1m-1 4h1',
        street: 'M12 3v2M12 12v9M3 5h15l3 3.5-3 3.5H3zM9 21h6',
        address: 'M2 11l10-8 10 8M4 10v11h16V10M10 21v-7h4v7',
        camp: 'm2 20 10-17 10 17H2Zm5 0 5-9 5 9M12 3V1',
        hotel: 'M4 21V3h16v18M2 21h20M9 21v-5h6v5M8 7h2m4 0h2M8 11h2m4 0h2',
        water: 'M12 2S5 10 5 15a7 7 0 0 0 14 0c0-5-7-13-7-13ZM8 15a4 4 0 0 0 4 4',
        check: 'm5 12 4 4L19 6', warning: 'm12 3 10 18H2L12 3Zm0 6v5m0 3v.2',
        sliders: 'M4 4v5m0 4v7M12 4v11m0 4v1M20 4v1m0 4v11M1 9h6m2 6h6m2-10h6',
        route: 'M5 3a2 2 0 1 0 0 4 2 2 0 0 0 0-4Zm14 14a2 2 0 1 0 0 4 2 2 0 0 0 0-4ZM7 5h8a4 4 0 0 1 0 8H9a4 4 0 0 0 0 8h8',
        undo: 'M4 10h10a6 6 0 0 1 0 12M4 10l5-5m-5 5 5 5',
        sync: 'M20 11a8 8 0 0 0-14.6-4.5M4 3v4h4m-4 6a8 8 0 0 0 14.6 4.5M20 21v-4h-4',
        loop: 'M17 4.5A8 8 0 1 0 20 11M20 4v7h-7',
        redo: 'M20 10H10a6 6 0 0 0 0 12m10-12-5-5m5 5-5 5',
        fit: 'M8 3H3v5m13-5h5v5M3 16v5h5m13-5v5h-5M9 12h6m-3-3v6',
        plus: 'M5 12h14m-7-7v14', minus: 'M5 12h14',
        moon: 'M20 15A9 9 0 0 1 9 4a9 9 0 1 0 11 11Z',
        sun: 'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8ZM12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1',
        gear: 'M10.1 5.3 10.5 2.6 13.5 2.6 13.9 5.3 15.4 5.9 17.6 4.3 19.7 6.4 18.1 8.6 18.7 10.1 21.4 10.5 21.4 13.5 18.7 13.9 18.1 15.4 19.7 17.6 17.6 19.7 15.4 18.1 13.9 18.7 13.5 21.4 10.5 21.4 10.1 18.7 8.6 18.1 6.4 19.7 4.3 17.6 5.9 15.4 5.3 13.9 2.6 13.5 2.6 10.5 5.3 10.1 5.9 8.6 4.3 6.4 6.4 4.3 8.6 5.9ZM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6Z',
        trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6m4-6v6', upload: 'M12 16V4M7 9l5-5 5 5M4 16v4h16v-4',
        mountain: 'm2 20 7-13 4 7 3-5 6 11H2Zm4-7 3 1 2-3',
        lake: 'M3 10c2-2 4-2 6 0s4 2 6 0 4-2 6 0M3 15c2-2 4-2 6 0s4 2 6 0 4-2 6 0', hut: 'M4 11l8-6 8 6v8H4zM10 19v-5h4v5',
        waterfall: 'M7 3v8M12 3v11M17 3v8M4 19c2-2 4-2 6 0s4 2 6 0 3-1 4 0', tree: 'M12 3l5 8h-3l4 6H6l4-6H7zM12 17v4',
        meadow: 'M3 20h18M6 20c0-3 1-5 2-6M11 20c0-4 1-7 3-9M16 20c0-3 1-5 3-6', quiet: 'M5 20 9 4m10 16L15 4M12 6v2m0 3v2m0 3v2',
        car: 'M3 15.5h18v3.5H3zM5 15.5l2-5.5h10l2 5.5M6 19v2m12-2v2M7 17.3h1m8 0h1',
        walk: 'M13.5 5a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6ZM9 22l2.5-7 2.5 2.5V22M8 12l2.5-4.5h3.5l1.5 3.5 3 1.5M10.5 7.5 9.5 15',
        lift: 'M2 3l20 5M12 5.5V10M7 10h10l-1 10H8zM7.5 14h9', info: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Zm0 8v5m0-8.5v.01', paved: 'M3 19h18M3 14h18M6 9h12',
        // Mirror images of each other, so up and down read apart at 16 px.
        ascent: 'm3 17 6-6 4 4 8-8m-6 0h6v6', descent: 'm3 7 6 6 4-4 8 8m-6 0h6v-6',
        // Filled: the direction of a height or a grade.
        'triangle-up': 'M12 5 20 19H4Z', 'triangle-down': 'M12 19 4 5h16Z',
        straight: 'M5 21a2 2 0 1 0 0-4 2 2 0 0 0 0 4Zm14-14a2 2 0 1 0 0-4 2 2 0 0 0 0 4ZM6.5 17.5l11-11', map: 'm3 6 6-2 6 2 6-2v14l-6 2-6-2-6 2V6Zm6-2v14m6-12v14',
        globe: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18ZM3 12h18M12 3c2.4 2.5 3.6 5.5 3.6 9s-1.2 6.5-3.6 9c-2.4-2.5-3.6-5.5-3.6-9S9.6 5.5 12 3Z',
        phone: 'M6 3h3l2 5-2.5 1.5a12 12 0 0 0 6 6L16 13l5 2v3a3 3 0 0 1-3 3C10 21 3 14 3 6a3 3 0 0 1 3-3Z',
        plug: 'M9 3v5m6-5v5M7 8h10v4a5 5 0 0 1-10 0V8Zm5 9v4',
        lock: 'M6 11h12v9H6v-9Zm2 0V8a4 4 0 0 1 8 0v3', unlock: 'M6 11h12v9H6v-9Zm2 0V7a4 4 0 0 1 7.6-1.7',
        snow: 'M12 2v20M3.3 7l17.4 10M3.3 17 20.7 7M9.5 3.5 12 6l2.5-2.5M9.5 20.5 12 18l2.5 2.5M18.1 5.6 17.2 9l3.4.9M20.6 14.1 17.2 15l.9 3.4M3.4 14.1 6.8 15l-.9 3.4M5.9 5.6 6.8 9l-3.4.9',
        weather: 'M7 19h10a4 4 0 0 0 .7-7.9A5.5 5.5 0 0 0 7.2 10 4.5 4.5 0 0 0 7 19Z',
        rain: 'M7 15h10a4 4 0 0 0 .7-7.9A5.5 5.5 0 0 0 7.2 6 4.5 4.5 0 0 0 7 15Zm2 3-1 3m5-3-1 3m5-3-1 3',
    };
    const FILLED = new Set(['triangle-up', 'triangle-down']);
</script>

<script lang="ts">
    /** `path` draws a 24 px stroke path instead of a named icon. */
    let { name = 'pin', path, size = 18 }: { name?: string; path?: string; size?: number } = $props();
    const filled = $derived(!path && FILLED.has(name));
</script>
<svg width={size} height={size} viewBox="0 0 24 24" fill={filled ? 'currentColor' : 'none'} stroke={filled ? 'none' : 'currentColor'} stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={path ?? ICON_PATHS[name] ?? ICON_PATHS.pin} /></svg>
