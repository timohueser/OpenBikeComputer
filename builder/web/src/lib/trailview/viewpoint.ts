/** The named place may have an elevation. The camera's altitude is independent of it. */
export interface Elevation { metres: number; source: string }

export function isElevation(value: unknown): value is Elevation {
    return typeof value === 'object' && value !== null && 'metres' in value && Number.isFinite(value.metres)
        && 'source' in value && typeof value.source === 'string' && value.source.startsWith('https://') && URL.canParse(value.source);
}

/** The camera of a TrailView address, with the heading clockwise from north. */
export function camera(search: string) {
    const query = new URLSearchParams(search.slice(search.indexOf('?')));
    const heading = Number(query.get('heading') ?? 0);
    return {
        lat: Number(query.get('lat') ?? NaN), lon: Number(query.get('lon') ?? NaN),
        heading: Math.abs(heading) <= 360 ? (heading + 360) % 360 : NaN,
    };
}
