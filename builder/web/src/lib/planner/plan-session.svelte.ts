import { SvelteMap } from 'svelte/reactivity';
import { initCore } from '../core/bridge';
import { anchorMarker, emptyTrip, endpointLabel, guessedTrip, hasEndpoints, isWaypointLabel, pinNight, planTitle, routeLegsAround, waypointLabel, type PlaceRef, type RoutePoint, type Trip } from './editor';
import type { Coordinate } from './geo';
import { importedTrip, planOnRoads, readTracks, type ImportedLine } from './gpx-import';
import type { RouteListing, RouteSummary } from '../library/records';
import { OUTDATED, type Library, type Restore } from '../library/store';
import { downloadPlan, importPlan, isPlan, newPlan, planSummary, type Plan } from './library';
import { visitName } from './point-names';
import { LegCache } from './route-legs';
import { routePreview } from './route-preview';
import { calculateLine, profileId, requestShape, routingKey, type RoutingLine } from './routing';
import { planTrip, routeBase, stageTrip, type StageEnd, type RoutePlan } from './signed-route-plan';
import type { CatalogRecord } from './signed-routes';
import { isTrip } from './trip-validation';

type Routed = { trip: Trip; line?: RoutingLine };
/** An Undo step. `clean`: the step is the stored route, or the state with which a route that is not stored opened. At
 * most one step has it. */
type Step = {
    trip: Trip;
    clean?: true;
    /** The clean step before the save in flight: it is clean again when the save fails. A step replaced in place keeps
     * both flags. */
    before?: true;
};
type PlaceName = (coordinate: Coordinate) => string | undefined;
/** A draft to open, with the lock that `claim` took for it. */
type Draft = { trip: Trip; release?: () => void };

const historyLimit = 50;
/** Undo and redo show these recent lines at once; the leg cache calculates older lines again without a request. */
const lineLimit = 10;

function storageError(error: unknown): string {
    if (error instanceof Error && error.name === 'QuotaExceededError') return 'Browser storage is full. Delete routes you do not need, then save again.';
    if (error instanceof Error && error.name === OUTDATED) return 'The app was updated in another tab. Download the plan file to keep your changes, then reload.';
    return error instanceof Error ? error.message : 'Could not save in this browser. Download the plan file and try again.';
}

/** The `sessionStorage` key of the id of the route whose draft this tab writes. A reload, and a tab that the browser
 * copies or restores, keeps it. */
const DRAFT_KEY = 'obc-draft';
/** The prefix of the Web Lock that a tab holds while it writes the draft of a route, so another tab leaves that draft
 * alone. The browser releases it with the tab. */
const DRAFT_LOCK = 'obc-draft:';
/** Takes the lock of the draft of route `id` when no open tab holds it, in one step, so two tabs never both take it:
 * its release, or null. Without Web Locks, as on a page that is not served over HTTPS, every draft is free. */
function claim(id: string): Promise<(() => void) | null> {
    const locks = globalThis.navigator?.locks;
    if (!locks) return Promise.resolve(() => {});
    return new Promise(granted => {
        locks.request(DRAFT_LOCK + id, { ifAvailable: true }, lock => lock ? new Promise<void>(release => granted(release)) : granted(null))
            .catch(() => granted(null));
    });
}
function ownDraft(): string | null {
    try { return sessionStorage.getItem(DRAFT_KEY); } catch { return null; }
}
function setOwnDraft(id: string | null): void {
    try { if (id) sessionStorage.setItem(DRAFT_KEY, id); else sessionStorage.removeItem(DRAFT_KEY); } catch { /* The draft then lasts only for this page. */ }
}

/** The record of a route that is not stored, under which `trip` is a draft. */
function unstored(trip: Trip): Plan {
    return newPlan({ ...emptyTrip(trip.mode), bike: trip.bike, preset: trip.preset });
}

// A moved night keeps its number, and a moved marker takes the leg nearest to it. A moved point no longer stands for its
// mapped place, and an automatic label is the number of the waypoint, "Start" or "Finish" until the page names the point
// again. Moving a point routes its drawn legs again.
function movedPoint(trip: Trip, line: RoutingLine | undefined, id: string, coordinate: Coordinate): Trip {
    const point = trip.points.find(p => p.id === id);
    if (!point) return trip;
    if (point.kind === 'night') return routeLegsAround(pinNight(trip, line, point.night!, coordinate, point.label), id);
    const label = !point.autoLabel || isWaypointLabel(point.label) ? point.label : point.kind === 'start' || point.kind === 'finish' ? endpointLabel(point.kind) : waypointLabel(trip.points);
    const moved = { ...point, coordinate, label, stages: point.coordinate.every((v, i) => v === coordinate[i]) ? point.stages : undefined, placeId: undefined, placeKind: undefined };
    return routeLegsAround({ ...trip, points: trip.points.map(p => p !== point ? p : p.kind === 'marker' ? anchorMarker(trip, line, moved) : moved) }, id);
}

/**
 * The open plan: its trip, Undo history, routed line, drag preview and saved record in the browser library. The planner
 * page shows it and calls its commands. A change of the points starts the calculation of the new line. Only `save` and
 * `saveCopy` store the open state; each change writes the draft of the route instead.
 */
export class PlanSession {
    /** The record of the route as it is stored, or as it opened when it is not stored. */
    plan = $state.raw<Plan>(newPlan(emptyTrip()));
    /** The route has a record in the library. */
    stored = $state(false);
    /** The library has opened, or failed to open. */
    ready = $state(false);
    /** A download can finish while another library action is still running. */
    private actions = $state(0);
    readonly busy = $derived(this.actions > 0);
    saveError = $state('');
    plans = $state.raw<RouteListing[]>([]);
    private listing?: Promise<void>;
    private opening?: { id: string };
    private following = 0;
    /** Records of the library that are not valid plans; `plans` leaves them out. */
    unreadable = $state(0);
    private actionError = $state('');
    private listError = $state('');
    readonly libraryError = $derived(this.actionError || this.listError);
    /** GPX files read and waiting for the rider to keep their lines or plan them on roads. */
    gpxLines = $state.raw<ImportedLine[] | null>(null);
    routeError = $state('');
    dragging = $state(false);
    previewStatus = $state('');

    // The steps in Undo order; `at` is the open one. Raw state: a change replaces a step and never edits it in place.
    private history = $state.raw<Step[]>([{ trip: emptyTrip(), clean: true }]);
    private at = $state(0);
    readonly trip = $derived(this.history[this.at].trip);
    /** The open step differs from the stored route, or from the state with which a route that is not stored opened. */
    readonly changed = $derived(!this.history[this.at].clean);
    /** "Save" is enabled: a stored route with changes, or a route that is not stored and has points. */
    readonly canSave = $derived(this.stored ? this.changed : this.trip.points.length > 0);
    readonly canUndo = $derived(this.at > 0);
    readonly canRedo = $derived(this.at < this.history.length - 1);

    private readonly lines = new SvelteMap<string, RoutingLine>();
    /** The line of the trip, once it is calculated. */
    readonly line = $derived(hasEndpoints(this.trip) ? this.lines.get(routingKey(this.trip)) : undefined);
    private preview = $state.raw<Required<Routed> | null>(null);
    private last = $state.raw<Required<Routed> | null>(null);
    /** What the map, the panel and the profile show: the drag preview, the trip, or the last routed trip while the line of
     * the trip is calculated. A failed calculation shows no line. */
    readonly shown = $derived.by((): Routed => {
        const current: Routed = this.preview ?? { trip: this.trip, line: this.line };
        return current.line || this.routeError || !this.last ? current : this.last;
    });
    /** The shown line belongs to an earlier trip. */
    readonly stale = $derived(this.shown.trip !== (this.preview?.trip ?? this.trip));

    private readonly legs = new LegCache();
    private library?: Library;
    /** The calls of `importFiles`: only the latest one reads its GPX files, as the core can load for seconds. */
    private importCalls = 0;
    // The calculation in flight, or the one that failed, so a label edit neither restarts nor clears it.
    private request?: { key: string; abort: AbortController };
    private lastWrite: Promise<unknown> = Promise.resolve();
    /** The number of writes called, and the call number of the latest one that failed. */
    private writes = 0;
    private failed = 0;
    // The save in flight. Each open of a route, each discard and each later save waits for it, so a save always
    // ends on the route that it started with, and a failed save shows on that route.
    private saving: Promise<unknown> = Promise.resolve();
    private inFlight = 0;
    private closed = false;
    /** The route whose draft this tab writes, and the release of its lock. */
    private owned: string | null = null;
    private release = () => {};
    private stopFollowing = () => {};
    private readonly previews = routePreview((draft: Trip, signal: AbortSignal) => this.calculate(draft, signal), (trip, line) => {
        this.preview = this.last = { trip, line };
        this.previewStatus = 'Route preview · release to keep';
    }, error => { this.previewStatus = error instanceof Error ? error.message : 'Preview unavailable.'; });

    /** `opened` runs after another plan replaces the trip, so the page can reset its view. */
    constructor(private readonly opened: (plan: Plan) => void = () => {}) {}

    /** Continues the own draft of the tab; else the newest draft of a route that is not stored, which no other way
     * reaches; else opens the route that was active when the planner closed, with its draft. A draft that another open
     * tab writes stays with that tab. It follows the changes of the open route by other pages. */
    async start(library: Library): Promise<void> {
        this.library = library;
        this.stopFollowing = library.onChange((store, key, external) => {
            if (store !== 'routes') return;
            if (this.opening?.id === key) this.opening = undefined;
            if (key === this.plan.id) void this.follow(key, external);
            if (this.listing) this.list(library);
        }, true);
        try {
            const own = ownDraft(), mine = own ? await library.draft(own) : undefined;
            if (mine && isTrip(mine.trip)) return await this.resume(library, mine.id, { trip: mine.trip });
            if (own) setOwnDraft(null);
            for (const { id } of await library.unstoredDrafts(isTrip)) {
                const draft = await this.claimDraft(library, id);
                if (draft) return await this.resume(library, id, draft);
            }
            const id = await library.state('active');
            const plan = id ? await this.get(library, id) : undefined;
            const draft = plan && await this.claimDraft(library, plan.id);
            if (plan && !this.closed) this.install(plan, true, draft);
            else draft?.release?.();
        } catch (error) { this.saveError = storageError(error); }
        finally { this.ready = true; }
    }

    close(): void {
        this.closed = true;
        this.closeList();
        this.opening = undefined;
        this.release();
        this.stopFollowing();
        this.cancelPreview();
        this.request?.abort.abort();
    }

    /** Calculates the line of any plan with the leg cache of the session, such as a route of the catalog. */
    calculate(trip: Trip, signal: AbortSignal): Promise<RoutingLine> {
        return calculateLine(trip, signal, this.legs);
    }

    /** Replaces the trip with an edited copy as one Undo step. `line`, when known, is the line of `next`. A day count that
     * the rider did not set follows the line of the step, here or when the line arrives. */
    commit(next: Trip, line?: RoutingLine): void {
        this.step({ trip: next }, line);
    }

    undo(): boolean {
        return this.canUndo && this.travel(this.at - 1);
    }

    redo(): boolean {
        return this.canRedo && this.travel(this.at + 1);
    }

    /** Shows the route with point `id` at `coordinate` once the pointer rests there. The trip does not change. */
    previewMove(id: string, coordinate: Coordinate): void {
        if (!hasEndpoints(this.trip)) return;
        this.dragging = true;
        this.previewStatus = 'Hold still to preview the route';
        this.previews.move(movedPoint(this.trip, this.line, id, coordinate));
    }

    /** Moves point `id`. A preview of the same points gives the line at once. */
    movePoint(id: string, coordinate: Coordinate): void {
        const moved = movedPoint(this.trip, this.line, id, coordinate), preview = this.preview;
        this.commit(moved, preview && routingKey(preview.trip) === routingKey(moved) ? preview.line : undefined);
    }

    /** Names a visit whose label is still its number after the mapped place it is on, else the nearest address. A name is
     * metadata: no Undo step. */
    async nameVisit(point: RoutePoint): Promise<void> {
        if (!point.autoLabel || point.kind !== 'waypoint' || !isWaypointLabel(point.label)) return;
        const coordinate: Coordinate = [...point.coordinate];
        const name = await visitName(coordinate);
        if (name) this.autoName(point.id, coordinate, name.label, name.place);
    }

    /** Writes a found name on point `id` while it keeps its automatic label at `coordinate`, so a late answer names no point
     * that moved. A `place` makes the point stand for that mapped place. A name is metadata: no Undo step. */
    autoName(id: string, coordinate: Coordinate, label: string, place?: PlaceRef): void {
        const current = this.trip.points.find(p => p.id === id);
        if (this.closed || !current?.autoLabel || current.coordinate[0] !== coordinate[0] || current.coordinate[1] !== coordinate[1]) return;
        const named = { ...this.trip, points: this.trip.points.map(p => p.id === id ? { ...p, label, ...place } : p) };
        this.show(this.history.map((step, i) => i === this.at ? { ...step, trip: named } : step), this.at);
        if (this.changed) this.keepDraft();
    }

    retry(): void {
        this.route(true);
    }

    /** Stores the open state, and deletes its draft. `name` names a route that is not stored; a stored route keeps its
     * name. The open step becomes the only clean step before the write: a draft write called before runs first, and a
     * line that arrives during the save writes no draft. A failed save gives the flags of before back. True when the
     * route is stored. */
    save(name = ''): Promise<boolean> {
        return this.store(() => ({ ...this.snapshot(), ...!this.stored && { name: name.trim().slice(0, 120) } }), saved => this.plan = saved);
    }

    /** Stores the open state as a new route named `name`, and opens it with the Undo history. The first route stays as
     * it is stored, and its draft goes. */
    saveCopy(name: string): Promise<boolean> {
        const from = this.plan.id;
        return this.store(() => ({ ...newPlan(this.trip, name), summary: this.snapshot().summary }), saved => {
            this.plan = saved;
            void this.write(library => library.removeDraft(from));
        });
    }

    /** Waits for the save in flight, so that `changed` tells whether the open route has changes that are not stored. */
    async whenSaved(): Promise<void> {
        await this.saving;
    }

    /** Waits for the last write; true when it succeeded and no write before it left its error. A write to another
     * store can still be on its way: the browser ends a draft write without the page, and a later open writes the
     * summary and the active route again. */
    saved(): Promise<boolean> {
        return this.lastWrite.then(() => !this.saveError, () => false);
    }

    /** Commits the stored route, or the state with which a route that is not stored opened, as one Undo step that is the
     * only clean step. Its Undo is the plain Undo, which writes the draft again. */
    async discard(): Promise<boolean> {
        await this.saving;
        if (!this.changed) return false;
        this.step({ trip: this.plan.trip, clean: true });
        return true;
    }

    /** Downloads a plan of the library; the open plan with its latest edits, also when the library fails. */
    download({ id }: { id: string } = this.plan): void {
        if (id === this.plan.id) return downloadPlan(this.snapshot());
        void this.act(async library => downloadPlan(await this.storedPlan(library, id)));
    }

    listPlans(): Promise<boolean> {
        this.listing = Promise.resolve();
        return this.act(async library => {
            await this.lastWrite.catch(() => {});
            if (!this.listing) return false;
            this.list(library);
            await this.listing;
            return !this.libraryError;
        });
    }

    /** The shell keeps the planner mounted even after the rider leaves it. */
    closeList(): void {
        this.listing = undefined;
        this.listError = '';
        this.plans = [];
        this.unreadable = 0;
    }

    /** Opens plan `id` of the library with its draft. The draft of the open route stays. */
    open(id: string): Promise<boolean> {
        const request = this.opening = { id };
        return this.act(async library => {
            let draft: Draft | undefined;
            try {
                const latest = await this.storedPlan(library, id);
                if (this.opening !== request) return false;
                draft = await this.claimDraft(library, id);
                if (this.opening !== request) return false;
                await library.setState('active', id);
                if (this.opening !== request) {
                    // A change can cancel the open during the write. Leave a newer selection alone.
                    await library.changeState('active', active => active === id ? (this.stored ? this.plan.id : null) : active ?? null);
                    return false;
                }
                this.install(latest, true, draft);
                draft = undefined;
            } catch (error) {
                if (this.opening !== request) return false;
                throw error;
            } finally {
                draft?.release?.();
                if (this.opening === request) this.opening = undefined;
            }
        });
    }

    /** `follow` gives the open plan its new name. The changes and the draft of the open plan stay. */
    rename(plan: { id: string }, name: string): Promise<boolean> {
        return this.act(async library => {
            await library.renameRoute(plan.id, name);
            await this.listing;
        });
    }

    /** Stores a copy of the stored record `plan`, also when it is open with changes: "My routes" shows the stored route. */
    duplicate({ id }: { id: string }): Promise<boolean> {
        return this.create(async library => {
            const plan = await this.storedPlan(library, id);
            return { ...newPlan(plan.trip, `${plan.name || planTitle(plan.trip)} (copy)`), summary: plan.summary };
        });
    }

    /** Deletes the records of the library that are not valid plans. */
    removeUnreadable(): Promise<boolean> {
        return this.act(async library => {
            for (const id of (await library.routeList()).unreadable) await library.removeRoute(id, true);
            await this.listing;
        });
    }

    /** Deletes a plan; deleting the open plan opens a new empty one. Resolves with its Undo, which puts the plan back in
     * the list as it was stored, with its draft, and leaves the open plan open; null when the delete failed. */
    async remove(plan: { id: string }): Promise<(() => Promise<boolean>) | null> {
        let restore: Restore = async () => {};
        const removed = await this.act(async library => {
            await this.lastWrite.catch(() => {});
            restore = await library.removeRoute(plan.id);
            if (plan.id === this.plan.id) this.install(newPlan(emptyTrip()), false);
            await this.listing;
        });
        return removed ? () => this.act(async () => {
            await restore();
            await this.listing;
        }) : null;
    }

    /** Plan files open one by one; GPX files wait in `gpxLines` for one choice for all of them. */
    async importFiles(files: File[]): Promise<void> {
        const call = ++this.importCalls;
        this.gpxLines = null;
        const gpx = files.filter(file => /\.gpx$/i.test(file.name));
        if (!gpx.length) {
            for (const file of files) await this.create(async () => importPlan(await file.text()));
            return;
        }
        await this.act(async () => {
            if (gpx.length < files.length) throw new Error('Import GPX files and plan files separately.');
            const [texts] = await Promise.all([
                Promise.all(gpx.map(async file => ({ name: file.name, text: await file.text() }))),
                initCore().catch((cause: unknown) => {
                    console.info('Builder core:', cause);
                    throw new Error('The GPX reader did not load. Check the connection, then import again.', { cause });
                }),
            ]);
            if (call === this.importCalls) this.gpxLines = readTracks(texts);
        });
    }

    /** Opens the waiting GPX lines as one plan, planned on roads or kept as drawn. Returns the names of the files that kept
     * their line, or undefined when the import failed. */
    async importGpx(roads: boolean, placeName: PlaceName): Promise<string[] | undefined> {
        const lines = this.gpxLines!;
        this.gpxLines = null;
        let failed: string[] = [];
        const done = await this.create(async () => {
            const planned = roads ? await planOnRoads(lines, line => requestShape(line, profileId(this.trip))) : { lines, failed: [] };
            const trip = importedTrip(this.trip, planned.lines);
            failed = planned.failed;
            return newPlan({ ...trip, points: trip.points.map(p => p.kind === 'via' || p.kind === 'marker' ? p : { ...p, label: placeName(p.coordinate) ?? p.label }) }, lines[0].name);
        });
        return done ? failed : undefined;
    }

    /** Opens a signed route as a new route that is not stored. */
    planSignedRoute(route: CatalogRecord, plan: RoutePlan, placeName: PlaceName, ends?: StageEnd[]): Promise<boolean> {
        const base = routeBase(route, this.trip);
        const trip = ends ? stageTrip(base, plan, ends, route.loop, placeName) : planTrip(base, plan, route.loop);
        return this.openNew(newPlan({ ...trip, points: trip.points.map(p => p.kind === 'start' || p.kind === 'finish' ? { ...p, label: placeName(p.coordinate) ?? p.label } : p) }));
    }

    /** Opens a new empty one-day route with the activity and preset of the open plan. */
    newPlan(): Promise<boolean> {
        return this.openNew(newPlan({ ...emptyTrip(), bike: this.trip.bike, preset: this.trip.preset }));
    }

    /** A delete in another tab takes the draft too. Give live edits their own draft so Undo of that delete
     * can restore the original independently. */
    private async follow(id: string, external = false): Promise<void> {
        const run = ++this.following;
        await this.saving;
        const record = await this.library!.route(id).catch(() => null);
        if (run !== this.following || this.closed || this.plan.id !== id || record === null) return;
        if (!record && external && this.changed) {
            this.plan = newPlan(this.plan.trip, this.plan.name);
            this.stored = false;
            this.history = this.history.map(({ trip }) => ({ trip }));
            this.keepDraft();
        } else if (!record) this.install(newPlan(emptyTrip()), false);
        else if (record.name !== this.plan.name) this.plan = { ...this.plan, name: record.name };
    }

    private openNew(plan: Plan): Promise<boolean> {
        return this.act(async library => {
            await library.setState('active', null);
            this.install(plan, false);
        });
    }

    /** The draft of route `id` with its lock, when no open tab writes it. */
    private async claimDraft(library: Library, id: string): Promise<Draft | undefined> {
        const release = await claim(id);
        if (!release) return undefined;
        const draft = await library.draft(id).catch(() => undefined);
        if (draft && isTrip(draft.trip)) return { trip: draft.trip, release };
        release();
    }

    /** Opens the draft of route `id`, stored or not. */
    private async resume(library: Library, id: string, draft: Draft): Promise<void> {
        const route = await this.get(library, id).catch(error => { draft.release?.(); throw error; });
        if (this.closed) draft.release?.();
        else this.install(route ?? { ...unstored(draft.trip), id }, !!route, draft);
    }

    /** Makes `id` the route whose draft this tab writes, with its lock, or none. `release` is a lock that `claim` took. */
    private own(id: string | null, release?: () => void): void {
        setOwnDraft(id);
        if (id === this.owned) return release?.();
        this.release();
        this.owned = id;
        this.release = release ?? (() => {});
        if (!id || release) return;
        const held = new Promise<void>(resolve => this.release = resolve);
        void globalThis.navigator?.locks?.request(DRAFT_LOCK + id, () => held).catch(() => {});
    }

    /** The open state as a record. With no calculated line, the summary is null, so no page shows the numbers of another
     * state; the line that arrives later writes it. */
    private snapshot(): Plan {
        return { ...this.plan, trip: this.trip, summary: this.line ? planSummary(this.trip, this.line) : null, updatedAt: Date.now() };
    }

    /** Writes the record that `make` gives, with the open step as the only clean step, and runs `stored` after the
     * write. */
    private store(make: () => Plan, stored: (saved: Plan) => void): Promise<boolean> {
        // A save takes the state of the moment the rider asks; a save asked during another one takes the state after it.
        const start = () => this.storeNow(make(), stored);
        // The count drops before the caller hears the end, so a save that the caller then asks starts at once.
        const run = (this.inFlight ? this.saving.then(start) : start()).finally(() => this.inFlight--);
        this.inFlight++;
        // Never rejects: each switch, discard and later save waits for it.
        this.saving = run.then(() => {}, () => {});
        return run;
    }

    private async storeNow(route: Plan, stored: (saved: Plan) => void): Promise<boolean> {
        const at = this.at;
        this.history = this.history.map(({ clean, before: _, ...step }, i) => i === at ? { ...step, clean: true, ...clean && { before: true } } : clean ? { ...step, before: true } : step);
        try {
            const saved = await this.write(async library => {
                const saved = await library.saveRoute(route);
                await library.setState('active', saved.id);
                return saved;
            });
            this.history = this.history.map(({ before: _, ...step }) => step);
            this.stored = true;
            stored(saved);
            // An edit during the save goes to the draft of the route that is now open.
            if (this.changed) {
                this.keepDraft();
                return true;
            }
            this.own(null);
            // The line arrived during the save.
            if (!saved.summary && this.line) this.writeSummary(planSummary(this.trip, this.line));
            return true;
        } catch {
            // The transaction deleted no draft.
            this.history = this.history.map(({ clean: _, before, ...step }) => before ? { ...step, clean: true } : step);
            // An Undo or a Redo during the save wrote or deleted the draft by the flags of then. The error of the save
            // stays: a draft write is no save.
            this.keepDraft(false);
            return false;
        }
    }

    /** Writes the open state to the draft of the route when it is changed, and deletes the own draft when it is not.
     * With `clears` false, its success keeps the error of an earlier write. */
    private keepDraft(clears = true): void {
        const id = this.plan.id;
        if (!this.library) return;
        if (this.changed) {
            this.own(id);
            void this.write(library => library.saveDraft({ id, updatedAt: Date.now(), trip: this.trip }), clears).catch(() => {});
        } else if (this.owned === id) {
            this.own(null);
            void this.write(library => library.removeDraft(id), clears).catch(() => {});
        }
    }

    /** Runs a write of the open route. The writes that share a store run in order. A failed write shows its error until
     * a write of the same route called after it succeeds: writes to different stores end in any order. */
    private write<T>(work: (library: Library) => Promise<T>, clears = true): Promise<T> {
        const id = this.plan.id;
        if (!this.library) {
            this.saveError = 'Browser storage is unavailable. Download the plan file to keep your route.';
            return Promise.reject(new Error(this.saveError));
        }
        const result = work(this.library), call = ++this.writes;
        this.lastWrite = result;
        result.then(() => { if (clears && this.plan.id === id && call > this.failed) this.saveError = ''; }, error => {
            this.failed = Math.max(this.failed, call);
            if (this.plan.id === id) this.saveError = storageError(error);
        });
        return result;
    }

    private step(next: Step, line?: RoutingLine): void {
        const kept = this.history.slice(0, this.at + 1).slice(-historyLimit).map(({ clean, ...step }) => next.clean || !clean ? step : { ...step, clean });
        if (line) this.remember(routingKey(next.trip), line);
        this.cancelPreview();
        this.show([...kept, { ...next, trip: guessedTrip(next.trip, this.lines.get(routingKey(next.trip))) }], kept.length);
        this.keepDraft();
    }

    /** Runs a library action; its error shows in `libraryError`. True when it completed and was not cancelled. */
    private async act(work: (library: Library) => Promise<boolean | void>): Promise<boolean> {
        this.actions++;
        this.actionError = '';
        try {
            if (!this.library) throw new Error('Browser storage is unavailable. Download the plan file to keep your route.');
            await this.saving;
            return await work(this.library) !== false;
        } catch (error) {
            this.actionError = storageError(error);
            return false;
        } finally { this.actions--; }
    }

    /** Stores a route that the rider adds, such as an import or a copy, and opens it. */
    private create(make: (library: Library) => Plan | Promise<Plan>): Promise<boolean> {
        return this.act(async library => {
            const plan = await make(library);
            const saved = await library.saveRoute(plan);
            await library.setState('active', saved.id);
            this.install(saved, true);
            await this.listing;
        });
    }

    /** The routes of the library that are plans, most recently edited first, and the number of the others. */
    private list(library: Library): void {
        // A restore emits a change for each saved route. Read once after all its notifications.
        const read = this.listing = Promise.resolve().then(async () => {
            if (read !== this.listing) return;
            const { routes, unreadable } = await library.routeList();
            if (read !== this.listing) return;
            this.plans = routes.filter(route => route.plan).sort((a, b) => b.updatedAt - a.updatedAt);
            this.unreadable = unreadable.length;
            this.listError = '';
        }).catch(error => { if (read === this.listing) this.listError = storageError(error); });
    }

    private async storedPlan(library: Library, id: string): Promise<Plan> {
        const plan = await this.get(library, id);
        if (!plan) throw new Error('This route was deleted. Open another with “Open route…” in “More”.');
        return plan;
    }

    private async get(library: Library, id: string): Promise<Plan | undefined> {
        const route = await library.route(id);
        if (route && !isPlan(route)) throw new Error('Saved route is invalid. Open another route or import a backup.');
        return route;
    }

    /** Opens `plan` as one clean step, and `draft` as the Undo step after it. A route that is not stored has no state
     * to go back to, so its draft is the only step: an Undo would delete the only copy. The tab then writes the draft of
     * `plan` only. */
    private install(plan: Plan, stored: boolean, opened?: Draft): void {
        this.following++;
        const draft = opened?.trip;
        this.cancelPreview();
        this.plan = plan;
        this.stored = stored;
        this.last = null;
        this.saveError = '';
        this.own(draft ? plan.id : null, opened?.release);
        const steps: Step[] = draft && !stored ? [{ trip: draft }] : [{ trip: plan.trip, clean: true }, ...draft ? [{ trip: draft }] : []];
        this.show(steps, steps.length - 1);
        this.opened(plan);
    }

    private travel(at: number): true {
        this.cancelPreview();
        this.show(this.history, at);
        this.keepDraft();
        return true;
    }

    private show(history: Step[], at: number): void {
        this.opening = undefined;
        this.history = history;
        this.at = at;
        const trip = this.trip, line = this.line;
        this.last = line ? { trip, line } : hasEndpoints(trip) ? this.last : null;
        this.route();
    }

    private writeSummary(summary: RouteSummary): void {
        const { id, trip } = this.plan;
        this.plan = { ...this.plan, summary };
        void this.write(library => library.setSummary(id, summary, trip)).catch(() => {});
    }

    /** Ends the drag preview. */
    cancelPreview(): void {
        this.previews.cancel();
        this.preview = null;
        this.dragging = false;
    }

    private remember(key: string, line: RoutingLine): void {
        this.lines.delete(key);
        this.lines.set(key, line);
        if (this.lines.size > lineLimit) this.lines.delete(this.lines.keys().next().value!);
    }

    /** Calculates the line of the trip, unless it is known or the same calculation is in flight or failed. */
    private route(retry = false): void {
        const trip = this.trip, key = routingKey(trip);
        if (!retry && this.request?.key === key) return;
        this.request?.abort.abort();
        this.request = undefined;
        this.routeError = '';
        if (!hasEndpoints(trip) || this.lines.has(key)) return;
        const request = this.request = { key, abort: new AbortController() };
        this.calculate(trip, request.abort.signal).then(line => {
            if (request.abort.signal.aborted) return;
            this.request = undefined;
            this.remember(key, line);
            // Undo and Redo reuse the cached line and never guess, so every step of this route takes the guess now.
            this.history = this.history.map(step => routingKey(step.trip) === key ? { ...step, trip: guessedTrip(step.trip, line) } : step);
            this.last = { trip: this.trip, line };
            // A clean step stays clean: the guessed days and the visit names are calculated again at each open. A stored
            // route that lacks its summary gets only the summary.
            if (this.changed) this.keepDraft();
            else if (this.stored && !this.plan.summary) this.writeSummary(planSummary(this.trip, line));
        }, error => {
            if (!request.abort.signal.aborted) this.routeError = error instanceof Error ? error.message : 'Routing is unavailable.';
        });
    }
}
