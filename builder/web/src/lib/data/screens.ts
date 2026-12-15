// Hash routes, so that the page works behind any SSH tunnel port with no server rewrites.
import type { Area } from "./areas";

export const SCREENS = [
    { id: "bake", label: "Bake", hash: "#/bake" },
    { id: "data", label: "Sources", hash: "#/data" },
    { id: "releases", label: "Releases", hash: "#/releases" },
    // The view of one run, `#/runs/ID`, which Past bakes and other screens link to.
    { id: "runs", label: "Run", hash: "#/runs", nav: false },
] as const;

export type Screen = (typeof SCREENS)[number];

const MOVED: Record<string, Screen["id"]> = { sources: "data", overview: "data", machine: "data", local: "releases", prod: "releases" };

/** The screen of a hash such as `#/runs/ID`: its first segment names the screen. The links of
 *  screens that moved open the screen that has them now. */
export function screenAt(hash: string): Screen {
    const first = hash.replace(/^#\/?/, "").split(/[/?]/)[0];
    const id = MOVED[first] ?? first;
    return SCREENS.find((screen) => screen.id === id) ?? SCREENS[0];
}

/** The run of a hash such as `#/runs/ID`, or null on the list of runs. */
export function runAt(hash: string): string | null {
    const [first, id] = hash.replace(/^#\/?/, "").split("/");
    return first === "runs" && id ? id : null;
}

/** The area of the Data screen, `#/data?region=ID|box=W,S,E,N`. */
export function dataAt(hash: string): Area | null {
    const params = new URLSearchParams(hash.split("?")[1] ?? "");
    const [region, box] = [params.get("region"), params.get("box")];
    return region ? { flag: "--region", value: region } : box ? { flag: "--box", value: box } : null;
}

const encoded = (value: string) => encodeURIComponent(value).replaceAll("%2F", "/").replaceAll("%2C", ",");

export const dataHash = (area: Area): string => `#/data?${area.flag === "--region" ? "region" : "box"}=${encoded(area.value)}`;

export const ROAD_DATA = "geofabrik-extracts";

/** Only edits belong in the URL. The server supplies the baseline and valid choices. */
export function bakeAt(hash: string) {
    const params = new URLSearchParams(hash.split("?")[1] ?? "");
    return {
        area: dataAt(hash),
        add: params.getAll("add"),
        remove: params.getAll("remove"),
        day: params.get("day"),
        only: params.get("only"),
        plan: params.get("plan"),
        run: params.get("run"),
    };
}

export type BakeRoute = ReturnType<typeof bakeAt>;

export function bakeHash({ area, add, remove, day, only, plan, run }: Partial<BakeRoute>): string {
    const params = new URLSearchParams();
    if (area) params.set(area.flag.slice(2), area.value);
    add?.forEach((name) => params.append("add", name));
    remove?.forEach((name) => params.append("remove", name));
    if (day != null) params.set("day", day);
    if (only) params.set("only", only);
    if (plan) params.set("plan", plan);
    if (run) params.set("run", run);
    const query = params.toString().replaceAll("%2C", ",").replaceAll("%2F", "/");
    return `#/bake${query ? `?${query}` : ""}`;
}
