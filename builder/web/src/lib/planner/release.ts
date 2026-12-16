import { patientFetch } from "../download";

/**
 * The planner catalogue of specs/planner-release.md. The site reads it at page load, so a release needs no site build.
 * `VITE_PLANNER_CATALOG` names another catalogue for a build or a dev server, such as the one of `obc data serve`.
 */
// `||`, not `??`: an unset variable can arrive as an empty string.
export const PLANNER_CATALOG: string = import.meta.env.VITE_PLANNER_CATALOG || "https://maps.openbikecomputer.com/planner/catalog.json";

const UNAVAILABLE = "The map catalogue is unavailable. Reload the page later.";

/** The `active` entry of the planner catalogue. A catalogue format that this code does not know throws a message for the rider. */
export async function activeRelease(): Promise<Record<string, unknown>> {
    // Revalidate, so a page never keeps a browser copy beyond the catalogue's own cache lifetime.
    const response = await patientFetch(PLANNER_CATALOG, { cache: "no-cache" }).catch(() => { throw new Error(UNAVAILABLE); });
    if (!response.ok) throw new Error(UNAVAILABLE);
    const catalog = await response.json();
    if (catalog?.format !== 2) throw new Error("The map catalogue has a format that this page does not know. Reload the page later.");
    if (!catalog.active || typeof catalog.active !== "object") throw new Error("The map catalogue has no active release.");
    return catalog.active;
}

// The release of this page, which only the page sets: a worker never reloads.
let loaded: string | undefined;
let saved: () => Promise<boolean> = async () => true;
let check: Promise<void> | undefined;

/** Sets the release of the page. A release object that fails can then reload the page on a new active release. */
export function pageRelease(id: string | undefined): void {
    loaded = id;
}

/** `wait` resolves true when the page can reload without losing work. */
export function beforeReload(wait: () => Promise<boolean>): void {
    saved = wait;
}

// A removed release answers 404, or no answer that the page can read: its API path has no CORS headers.
function recheck(): void {
    if (!loaded) return;
    check ??= activeRelease().then(async (active) => { if (active.id !== loaded && await saved()) location.reload(); }, () => {})
        .finally(() => { check = undefined; });
}

/**
 * `patientFetch` for an object of the page's release. Release objects are immutable, so a failure can mean that a catalogue
 * switch removed the release: the catalogue is read again, once, and the page loads again on a new active release.
 */
export async function releaseFetch(url: string, init?: RequestInit): Promise<Response> {
    try {
        const response = await patientFetch(url, init);
        if (response.status === 404) recheck();
        return response;
    } catch (error) {
        if (!init?.signal?.aborted) recheck();
        throw error;
    }
}
