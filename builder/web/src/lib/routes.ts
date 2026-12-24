// The hash each route lives at, kept in a module with no side effects:
// `router.svelte.ts` reads `location` and subscribes to `hashchange` the moment
// it is imported, so anything that only needs a URL — a link in a component,
// a node-environment test — imports this instead.

export const ROUTES = {
    home: "#/",
    planner: "#/planner",
    routes: "#/routes",
    explore: "#/explore",
    route: "#/route",
    signed: "#/signed",
    trail: "#/trail",
    ride: "#/track",
    /** A stored ride on the trainer, by its key. */
    indoor: "#/indoor",
    /** The ride on the trainer itself, by the id of its route. */
    trainer: "#/ride",
    device: "#/device",
    area: "#/device/area",
    settings: "#/settings",
    /** Only the dev server has this page. */
    arena: "#/arena",
} as const;

export type Route = keyof typeof ROUTES;

/** The recorded tab of Routes. It is the id `recorded` of the Routes page, not a route of its own, so the page stays
 * when the tab changes. */
export const RECORDED = `${ROUTES.routes}/recorded`;
/** The tab of the rides on the trainer, in the same way. */
export const INDOOR = `${ROUTES.routes}/indoor`;

// The parameters after `?` are a page's own, such as the query of the Explore page: they name no route.
const segments = (hash: string) => hash.replace(/^#?\/?/, "").replace(/\?.*$/, "").split("/").filter(Boolean);
const ROUTE_SEGMENTS = Object.entries(ROUTES).map(([route, hash]) => [route as Route, segments(hash)] as const);

/** The route with the most whole segments at the start of the hash, and the rest of the hash as its id. */
export function parseRoute(hash: string): { route: Route; id?: string } {
    const parts = segments(hash);
    let best: { route: Route; length: number } = { route: "home", length: 0 };
    for (const [route, start] of ROUTE_SEGMENTS) {
        if (start.length > best.length && start.every((segment, i) => parts[i] === segment)) best = { route, length: start.length };
    }
    const id = best.length ? parts.slice(best.length).join("/") : undefined;
    return id ? { route: best.route, id } : { route: best.route };
}
