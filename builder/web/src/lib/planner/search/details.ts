import type { Coordinate } from '../geo';
import { releaseFetch } from '../release';
import type { SearchPlace } from './types';

export async function fetchPlaceDetails(search: string, source: string, coordinate: Coordinate, signal: AbortSignal): Promise<SearchPlace | undefined> {
    const [lon, lat] = coordinate;
    const response = await releaseFetch(`${search}/query`, { method: 'POST', signal, headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ q: '', source, view: [lon - .01, lat - .01, lon + .01, lat + .01] }) });
    const result = await response.json();
    if (!response.ok) throw new Error(result.error || 'Place details are unavailable.');
    return result.results?.find((place: SearchPlace) => place.source === source);
}
