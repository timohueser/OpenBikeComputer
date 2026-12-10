// Leaflet glue for the coverage map. This paints the cell catalog's own region
// boundaries as quiet affordances, each selection part's true stair-edged outline,
// and hatched not-baked patches inside the selection. No grid is ever drawn, and this
// file simply has no code that could.
//
// All Leaflet state lives on the instance; the Svelte component owns *what* to draw
// and pushes it through the `set*` methods below, so this class stays framework-free
// and the component stays Leaflet-free.
//
// Region picking is resolved here rather than by per-polygon click handlers, because
// nested regions overlap: the topmost polygon under the cursor is always the
// smallest, and the point of the ancestor ladder is that a click means "this
// ground", not "this smallest boundary". So the polygons are never interactive;
// armed hover and click do point-in-rings over every region.

import L from "leaflet";
import "leaflet/dist/leaflet.css";
import "./coverage-map.css";
import { addBasemap } from "./basemap";
import { ICON_PATHS } from "../ui/Icon.svelte";

/** [lat, lon] degrees — Leaflet's own order. */
export type DegPoint = [number, number];

/** One selection part, reduced to what the map draws. */
export interface RenderedPart {
    id: string;
    kind: "region" | "box";
    /** Stair-edged coverage rings, outer + holes, from `coverageRings`. */
    rings: DegPoint[][];
    highlighted: boolean;
}

/** Not-baked / partly-baked ground inside the selection, as merged rectangles. */
export interface RenderedWarning {
    /** [[south, west], [north, east]] */
    bounds: [DegPoint, DegPoint];
    kind: "hole" | "partial";
}

export interface CoverageMapCallbacks {
    /** An armed click found exactly one region under the point. */
    onRegionPick(regionId: string): void;
    /**
     * An armed click found several nested regions under the point. Smallest first;
     * `defaultId` is the zoom-matched suggestion (the largest chain member wholly
     * inside the current view); `x`/`y` are container pixels for the popup.
     */
    onRegionLadder(regionIds: string[], defaultId: string, x: number, y: number): void;
    /** A box was drawn; bounds in degrees, south/west/north/east. */
    onBoxDrawn(south: number, west: number, north: number, east: number): void;
    /** The in-flight box changed; return the pricing chip's text ("" hides). */
    boxDragLabel(south: number, west: number, north: number, east: number): string;
    /** Drawing was cancelled or finished — the component disarms its tool. */
    onDrawEnd(): void;
    /** A hatched warning patch was clicked — zoom is the component's call. */
    onWarningClick(kind: "hole" | "partial"): void;
}

/** A named icon of `Icon.svelte`, as markup for a key that Leaflet makes. */
const icon = (name: string) => `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${ICON_PATHS[name]}"/></svg>`;

// The selection reads amber (a choice being made), warnings read coral, the shelf
// reads quiet forest.
const REGION_STYLE: L.PathOptions = {
    color: "var(--wood)",
    weight: 1.6,
    opacity: 0.75,
    fillColor: "var(--wood)",
    fillOpacity: 0.07,
    interactive: false,
};
const REGION_HOVER_STYLE: L.PathOptions = { weight: 2.2, opacity: 0.9, fillOpacity: 0.1 };
const PART_STYLE: L.PathOptions = {
    color: "var(--amber)",
    weight: 2.5,
    fillColor: "var(--amber)",
    fillOpacity: 0.12,
    interactive: false,
};
const PART_HIGHLIGHT_STYLE: L.PathOptions = { ...PART_STYLE, weight: 4, fillOpacity: 0.2 };
/** A region over pale ground: a dashed line with no fill, so the area keeps the full colour of the map. */
const REGION_PALE_STYLE: L.PathOptions = { ...REGION_STYLE, weight: 1.2, opacity: 0.6, fill: false, dashArray: "5 4" };
/** The line around the area where the ground outside it is pale: the full colour of the map shows the area, so it has no fill. */
const AREA_STYLE: L.PathOptions = { color: "var(--ink)", weight: 1.5, opacity: 0.7, fill: false, interactive: false };
const AREA_HIGHLIGHT_STYLE: L.PathOptions = { ...AREA_STYLE, weight: 3, opacity: 1 };
// Leaflet draws the paths of one pane in the order of their arrival, so the pale ground and the routes have panes of
// their own: under and over the pane of the regions, the parts and the warnings.
const PALE_STYLE: L.PathOptions = { stroke: false, className: "coverage-pale", interactive: false, pane: "pale" };
/** Takes the colour out of the ground under it; `coverage-map.css` has the blend of its pane. */
const GREY_STYLE: L.PathOptions = { stroke: false, className: "coverage-grey", interactive: false, pane: "grey" };
/** The lines of the map cells. They show why an area grows to whole cells, and are otherwise not noticed. */
const GRID_STYLE: L.PolylineOptions = { color: "var(--ink)", weight: 1, opacity: 0.13, interactive: false, pane: "grid" };
/** The cells that a box takes while the rider draws it. */
const SNAP_STYLE: L.PathOptions = { color: "var(--ink)", weight: 1.5, opacity: 0.6, fill: false, interactive: false };
/** A cell narrower than this on the screen gets no lines: they would be a texture. */
const GRID_MIN_PX = 36;
const ROUTE_STYLE: L.PolylineOptions = { color: "var(--route)", weight: 3, interactive: false, pane: "routes" };
/** A ring around the whole map; the rings of the area are its holes. */
const WORLD: DegPoint[] = [[-89, -540], [-89, 540], [89, 540], [89, -540]];
const WARNING_STYLE: Record<"hole" | "partial", L.PathOptions> = {
    hole: { color: "var(--coral)", weight: 1.6, className: "coverage-hatch" },
    partial: { color: "var(--coral)", weight: 1, opacity: 0.6, dashArray: "3 3", className: "coverage-hatch faintly" },
};
const BOX_DRAW_STYLE: L.PathOptions = {
    color: "var(--coral)",
    weight: 2,
    dashArray: "7 5",
    fillColor: "var(--amber)",
    fillOpacity: 0.18,
};

/** Even-odd containment in a region's drawable rings, degrees — the same rule the
 *  even-odd fill draws them with, so what hovers is what is painted. */
function pointInDegRings(lat: number, lon: number, rings: DegPoint[][]): boolean {
    let inside = false;
    for (const ring of rings) {
        for (let k = 1; k < ring.length; k++) {
            const [aLat, aLon] = ring[k - 1];
            const [bLat, bLon] = ring[k];
            if (aLat > lat === bLat > lat) continue;
            const crossLon = aLon + ((lat - aLat) / (bLat - aLat)) * (bLon - aLon);
            if (lon < crossLon) inside = !inside;
        }
    }
    return inside;
}

interface ShelfRegion {
    id: string;
    name: string;
    rings: DegPoint[][];
    bounds: L.LatLngBounds;
    /** bbox span, the smallest-first sort key — monotone over nesting. */
    span: number;
}

export class CoverageMapView {
    private map: L.Map;
    private cb: CoverageMapCallbacks;

    private regionLayer: L.LayerGroup = L.layerGroup();
    private regionPolys = new Map<string, L.Polygon>();
    private regions: ShelfRegion[] = [];
    private regionArmed = false;
    private emphasized: string | null = null;
    private hoverTip: L.Tooltip;

    private paleLayer: L.LayerGroup = L.layerGroup();
    private pale = false;
    private gridLayer: L.LayerGroup = L.layerGroup();
    /** The side of a map cell and a line of the grid, in degrees; null with no cell lines. */
    private grid: { step: number; origin: number } | null = null;
    private snapRect: L.Rectangle | null = null;
    private partLayer: L.LayerGroup = L.layerGroup();
    private routeLayer: L.LayerGroup = L.layerGroup();
    private warnLayer: L.LayerGroup = L.layerGroup();
    private cellLayer: L.LayerGroup = L.layerGroup();

    private drawArmed = false;
    private drawing = false;
    private drawStart: L.LatLng | null = null;
    private drawRect: L.Rectangle | null = null;
    private drawTip: L.Tooltip;

    private resizeObs: ResizeObserver;
    /** The shelf's bounds. The pane's size settles over several layout passes (0-wide
     *  at mount, a strip, then the real grid track), and a fit computed against any of
     *  the interim sizes frames the wrong world — so the fit is re-applied on every
     *  resize until the user takes over the camera. */
    private shelfBounds: L.LatLngBounds | null = null;
    private userMoved = false;

    /** `background` draws below the overlays: by default the basemap of the active release. */
    constructor(el: HTMLElement, cb: CoverageMapCallbacks, background: (map: L.Map) => unknown = addBasemap) {
        this.cb = cb;
        // boxZoom off: shift+drag stays free for a future gesture and never fights
        // the box tool.
        this.map = L.map(el, { worldCopyJump: true, boxZoom: false, maxZoom: 18, zoomControl: false }).setView([49, 9], 5);
        L.control.zoom({ zoomInText: icon("plus"), zoomOutText: icon("minus") }).addTo(this.map);
        void background(this.map);

        // Draw order bottom-up: the pale ground, shelf, selection, warnings on top of the
        // selection they annotate, and the routes above all.
        this.map.createPane("grey").style.zIndex = "340";
        this.map.createPane("pale").style.zIndex = "350";
        this.map.createPane("grid").style.zIndex = "360";
        this.map.createPane("routes").style.zIndex = "450";
        this.paleLayer.addTo(this.map);
        this.gridLayer.addTo(this.map);
        this.map.on("moveend", () => this.drawGrid());
        this.regionLayer.addTo(this.map);
        this.cellLayer.addTo(this.map);
        this.partLayer.addTo(this.map);
        this.warnLayer.addTo(this.map);
        this.routeLayer.addTo(this.map);

        this.drawTip = L.tooltip({ className: "preview-tip", direction: "top", offset: [0, -8] });
        this.hoverTip = L.tooltip({ className: "preview-tip", direction: "top", offset: [0, -12] });

        this.map.on("mousedown", (e) => this.onDrawStart(e));
        this.map.on("mousemove", (e) => {
            this.onDrawMove(e);
            this.onRegionHover(e);
        });
        this.map.on("mouseup", () => this.onDrawFinish());
        this.map.on("click", (e) => this.onRegionClick(e));
        this.map.on("mouseout", () => this.clearRegionHover());
        // Leaflet only hears a mouseup inside its container: a drag released over the
        // steps column, or outside the window, otherwise leaves the rubber band armed
        // and drawing. The document hears every release; finishing twice is harmless,
        // because `drawing` gates it.
        document.addEventListener("pointerup", this.onDocPointerUp);

        // Any gesture on the pane hands the camera to the user for good.
        el.addEventListener("pointerdown", () => (this.userMoved = true), { capture: true });
        el.addEventListener("wheel", () => (this.userMoved = true), { capture: true, passive: true });

        this.resizeObs = new ResizeObserver(() => {
            this.map.invalidateSize();
            this.tryShelfFit();
        });
        this.resizeObs.observe(el);
        // Defensive: a zero-width SVG viewBox can survive a viewport change, so the
        // size is rechecked whenever the tab becomes visible again, where a stale
        // layout pass would otherwise go unnoticed until a resize.
        document.addEventListener("visibilitychange", this.onVisibility);
    }

    private readonly onDocPointerUp = (): void => {
        if (this.drawing) this.onDrawFinish();
    };

    private readonly onVisibility = (): void => {
        if (document.visibilityState === "visible") {
            this.map.invalidateSize();
            this.tryShelfFit();
        }
    };

    private tryShelfFit(): void {
        if (this.userMoved || !this.shelfBounds) return;
        const size = this.map.getSize();
        if (size.x === 0 || size.y === 0) return;
        this.map.fitBounds(this.shelfBounds);
    }

    destroy(): void {
        this.resizeObs.disconnect();
        document.removeEventListener("pointerup", this.onDocPointerUp);
        document.removeEventListener("visibilitychange", this.onVisibility);
        this.map.remove();
    }

    invalidateSize(): void {
        this.map.invalidateSize();
    }

    /** The catalog's named regions as quiet outlines, in place of those before. `hidden` regions are
     *  only picked, not drawn. */
    setRegions(regions: { id: string; name: string; rings: DegPoint[][] }[], hidden = false): void {
        this.regionLayer.clearLayers();
        this.regionPolys.clear();
        this.regions = [];
        const all = L.latLngBounds([]);
        for (const region of regions) {
            const poly = L.polygon(region.rings, REGION_STYLE);
            if (!hidden) poly.addTo(this.regionLayer);
            this.regionPolys.set(region.id, poly);
            const bounds = poly.getBounds();
            this.regions.push({
                ...region,
                bounds,
                span:
                    (bounds.getNorth() - bounds.getSouth()) * (bounds.getEast() - bounds.getWest()),
            });
            all.extend(bounds);
        }
        this.regions.sort((a, b) => a.span - b.span);
        if (all.isValid()) {
            this.shelfBounds = all.pad(0.25);
            this.tryShelfFit();
        }
    }

    /** Arm or disarm region picking: hover and click only resolve regions while the
     *  tool is armed, so plain drag always pans. */
    setRegionToolArmed(armed: boolean): void {
        if (armed === this.regionArmed) return;
        this.regionArmed = armed;
        if (!armed) this.clearRegionHover();
        this.setCursor(armed || this.drawArmed);
    }

    /** Every region whose boundary contains the point, smallest first. */
    private chainAt(latlng: L.LatLng): ShelfRegion[] {
        return this.regions.filter((r) =>
            r.bounds.contains(latlng) && pointInDegRings(latlng.lat, latlng.lng, r.rings),
        );
    }

    /** Whether a region's whole extent is inside the current view. */
    private fullyVisible(region: ShelfRegion): boolean {
        return this.map.getBounds().contains(region.bounds);
    }

    /**
     * The ladder's zoom-matched suggestion: the largest chain member wholly inside
     * the current view. Looking at all of Europe, that is Germany; zoomed into the
     * Schwarzwald it is Baden-Württemberg. With nothing fully visible the smallest
     * wins — the one certainly near the click.
     */
    private zoomDefault(chain: ShelfRegion[]): ShelfRegion {
        for (let k = chain.length - 1; k >= 0; k--) {
            if (this.fullyVisible(chain[k])) return chain[k];
        }
        return chain[0];
    }

    private onRegionHover(e: L.LeafletMouseEvent): void {
        if (!this.regionArmed || this.drawing) return;
        const chain = this.chainAt(e.latlng);
        if (chain.length === 0) {
            this.clearRegionHover();
            return;
        }
        const pick = this.zoomDefault(chain);
        this.emphasizeRegion(pick.id);
        const label =
            chain.length > 1 ? `${pick.name} — click to choose the size` : pick.name;
        this.hoverTip.setContent(label).setLatLng(e.latlng);
        if (!this.map.hasLayer(this.hoverTip)) this.hoverTip.addTo(this.map);
    }

    private clearRegionHover(): void {
        this.emphasizeRegion(null);
        if (this.map.hasLayer(this.hoverTip)) this.map.removeLayer(this.hoverTip);
    }

    /** Thicken one region's outline (the hover / ladder-rung preview); null
     *  restores quiet. */
    emphasizeRegion(regionId: string | null): void {
        if (regionId === this.emphasized) return;
        if (this.emphasized) this.regionPolys.get(this.emphasized)?.setStyle(this.pale ? REGION_PALE_STYLE : REGION_STYLE);
        this.emphasized = regionId;
        if (regionId) this.regionPolys.get(regionId)?.setStyle(REGION_HOVER_STYLE);
    }

    private onRegionClick(e: L.LeafletMouseEvent): void {
        if (!this.regionArmed || this.drawArmed) return;
        const chain = this.chainAt(e.latlng);
        if (chain.length === 0) return;
        if (chain.length === 1) {
            this.cb.onRegionPick(chain[0].id);
            return;
        }
        const pt = this.map.latLngToContainerPoint(e.latlng);
        this.cb.onRegionLadder(
            chain.map((r) => r.id),
            this.zoomDefault(chain).id,
            pt.x,
            pt.y,
        );
    }

    /** Fly to one region — the popover's or the ladder's pick answers with
     *  where it went. */
    fitRegion(regionId: string): void {
        const poly = this.regionPolys.get(regionId);
        if (!poly) return;
        this.userMoved = true; // deliberate navigation outranks the shelf fit
        this.map.fitBounds(poly.getBounds().pad(0.15));
    }

    /** Whether this region's whole extent is already on screen — the ladder
     *  skips the fly-to for a pick the user can see. */
    regionVisible(regionId: string): boolean {
        const region = this.regions.find((r) => r.id === regionId);
        return region ? this.fullyVisible(region) : false;
    }

    setParts(parts: RenderedPart[]): void {
        this.partLayer.clearLayers();
        for (const part of parts) {
            if (!part.rings.length) continue;
            if (!this.pale) L.polygon(part.rings, part.highlighted ? PART_HIGHLIGHT_STYLE : PART_STYLE).addTo(this.partLayer);
            else if (part.highlighted) L.polygon(part.rings, AREA_HIGHLIGHT_STYLE).addTo(this.partLayer);
        }
    }

    /**
     * Makes the ground outside `rings` grey and a little pale, so the area shows in the full colour of the map, with
     * one line around it. The names and the lines of the ground outside keep their contrast: the rider reads them to
     * choose what to add. `rings` are the outer rings and the holes of one cell set, which never cross. From then on
     * a region is a dashed line, and `setParts` draws only a highlighted part.
     */
    setPale(rings: DegPoint[][]): void {
        if (!this.pale) for (const poly of this.regionPolys.values()) poly.setStyle(REGION_PALE_STYLE);
        this.pale = true;
        this.paleLayer.clearLayers();
        L.polygon([WORLD, ...rings], GREY_STYLE).addTo(this.paleLayer);
        L.polygon([WORLD, ...rings], PALE_STYLE).addTo(this.paleLayer);
        if (rings.length) L.polygon(rings, AREA_STYLE).addTo(this.paleLayer);
    }

    /** Shows the lines of the map cells, faintly: a cell has the side `step`, and one line is at `origin`, in degrees.
     *  While the rider draws a box, a line goes around the cells that the box takes. */
    setGrid(step: number, origin: number): void {
        this.grid = { step, origin };
        this.drawGrid();
    }

    private drawGrid(): void {
        this.gridLayer.clearLayers();
        const grid = this.grid, width = this.map.getSize().x, seen = this.map.getBounds();
        if (!grid || !width || (width * grid.step) / (seen.getEast() - seen.getWest()) < GRID_MIN_PX) return;
        // As far past the view as the renderer draws, so the start of a pan shows lines.
        const view = seen.pad(0.1), south = Math.max(view.getSouth(), -85), north = Math.min(view.getNorth(), 85);
        const first = (value: number) => grid.origin + Math.ceil((value - grid.origin) / grid.step) * grid.step;
        const lines: DegPoint[][] = [];
        for (let lon = first(view.getWest()); lon <= view.getEast(); lon += grid.step) lines.push([[south, lon], [north, lon]]);
        for (let lat = first(south); lat <= north; lat += grid.step) lines.push([[lat, view.getWest()], [lat, view.getEast()]]);
        L.polyline(lines, GRID_STYLE).addTo(this.gridLayer);
    }

    /** The lines of the rider's routes, in the colour of a route, in place of those before. */
    setRoutes(lines: DegPoint[][]): void {
        this.routeLayer.clearLayers();
        for (const line of lines) L.polyline(line, ROUTE_STYLE).addTo(this.routeLayer);
    }

    /** Squares, such as the leaves of a tiled layer, each in its colour and with its label. */
    setCells(cells: { bounds: [DegPoint, DegPoint]; color: string; label: string }[]): void {
        this.cellLayer.clearLayers();
        for (const { bounds, color, label } of cells) {
            const style = { color, weight: 1.5, fillColor: color, fillOpacity: 0.35 };
            L.rectangle(bounds, style).bindTooltip(label, { className: "preview-tip", sticky: true }).addTo(this.cellLayer);
        }
    }

    setWarnings(warnings: RenderedWarning[]): void {
        this.warnLayer.clearLayers();
        for (const warning of warnings) {
            const rect = L.rectangle(warning.bounds, WARNING_STYLE[warning.kind]);
            rect.on("click", () => this.cb.onWarningClick(warning.kind));
            rect.bindTooltip(warning.kind === "hole" ? "Map data is missing here" : "Street detail may stop here", {
                className: "preview-tip",
                sticky: true,
            });
            rect.addTo(this.warnLayer);
        }
        this.ensureHatchPattern();
    }

    /** Fly to a box — a warning row was clicked. */
    flyTo(south: number, west: number, north: number, east: number): void {
        this.userMoved = true; // deliberate navigation outranks the shelf fit
        this.map.fitBounds(
            [
                [south, west],
                [north, east],
            ],
            { maxZoom: 9, padding: [24, 24] },
        );
    }

    armBoxDraw(): void {
        this.drawArmed = true;
        this.map.dragging.disable();
        this.setCursor(true);
    }

    cancelBoxDraw(): void {
        this.drawArmed = false;
        this.drawing = false;
        this.removeDrawRect();
        this.map.dragging.enable();
        this.setCursor(this.regionArmed);
    }

    private onDrawStart(e: L.LeafletMouseEvent): void {
        if (!this.drawArmed) return;
        this.drawing = true;
        this.drawStart = e.latlng;
        this.removeDrawRect();
        this.drawRect = L.rectangle(L.latLngBounds(e.latlng, e.latlng), BOX_DRAW_STYLE).addTo(this.map);
    }

    private onDrawMove(e: L.LeafletMouseEvent): void {
        if (!this.drawArmed || !this.drawing || !this.drawRect || !this.drawStart) return;
        const bounds = L.latLngBounds(this.drawStart, e.latlng);
        this.drawRect.setBounds(bounds);
        if (this.grid) {
            const { step, origin } = this.grid;
            const edge = (value: number, round: (cells: number) => number) => origin + round((value - origin) / step) * step;
            const cells = L.latLngBounds([edge(bounds.getSouth(), Math.floor), edge(bounds.getWest(), Math.floor)],
                [edge(bounds.getNorth(), Math.ceil), edge(bounds.getEast(), Math.ceil)]);
            if (this.snapRect) this.snapRect.setBounds(cells);
            else this.snapRect = L.rectangle(cells, SNAP_STYLE).addTo(this.map);
        }
        const label = this.cb.boxDragLabel(
            bounds.getSouth(),
            bounds.getWest(),
            bounds.getNorth(),
            bounds.getEast(),
        );
        this.showDrawTip(label, bounds.getNorthEast());
    }

    private onDrawFinish(): void {
        if (!this.drawArmed || !this.drawing || !this.drawRect) return;
        this.drawing = false;
        const b = this.drawRect.getBounds();
        this.cancelBoxDraw();
        // A stray click or micro-drag draws nothing.
        const nw = this.map.latLngToContainerPoint(b.getNorthWest());
        const se = this.map.latLngToContainerPoint(b.getSouthEast());
        if (Math.abs(nw.x - se.x) < 5 || Math.abs(nw.y - se.y) < 5) {
            this.cb.onDrawEnd();
            return;
        }
        this.cb.onBoxDrawn(b.getSouth(), b.getWest(), b.getNorth(), b.getEast());
        this.cb.onDrawEnd();
    }

    private removeDrawRect(): void {
        if (this.snapRect) {
            this.map.removeLayer(this.snapRect);
            this.snapRect = null;
        }
        if (this.drawRect) {
            this.map.removeLayer(this.drawRect);
            this.drawRect = null;
        }
        if (this.map.hasLayer(this.drawTip)) this.map.removeLayer(this.drawTip);
    }

    private showDrawTip(label: string, at: L.LatLng): void {
        if (label) {
            this.drawTip.setContent(label).setLatLng(at);
            if (!this.map.hasLayer(this.drawTip)) this.drawTip.addTo(this.map);
        } else if (this.map.hasLayer(this.drawTip)) {
            this.map.removeLayer(this.drawTip);
        }
    }

    private setCursor(crosshair: boolean): void {
        this.map.getContainer().classList.toggle("bbox-cursor", crosshair);
    }

    /**
     * The diagonal hatch the warning rectangles fill with. Leaflet's SVG renderer has
     * no pattern support, so the pattern is injected into the overlay pane's `<defs>`
     * once and the rectangles reference it by class (`.coverage-hatch` in app.css) —
     * CSS `fill` beats the presentation attribute Leaflet sets, which is exactly the
     * override needed here.
     */
    private ensureHatchPattern(): void {
        const svg = this.map.getPane("overlayPane")?.querySelector("svg");
        if (!svg || svg.querySelector("#obc-unbaked-hatch")) return;
        const ns = "http://www.w3.org/2000/svg";
        const defs = document.createElementNS(ns, "defs");
        const pattern = document.createElementNS(ns, "pattern");
        pattern.setAttribute("id", "obc-unbaked-hatch");
        pattern.setAttribute("width", "8");
        pattern.setAttribute("height", "8");
        pattern.setAttribute("patternUnits", "userSpaceOnUse");
        const path = document.createElementNS(ns, "path");
        path.setAttribute("d", "M0 8 L8 0");
        path.setAttribute("stroke", "var(--coral)");
        path.setAttribute("stroke-width", "1.6");
        pattern.appendChild(path);
        defs.appendChild(pattern);
        svg.insertBefore(defs, svg.firstChild);
    }
}
