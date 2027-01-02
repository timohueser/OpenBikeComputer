/** The kind of places that the planner map highlights. The browser keeps the choice. */
import { categoryIds, type PlaceCategory } from './poi-kinds';

export interface PlaceChoice {
    highlight: PlaceCategory | null;
}

const KEY = 'obc-planner-places';

function stored(): PlaceChoice {
    try {
        const { highlight } = JSON.parse(localStorage.getItem(KEY) ?? '{}') ?? {};
        return { highlight: categoryIds.find(kind => kind === highlight) ?? null };
    } catch {
        return { highlight: null };
    }
}

export const placeChoice: PlaceChoice = $state(stored());

// Another tab changed the choice: take it.
if (typeof window !== 'undefined') {
    window.addEventListener('storage', event => {
        if (event.key === KEY || event.key === null) Object.assign(placeChoice, stored());
    });
}

/** Highlights `kind` in place of any other, or ends its highlight. */
export function toggleHighlight(kind: PlaceCategory): void {
    placeChoice.highlight = placeChoice.highlight === kind ? null : kind;
    try { localStorage.setItem(KEY, JSON.stringify(placeChoice)); } catch { /* The choice still applies to this page without storage. */ }
}
