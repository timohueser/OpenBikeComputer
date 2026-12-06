import type { PlannerConfig } from '../../planner/config';
import { decodedTiles, openSource, requestSignal, type Source, type Tiles } from '../../planner/layers/archive';
import { releaseFetch } from '../../planner/release';
import { MiB, type Budget } from '../budget';
import type { GroundResult } from '../ground/pages';
import { rulesOf, type Rules } from '../rules/regions';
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
const OPTIONAL: Optional[] = [...QUARTERS, SNOW];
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
const opened = (url: string, layer: Body['layer']) => openSource(url).then(source => {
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
    requests = 0;
    bytes = 0;
    failed = 0;
    /** The open archives. */
    private readonly archives: Partial<Record<Layer | Optional, Archive>>;
    /** The colour quarters and the snow, open or opening; one that failed to open is not here, so that the next load opens it again. */
    private readonly opening = new Map<Optional, Promise<Archive | undefined>>();
    private readonly waiting = new Map<number, { worker: Worker; resolve: (data: GroundResult) => void; reject: (error: Error) => void }>();
    private next = 0;

    /** `caps` of the budget: the bodies kept per archive, so a new device or a page that comes back builds again without a request, and the decoded images of each worker. */
    private constructor(readonly rules: Rules, ground: Source, private readonly urls: Partial<Record<string, string>>, private readonly workers: Worker[], private readonly stop: AbortSignal, private readonly caps: Budget['caps']) {
        this.archives = { ground: { source: ground, tiles: this.kept(ground) } };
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
     * and the ground fail it: a colour quarter or the snow that does not open fails only the loads that
     * read it (`archive`). An abort of `stop` ends its requests and its workers. `caps` of the budget
     * size the bodies and the decoded images kept.
     */
    static async open(config: PlannerConfig, caps: Budget['caps'], stop = new AbortController().signal): Promise<GroundSource | undefined> {
        const urls = config.layers as Partial<Record<string, string>>;
        if (!config.trailview_rules || !urls[NAMES.ground]) return undefined;
        const opening = OPTIONAL.flatMap(layer => {
            const url = urls[nameOf(layer)];
            return url ? [[layer, openSource(url)] as const] : [];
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
                opened(urls[NAMES.ground]!, 'ground'),
                Promise.all(opening.map(([, open]) => open.catch(() => undefined))),
            ]);
            const ground = new GroundSource(rules, source, urls, workers, stop, caps);
            // A worker that cannot decode the ground fails it once, not every tile.
            await Promise.all(workers.map(worker => ground.post(worker)));
            await Promise.all(opening.map(([layer, open]) => ground.archive(layer, open).catch(() => undefined)));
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
        const credits = Object.values(this.archives).map(({ source }) => String(source.metadata.attribution ?? ''));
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
     * the date's band; null where it has no ground. A failed ground tile fails them; a failed tile or
     * open of another layer leaves that layer out, and the pages are not complete.
     */
    async pages(z: number, x: number, y: number, quarters: [number, number], date: GroundDate, world: number): Promise<GroundResult> {
        let complete = true;
        const optional = <T>(body: Promise<T>) => body.catch(() => void (complete = false));
        const at = (name: string, archive: Archive | undefined, zoom: number, layer: Body['layer']) =>
            this.body(name, archive, Math.min(zoom, archive?.source.maxZoom ?? -1), x, y, z, layer);
        // The first quarter gives the zooms of the colour.
        const [q1, ...two] = await Promise.all([QUARTERS[0], ...quarters.map(q => QUARTERS[q])].map(layer => optional(this.archive(layer))));
        const colour = q1?.source, zc = Math.min(z, colour?.maxZoom ?? -1);
        const coloured = colour !== undefined && zc >= colour.minZoom;
        const [ground, a, b, snow] = await Promise.all([
            at('ground', this.archives.ground, z, 'ground'),
            ...(coloured ? two.map((archive, k) => optional(at(QUARTERS[quarters[k]], archive, zc, 'colour'))) : [undefined, undefined]),
            optional(this.archive(SNOW).then(archive => this.snowBody(archive, z, x, y))),
        ]);
        const job: GroundJob = { z, x, y, ground, quarters: coloured ? [a, b] : undefined, snow, date, world, regionCount: this.rules.regions.length };
        const bodies = [ground, a, b, snow].flatMap(body => (body ? [body.body] : []));
        const built = await this.post(this.workers[this.next % WORKERS], job, bodies);
        return { pages: built.pages, complete: complete && built.complete };
    }

    /** The answer of a worker to a job, or without one to its first message: its cap and its decode probe. */
    private post(worker: Worker, job?: GroundJob, transfer: ArrayBuffer[] = []): Promise<GroundResult> {
        const id = this.next++;
        return new Promise((resolve, reject) => {
            this.waiting.set(id, { worker, resolve, reject });
            worker.postMessage(job ? { id, job } : { id, bytes: this.caps.groundDecode * MiB }, transfer);
        });
    }

    /** The body of the tile of an archive at a zoom that holds tile z/x/y of zoom `of`; undefined where the archive has none. */
    private async body(name: string, archive: Archive | undefined, zoom: number, x: number, y: number, of: number, layer: Body['layer']): Promise<Body | undefined> {
        if (!archive || zoom < archive.source.minZoom || zoom > of) return undefined;
        const tx = x >> (of - zoom), ty = y >> (of - zoom), body = await archive.tiles.tile(zoom, tx, ty);
        // A copy for the worker to take: the bodies stay here.
        return body ? { key: `${name}/${zoom}/${tx}/${ty}`, z: zoom, x: tx, y: ty, body: body.slice(0), layer } : undefined;
    }

    /** The snow body that covers ground tile z/x/y: a tile that the archive lacks reads its nearest ancestor down to SNOW_COARSE. */
    private async snowBody(archive: Archive | undefined, z: number, x: number, y: number): Promise<Body | undefined> {
        for (let zoom = Math.min(z, archive?.source.maxZoom ?? -1); ; zoom--) {
            const body = await this.body('snow', archive, zoom, x, y, z, 'snow');
            if (body || zoom <= SNOW_COARSE) return body;
        }
    }

    /**
     * The archive of a colour quarter or the snow, from `opening` or from a new open; undefined where
     * the release has none or TrailView does not read its format. An archive that does not open fails
     * the loads that wait for it, and the next load opens it again.
     */
    private archive(layer: Optional, opening?: Promise<Source>): Promise<Archive | undefined> {
        let archive = this.opening.get(layer);
        if (!archive) {
            const name = nameOf(layer), url = this.urls[name];
            const open = (opening ?? (url ? openSource(url) : Promise.resolve(undefined))).then(source => {
                if (!source) return undefined;
                const why = unread(source, layer === SNOW ? 'snow' : 'colour');
                if (why) return void leftOut(name)(why);
                return (this.archives[layer] = { source, tiles: this.kept(source) });
            });
            open.catch(error => {
                leftOut(name)(error);
                if (this.opening.get(layer) === open) this.opening.delete(layer);
            });
            this.opening.set(layer, (archive = open));
        }
        return archive;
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
