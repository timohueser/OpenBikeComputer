;// The flights: a view at a lap position; laps go there and back, so a run of one lap covers the same way whatever its start.
(() => {
const base = { date: '2026-08-15', time: '15:00', weather: 'sunny', debug: 'off', plan: 'off' };
const mix = (a, b, t) => a + (b - a) * t, tri = lap => { const x = lap % 1; return x < 0.5 ? 2 * x : 2 - 2 * x; };
const line = (a, b) => lap => { const t = tri(lap); return { ...base, ...a, ...Object.fromEntries(Object.keys(b).map(k => [k, mix(a[k], b[k], t)])) }; };
Object.assign(window.FLIGHTS, {
    // 190 m of street and meadow at Engelberg, 1.6 m over the ground: about 9 m/s for a lap of 40 s
    walk: line({ mode: 'walk', height: 1.6, lat: 46.8203, lon: 8.4031, heading: 165, pitch: 2 }, { lat: 46.8186, lon: 8.4037, heading: 195, pitch: 4 }),
    // over the valley floor at Engelberg, some 200 m up: 1.4 km each way
    fly: line({ mode: 'fly', height: 1350, lat: 46.8160, lon: 8.3850, heading: 80, pitch: -12 }, { lat: 46.8190, lon: 8.4030, heading: 110, pitch: -8 }),
    // 100 m up the forest road at the Eugenisee and back: walking pace (6 m/s) at a lap of 33 s
    road: line({ mode: 'walk', height: 1.6, lat: 46.8150, lon: 8.3890, heading: 75, pitch: 0 }, { lat: 46.815233, lon: 8.390268, heading: 70, pitch: 0 }),
    // sideways through the flowers above the Aa: walking pace at a lap of 33 s
    meadow: line({ mode: 'walk', height: 1.6, lat: 46.8165, lon: 8.3925, heading: 60, pitch: -4 }, { lat: 46.817278, lon: 8.391844, heading: 60, pitch: -4 }),
    // standing over Lauterbrunnen's valley on Männlichen: one full turn
    look: lap => ({ ...base, mode: 'fly', height: 2450, lat: 46.6131, lon: 7.9411, heading: 360 * (lap % 1), pitch: -4 }),
});
return Object.keys(window.FLIGHTS);
})()
