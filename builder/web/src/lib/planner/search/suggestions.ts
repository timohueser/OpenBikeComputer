import { retryAfterMs } from '../../download';
import { config } from '../map-data';
import { placeSpans } from './marks';
import { resultFacts } from './presentation';
import type { Destination, SearchContext } from './types';

export type Suggestion = Destination & { about: string; release: string };

export const release = () => config.id ?? config.search;

export function lookupWords(text: string): string {
    const span = placeSpans(text).at(-1);
    if (!span) return '';
    const words = text.slice(span.from, span.to), normalized = words.normalize('NFC');
    return /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]/u.test(normalized)
        || /[\p{L}\p{N}].*[\p{L}\p{N}]/u.test(normalized) ? words : '';
}

/** A suggestion is disposable. Never retry it or trigger a catalogue reload on failure. */
export function suggestions(view: () => SearchContext['view']) {
    let resume = 0;
    return async (suggest: string, signal: AbortSignal): Promise<Suggestion[]> => {
        if (Date.now() < resume || navigator.onLine === false) return [];
        const id = release();
        const bounds = view().map((n, i) => (i < 2 ? Math.floor(n * 100) : Math.ceil(n * 100)) / 100);
        const response = await fetch(`${config.search}/query`, { method: 'POST', signal, headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ suggest, view: bounds }) });
        if (response.status === 429 || response.status === 503)
            resume = Date.now() + (retryAfterMs(response.headers.get('Retry-After')) ?? 1000);
        if (!response.ok) return [];
        const { results }: { results: Destination[] } = await response.json();
        if (id !== release() || signal.aborted) return [];
        return results.map(place => {
            const { kind, locality } = resultFacts(place);
            return { ...place, release: id, about: [kind, place.postcode, locality].filter(Boolean).join(' · ') };
        });
    };
}
