import type { PlannerConfig } from '../../planner/config';
import { decodedTiles, openSource, requestSignal, type Source, type Tiles } from '../../planner/layers/archive';
import { releaseFetch } from '../../planner/release';
import { MiB, type Budget } from '../budget';
import type { GroundResult } from '../ground/pages';
import { rulesOf, type Rules } from '../rules/regions';
import { Failures } from './failures';
import type { GroundDate } from './ground-pages';
import type { Body, GroundJob } from './ground-worker';

/** The archives of the release (specs/trailview-tiles.md), by their names in the catalogue's `layers`. */
const NAMES = {
    ground: 'trailview-ground',
    q1: 'trailview-colour-q1', q2: 'trailview-colour-q2', q3: 'trailview-colour-q3', q4: 'trailview-colour-q4',
} as const;
type Layer = keyof typeof NAMES;
const QUARTERS = ['q1', 'q2', 'q3', 'q4'] as const;
/** The snow archive (specs/planner-snow-tiles.md), by its name in the catalogue's `layers`. */
const SNOW = 'snow';
/** The archives that fail only the loads that read them: the colour quarters and the snow. */
type Optional = (typeof QUARTERS)[number] | typeof SNOW;
// The first quarter gives the colour variant and zooms. The others open only for a date that uses them.
const INITIAL: Optional[] = ['q1', SNOW];
const nameOf = (layer: Optional) => (layer === SNOW ? SNOW : NAMES[layer]);
/** The metadata key and the value of the format of each archive that TrailView reads. */
const FORMATS = { ground: ['trailview_format', 3], colour: ['trailview_format', 2], snow: ['snow_format', 1] } as const;
/** The coarsest snow zoom that a missing tile reads: one coarser than the MODIS zoom of the snow archive. */
const SNOW_COARSE = 7;
export const WORKERS = 2;
/** The archives that keep tile bodies: the ground, the four colour quarters and the snow. */
export const ARCHIVES = Object.keys(NAMES).length + 1;

/** Why TrailView does not read an archive as a layer; undefined where it reads it. */
function unread(source: Source, layer: Body['layer']): string | undefined {
    const [key, value] = FORMATS[layer], format = source.metadata[key];
    return format === value ? undefined : `TrailView reads ${layer} ${key} ${value}, not ${format}.`;
}
/** An open archive of a layer, which fails where TrailView does not read its format. */
const opened = (url: string, layer: Body['layer'], stop: AbortSignal) => openSource(url, stop).then(source => {
    const why = unread(source, layer);
    if (why) throw new Error(why);
    return source;
});
const leftOut = (name: string) => (error: unknown) => void console.warn(`TrailView leaves out ${name}: ${error instanceof Error ? error.message : error}`);

/** An open archive and the bodies of its tiles. */
interface Archive { source: Source; tiles: Tiles<ArrayBuffer> }

/**
 * The ground of a release: the ruleset, the archives of the ground, colour and snow layers, and the
 * workers that build the ground pages of a ground tile on a date.
 */
export class GroundSource {
    onAttribution?: () => void;
    requests = 0;
    bytes = 0;
    failed = 0;
    /** The open archives; null for a colour quarter or the snow that the release lacks or whose format TrailView does not read. */
    private readonly archives: Partial<Record<Layer | Optional, Archive | null>>;
    /** The colour quarters and the snow whose archive opens. */
    private readonly opening = new Set<Optional>();
    private readonly first = new Map<Optional, Promise<void>>();
    /** The colour quarters and the snow whose archive failed to open. The ground tiles that came without one wait too, and their waits ask for the frames. */
    private readonly failures = new Failures(() => {});
    private readonly waiting = new Map<number, { worker: Worker; resolve: (data: GroundResult) => void; reject: (error: Error) => void }>();
    private next = 0;

    /** `caps` of the budget: the bodies kept per archive, so a new device or a page that comes back builds again without a request, and the decoded images of each worker. */
    private constructor(readonly rules: Rules, ground: Source, private readonly urls: Partial<Record<string, string>>, private readonly workers: Worker[], private readonly stop: AbortSignal, private readonly caps: Budget['caps']) {
        this.archives = { ground: { source: ground, tiles: this.kept(ground) } };
        stop.addEventListener('abort', () => {
            for (const wait of this.waiting.values()) wait.reject(stop.reason);
            this.waiting.clear();
        });
        for (const worker of this.workers) {
            worker.onmessage = ({ data }) => {
                const wait = this.waiting.get(data.id);
                this.waiting.delete(data.id);
                if (data.error) wait?.reject(new Error(data.error));
                else wait?.resolve(data);
            };
            // A worker that fails or sends what does not arrive fails the jobs it holds.
            worker.onerror = worker.onmessageerror = () => {
                for (const [id, wait] of this.waiting) {
                    if (wait.worker !== worker) continue;
                    this.waiting.delete(id);
                    wait.reject(new Error('The ground worker failed.'));
                }
            };
        }
    }

    /**
     * The ground of a config; undefined when it has no ruleset or no ground archive. Only the rules
     * and the ground fail it: a colour quarter or the snow that does not open is left out of the loads
     * until it opens (`pages`). An abort of `stop` ends its requests and its workers. `caps` of the budget
     * size the bodies and the decoded images kept.
     */
    static async open(config: PlannerConfig, caps: Budget['caps'], stop = new AbortController().signal): Promise<GroundSource | undefined> {
        const urls = config.layers as Partial<Record<string, string>>;
        if (!config.trailview_rules || !urls[NAMES.ground]) return undefined;
        const opening = INITIAL.map(layer => {
            const url = urls[nameOf(layer)];
            return url ? openSource(url, stop) : undefined;
        });
        // The ruleset, the archives and the workers' scripts load side by side.
        const workers = Array.from({ length: WORKERS }, () => new Worker(new URL('./ground-worker.ts', import.meta.url), { type: 'module' }));
        stop.addEventListener('abort', () => workers.forEach(worker => worker.terminate()));
        try {
            const [rules, source] = await Promise.all([
                releaseFetch(config.trailview_rules, { signal: AbortSignal.any([requestSignal(), stop]) }).then(async response => {
                    if (!response.ok) throw new Error(`The TrailView rules answered ${response.status}.`);
                    return rulesOf(await response.json());
                }),
                opened(urls[NAMES.ground]!, 'ground', stop),
                Promise.all(opening.map(open => open?.catch(() => undefined))),
            ]);
            stop.throwIfAborted();
            const ground = new GroundSource(rules, source, urls, workers, stop, caps);
            // A worker that cannot decode the ground fails it once, not every tile.
            await Promise.all(workers.map(worker => ground.post(worker)));
            await Promise.all(INITIAL.map((layer, k) => ground.openLayer(layer, opening[k])));
            return ground;
        } catch (error) {
            for (const worker of workers) worker.terminate();
            throw error;
        }
    }

    /** The finest level with ground pages: one finer than the ground's last zoom. */
    get finest(): number {
        return this.archives.ground!.source.maxZoom + 1;
    }

    /** The credits of the layers. */
    get attribution(): string[] {
        const credits = Object.values(this.archives).map(archive => String(archive?.source.metadata.attribution ?? ''));
        return [...new Set(credits.filter(Boolean))];
    }

    /** The coarsest level whose pages carry the satellite colour. */
    get coloured(): number {
        return (this.archives.q1?.source.minZoom ?? Infinity) + 1;
    }

    /** The colour variant of the release, from the colour metadata. */
    get colour(): string {
        return String(this.archives.q1?.source.metadata.variant ?? 'none');
    }

    /**
     * The four pages of ground tile z/x/y on a date, with the two quarters around it and the snow on
     * the date's band; null where it has no ground. A failed ground tile fails them; a failed tile of
     * another layer, or one whose archive is not open, leaves that layer out, and the pages are not complete.
     */
    async pages(z: number, x: number, y: number, quarters: [number, number], date: GroundDate, world: number): Promise<GroundResult> {
        let complete = true;
        const optional = (body: Promise<Body | undefined>) => body.catch(() => void (complete = false));
        // An archive that failed to open opens again for a later load, once its wait ends.
        const open = (layer: Optional) => {
            const archive = this.archives[layer];
            if (archive !== undefined) return archive;
            complete = false;
            if (!this.opening.has(layer) && !this.failures.waits(layer)) void this.openLayer(layer);
            return undefined;
        };
        const at = (name: string, archive: Archive | null | undefined, zoom: number, layer: Body['layer']) =>
            this.body(name, archive, Math.min(zoom, archive?.source.maxZoom ?? -1), x, y, z, layer);
        // The first quarter gives the zooms of the colour.
        const colour = open(QUARTERS[0])?.source, zc = Math.min(z, colour?.maxZoom ?? -1);
        const coloured = colour !== undefined && zc >= colour.minZoom;
        const quarter = async (q: number) => {
            const layer = QUARTERS[q];
            if (layer !== 'q1' && this.archives[layer] === undefined) {
                if (!this.first.has(layer)) this.first.set(layer, this.openLayer(layer));
                await this.first.get(layer);
            }
            return at(layer, open(layer), zc, 'colour');
        };
        const [ground, a, b, snow] = await Promise.all([
            at('ground', this.archives.ground, z, 'ground'),
            ...(coloured ? quarters.map(q => optional(quarter(q))) : [undefined, undefined]),
            optional(this.snowBody(open(SNOW), z, x, y)),
        ]);
        const job: GroundJob = { z, x, y, ground, quarters: coloured ? [a, b] : undefined, snow, date, world, regionCount: this.rules.regions.length };
        // Each worker decodes for itself. The colour tile picks the worker, so the tiles that read one colour image share its decode,
        // and a tile that comes back goes to the worker that decoded it. Neighbours alternate, which shares a view out evenly.
        const up = coloured ? z - zc : 0;
        const bodies = [ground, a, b, snow].flatMap(body => (body ? [body.body] : []));
        const built = await this.post(this.workers[((x >> up) + (y >> up)) % WORKERS], job, bodies);
        return { pages: built.pages, complete: complete && built.complete };
    }

    /** The answer of a worker to a job, or without one to its first message: its cap and its decode probe. */
    private post(worker: Worker, job?: GroundJob, transfer: ArrayBuffer[] = []): Promise<GroundResult> {
        this.stop.throwIfAborted();
        const id = this.next++;
        return new Promise((resolve, reject) => {
            this.waiting.set(id, { worker, resolve, reject });
            worker.postMessage(job ? { id, job } : { id, bytes: this.caps.groundDecode * MiB }, transfer);
        });
    }

    /** The body of the tile of an archive at a zoom that holds tile z/x/y of zoom `of`; undefined where the archive has none. */
    private async body(name: string, archive: Archive | null | undefined, zoom: number, x: number, y: number, of: number, layer: Body['layer']): Promise<Body | undefined> {
        if (!archive || zoom < archive.source.minZoom || zoom > of) return undefined;
        const tx = x >> (of - zoom), ty = y >> (of - zoom), body = await archive.tiles.tile(zoom, tx, ty);
        // A copy for the worker to take: the bodies stay here.
        return body ? { key: `${name}/${zoom}/${tx}/${ty}`, z: zoom, x: tx, y: ty, body: body.slice(0), layer } : undefined;
    }

    /** The snow body that covers ground tile z/x/y: a tile that the archive lacks reads its nearest ancestor down to SNOW_COARSE. */
    private async snowBody(archive: Archive | null | undefined, z: number, x: number, y: number): Promise<Body | undefined> {
        for (let zoom = Math.min(z, archive?.source.maxZoom ?? -1); ; zoom--) {
            const body = await this.body('snow', archive, zoom, x, y, z, 'snow');
            if (body || zoom <= SNOW_COARSE) return body;
        }
    }

    /** Opens the archive of a colour quarter or the snow, from `opening` or from a new open; one that fails stays unopened. */
    private openLayer(layer: Optional, opening?: Promise<Source>): Promise<void> {
        const name = nameOf(layer), url = this.urls[name];
        this.opening.add(layer);
        return (opening ?? (url ? openSource(url, this.stop) : Promise.resolve(undefined))).then(source => {
            const why = source && unread(source, layer === SNOW ? 'snow' : 'colour');
            if (why) leftOut(name)(why);
            this.archives[layer] = source && !why ? { source, tiles: this.kept(source) } : null;
            this.failures.arrived(layer);
            if (this.archives[layer] && !this.stop.aborted) this.onAttribution?.();
        }, error => {
            leftOut(name)(error);
            this.failures.failed(layer);
        }).finally(() => this.opening.delete(layer));
    }

    /** The bodies of the tiles of an archive, counted in the requests, the bytes and the failures. */
    private kept(source: Source): Tiles<ArrayBuffer> {
        return decodedTiles(async (z, x, y, signal) => {
            try {
                const body = await source.get(z, x, y, AbortSignal.any([signal, this.stop]));
                this.requests++;
                this.bytes += body?.byteLength ?? 0;
                return body;
            } catch (error) {
                this.failed++;
                throw error;
            }
        }, body => body.buffer, this.caps.groundBodies * MiB, body => body.byteLength);
    }
}
