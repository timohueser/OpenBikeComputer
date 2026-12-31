import { afterEach, describe, expect, it, vi } from 'vitest';
import { createPropertyExpression, featureFilter, latest, type StylePropertySpecification } from '@maplibre/maplibre-gl-style-spec';
import type { LayerSpecification } from 'maplibre-gl';
import { testConfig } from '../../../test-support/planner/config';

afterEach(() => {
    vi.resetModules();
});

// Every `kind` of the `landuse` layer in the planner tiles, sampled over twenty regions of Baden-Württemberg.
const tileKinds = [
    'aerodrome', 'airfield', 'allotments', 'bare_rock', 'beach', 'cemetery', 'college', 'commercial', 'dam', 'dog_park',
    'farmland', 'forest', 'garden', 'golf_course', 'grass', 'grassland', 'hospital', 'industrial', 'kindergarten', 'meadow',
    'military', 'national_park', 'nature_reserve', 'other', 'park', 'pedestrian', 'pier', 'pitch', 'platform', 'playground',
    'railway', 'recreation_ground', 'residential', 'runway', 'sand', 'school', 'scrub', 'taxiway', 'university',
    'village_green', 'wetland', 'wood', 'zoo',
];

async function landLayers(theme: 'light' | 'dark') {
    const { mapStyle } = await import('./map-style');
    const layers = mapStyle(theme, testConfig, 'contours').layers;
    const kinds = (layer: LayerSpecification) => ('filter' in layer ? (layer.filter as [string, unknown, [string, string[]]])[2][1] : []);
    return { layers, land: layers.filter((layer) => layer.id.startsWith('land-')), kinds };
}

/** Evaluates a fill property expression of `layer` for a feature of `kind` at `zoom`, checked against the spec. */
function evaluate(layer: LayerSpecification, property: 'fill-opacity' | 'fill-sort-key', zoom: number, kind: string): number {
    const [group, spec] = property === 'fill-opacity' ? ['paint_fill', latest.paint_fill['fill-opacity']] : ['layout_fill', latest.layout_fill['fill-sort-key']];
    const expression = (layer as unknown as Record<string, Record<string, unknown>>)[group.split('_')[0]][property];
    const parsed = createPropertyExpression(expression, group, spec as unknown as StylePropertySpecification);
    expect(parsed.result, property).toBe('success');
    return (parsed as { value: { evaluate: (globals: object, feature: object) => number } }).value.evaluate({ zoom }, { type: 'Polygon', properties: { kind } });
}

describe('planner land use style', () => {
    it.each(['light', 'dark'] as const)('draws every land use kind of the tiles once (%s)', async (theme) => {
        const { land, kinds } = await landLayers(theme);
        const drawn = land.flatMap(kinds);
        for (const kind of tileKinds) expect(drawn.filter((drawnKind) => drawnKind === kind), kind).toHaveLength(1);
    });

    it('shades the land with the relief, and keeps water and structures flat above it', async () => {
        const { layers, land, kinds } = await landLayers('light');
        const ids = layers.map((layer) => layer.id);
        const at = (id: string) => ids.indexOf(id);
        expect(at('land-ground')).toBeLessThan(at('land-zone'));
        expect(at('land-zone')).toBeLessThan(at('land-detail'));
        for (const terrain of ['relief', 'contour-lines']) {
            expect(at(terrain)).toBeGreaterThan(at('land-detail'));
            expect(at(terrain)).toBeLessThan(at('water'));
        }
        expect(at('land-structure')).toBeGreaterThan(at('water'));
        expect(at('land-structure')).toBeLessThan(at('buildings'));
        for (const id of ['land-detail', 'land-structure']) expect(land.find((layer) => layer.id === id)).toHaveProperty('minzoom', 13);
        expect(kinds(land.find((layer) => layer.id === 'land-detail')!)).toEqual(expect.arrayContaining(['pitch', 'playground', 'kindergarten']));
        expect(kinds(land.find((layer) => layer.id === 'land-structure')!)).toEqual(['platform', 'pier', 'dam']);
    });

    it('draws a later colour row over an earlier one within a tier, whatever the tile order', async () => {
        const { land } = await landLayers('light');
        const rank = (tier: string, kind: string) => evaluate(land.find((layer) => layer.id === `land-${tier}`)!, 'fill-sort-key', 14, kind);
        const ground = ['residential', 'industrial', 'meadow', 'farmland', 'scrub', 'forest'].map((kind) => rank('ground', kind));
        expect(ground).toEqual([...ground].sort((a, b) => a - b));
        expect(new Set(ground).size).toBe(ground.length);
        expect(rank('ground', 'grass')).toBe(rank('ground', 'meadow'));
        expect(rank('zone', 'allotments')).toBeLessThan(rank('zone', 'garden'));
        expect(rank('zone', 'school')).toBeLessThan(rank('zone', 'park'));
        expect(rank('zone', 'park')).toBeLessThan(rank('zone', 'pedestrian'));
        expect(rank('detail', 'kindergarten')).toBeLessThan(rank('detail', 'playground'));
    });

    it('draws cliffs and ferries over the water and under the roads', async () => {
        const { layers } = await landLayers('dark');
        const ids = layers.map((layer) => layer.id);
        const drawn = (sourceLayer: string, kind: string) => layers.filter((layer) => 'source-layer' in layer && layer['source-layer'] === sourceLayer
            && JSON.stringify(layer.filter) === JSON.stringify(['==', ['get', 'kind'], kind]));
        for (const layer of [...drawn('earth', 'cliff'), ...drawn('roads', 'ferry')]) {
            expect(ids.indexOf(layer.id)).toBeGreaterThan(ids.indexOf('water_river'));
            expect(ids.indexOf(layer.id)).toBeLessThan(ids.indexOf('roads_tunnels_other_casing'));
        }
        expect(drawn('earth', 'cliff').map((layer) => layer.id)).toEqual(['cliffs', 'cliff-teeth']);
        expect(drawn('roads', 'ferry').map((layer) => layer.id)).toEqual(['ferries']);
    });

    it('draws cable cars over the bridges and under the labels', async () => {
        const { layers } = await landLayers('light');
        const ids = layers.map((layer) => layer.id);
        const cableCars = layers.filter((layer) => 'source-layer' in layer && layer['source-layer'] === 'roads'
            && JSON.stringify(layer.filter) === JSON.stringify(['==', ['get', 'kind'], 'aerialway']));
        expect(cableCars.map((layer) => layer.id)).toEqual(['cable-cars', 'cable-car-ticks']);
        for (const layer of cableCars) {
            expect(ids.indexOf(layer.id)).toBeGreaterThan(ids.indexOf('roads_bridges_highway'));
            expect(ids.indexOf(layer.id)).toBeLessThan(layers.findIndex((other) => other.type === 'symbol'));
        }
    });
});

describe('trails', () => {
    it.each(['light', 'dark'] as const)('draws a trail wider than a contour line and a town footway from its first zoom, on bridges too (%s)', async (theme) => {
        const { mapStyle } = await import('./map-style');
        const { layers } = mapStyle(theme, testConfig);
        const width = (id: string, zoom: number, properties: Record<string, unknown>, property: 'line-width' | 'line-gap-width' = 'line-width') => {
            const layer = layers.find((layer) => layer.id === id);
            if (layer?.type !== 'line') throw new Error(id);
            const parsed = createPropertyExpression(layer.paint?.[property], 'paint_line', latest.paint_line[property] as StylePropertySpecification);
            if (parsed.result === 'error') throw new Error(JSON.stringify(parsed.value));
            return parsed.value.evaluate({ zoom }, { type: 'LineString', properties });
        };
        for (const id of ['roads_other', 'roads_bridges_other', 'roads_tunnels_other']) for (const [zoom, kind_detail] of [[12, 'track'], [13, 'path'], [14, 'path']] as const) {
            expect(width(id, zoom, { kind_detail })).toBeGreaterThan(width('contour-lines', zoom, { ele: 1000 }));
            expect(width(id, zoom, { kind_detail })).toBeGreaterThan(2 * width(id, zoom, { kind_detail: 'footway' }));
        }
        // A narrower gap would hide the casing under the path.
        for (const id of ['roads_bridges_other', 'roads_tunnels_other']) for (const zoom of [12, 14, 16, 20]) for (const kind_detail of ['path', 'footway']) {
            expect(width(`${id}_casing`, zoom, { kind_detail }, 'line-gap-width')).toBe(width(id, zoom, { kind_detail }));
        }
    });
});

describe('planner label fonts', () => {
    it('draws a region view with one font stack, and the label weights from zoom 10', async () => {
        const { layers } = await landLayers('light');
        const fonts = (zoom: number) => new Set(layers.flatMap((layer) => {
            const font = layer.type === 'symbol' ? layer.layout?.['text-font'] : undefined;
            if (!font) return [];
            if (Array.isArray(font) && font.every((name) => typeof name === 'string')) return font as string[];
            const parsed = createPropertyExpression(font, 'layout_symbol', latest.layout_symbol['text-font'] as unknown as StylePropertySpecification);
            expect(parsed.result, layer.id).toBe('success');
            // `min_zoom` 3 makes a large town, which the theme labels in Medium.
            return (parsed as { value: { evaluate: (globals: object, feature: object) => string[] } }).value.evaluate({ zoom }, { type: 'Point', properties: { min_zoom: 3 } });
        }));
        expect([...fonts(9.9)]).toEqual(['Noto Sans Regular']);
        expect([...fonts(10)].sort()).toEqual(['Noto Sans Italic', 'Noto Sans Medium', 'Noto Sans Regular']);
    });
});

describe('waterway labels', () => {
    it.each(['light', 'dark'] as const)('labels canals, rivers and streams in both map styles (%s)', async (theme) => {
        const { basemapStyle, mapStyle } = await import('./map-style');
        for (const style of [basemapStyle(theme, testConfig), mapStyle(theme, testConfig, 'contours')]) {
            const label = style.layers.find((layer) => layer.id === 'water_waterway_label');
            if (label?.type !== 'symbol') throw new Error('Missing waterway label layer');
            expect(label).toMatchObject({ type: 'symbol', source: 'basemap', 'source-layer': 'water', minzoom: 13, layout: { 'symbol-placement': 'line' } });
            const { filter } = featureFilter(label.filter, label.id);
            for (const kind of ['canal', 'river', 'stream', 'lake']) {
                expect(filter({ zoom: 14 }, { type: 'LineString', properties: { kind } }), kind).toBe(kind !== 'lake');
            }
        }
    });
});


describe('baked relief', () => {
    it('never substitutes the precise DEM for a missing display source', async () => {
        const { mapStyle } = await import('./map-style');
        const style = mapStyle('dark', { ...testConfig, shade: undefined, contours: undefined });
        expect(Object.keys(style.sources)).toEqual(['basemap']);
    });

    it('keeps earlier contour levels and labels when zooming in on the same tile', async () => {
        const { mapStyle } = await import('./map-style');
        const { layers, sources } = mapStyle('light', testConfig);
        expect(sources.shade).toMatchObject({ type: 'raster', minzoom: 10, maxzoom: 12, tileSize: 512 });
        expect(sources.contours).toMatchObject({ type: 'vector', minzoom: 10, maxzoom: 12 });
        for (const [id, min, steps] of [['contour-lines', 10, [200, 100, 100, 20, 20, 20]], ['contour-labels', 12, [500, 500, 100, 100]]] as const) {
            const layer = layers.find(layer => layer.id === id);
            if (!layer || !('filter' in layer)) throw new Error(id);
            expect(layer).toMatchObject({ minzoom: min, layout: { visibility: 'none' } });
            const { filter } = featureFilter(layer.filter, id);
            steps.forEach((step, i) => {
                for (let ele = -500; ele <= 500; ele += 10) {
                    expect(filter({ zoom: min + i }, { type: 'LineString', properties: { ele } })).toBe(ele % step === 0);
                }
            });
        }
    });

    it.each(['light', 'dark'] as const)('fades in 20 m contours while keeping the 100 m lines visible (%s)', async (theme) => {
        const { mapStyle } = await import('./map-style');
        const lines = mapStyle(theme, testConfig).layers.find(layer => layer.id === 'contour-lines');
        if (lines?.type !== 'line') throw new Error('Missing contours');
        const parsed = createPropertyExpression(lines.paint?.['line-opacity'], 'paint_line', latest.paint_line['line-opacity'] as StylePropertySpecification);
        if (parsed.result === 'error') throw new Error(JSON.stringify(parsed.value));
        const opacity = (zoom: number, ele: number) => parsed.value.evaluate({ zoom }, { type: 'LineString', properties: { ele } });
        const full = theme === 'dark' ? 0.38 : 0.44;
        for (const zoom of [12, 13, 13.5, 14, 15]) expect(opacity(zoom, 1200)).toBeCloseTo(full);
        expect(opacity(13, 1220)).toBe(0);
        expect(opacity(13.5, 1220)).toBeCloseTo(full / 2);
        expect(opacity(14, 1220)).toBeCloseTo(full);
    });
});
