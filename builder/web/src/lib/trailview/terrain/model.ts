// The records of the cells about the eye on the device: built in plan workers from the
// cells' inputs, kept within the budget's `recordsMb`, in one texture of MODEL_ROW words per row that
// the stamp pass reads (model.wgsl). A cell has two blocks, each in whole rows of its own: its near block,
// which the lookup pages and its mesh read, and its far block, which the stroke pages draw (strokes.ts).
// Row 0 holds a table of the near blocks of the cells about the eye. One rank of blocks orders the rows
// (`fitting`). A cell builds in full where its near block can get rows or the mesh of a neighbour with rows
// reads its rim; any other cell of the rank builds its far block alone. A full build gives a cell's rim and,
// for the cells that the mesh wants, keeps the input of its mesh in its worker, which meshes it once the rims
// of its eight neighbours are here. With a cache key, built cells and meshes go to the device cache
// (device-cache.ts), which a cell reads before it collects its inputs. A worker's answer asks for the next
// cells at once, also between frames.
import { stopped } from '../stream/terrain';
import { CAPS, DeviceCache } from './device-cache';
import { bridge, planWorker } from '../plan/bridge';
import { cellInputs, type CellInputs, type StoredTiles } from '../plan/inputs';
import { BUDGETS, MiB, type Budget } from '../budget';
import { feature_tiles, wanted } from '../plan/pkg/obc_ground_plan_bridge.js';
import type { CellBuilt, Failed, FarBuilt, Meshed, Missing, PlanRequest } from '../plan/plan-worker';
import { cellOf, distances, FINEST, key, nodeOf, type Node } from './lod';
import type { FeatureTiles } from './stamps';
import { strokesOf, type CellStrokes } from './strokes';

/** Words per row of the texture: MODEL_ROW of records.wgsl. */
export const MODEL_ROW = 4096;
/** The level of the nodes that are cells: zoom 16, NEAR of bins.ts. */
export const CELL_LEVEL = 16;
/** The table's first word, as M_TABLE of model.wgsl, and its cells per side about the eye. */
const TABLE_MAGIC = 0x4f42540a;
const TABLE = 48;
/**
 * The rows that a near block not built yet counts: free for it, after the blocks before it in the rank.
 * A larger block (`large`), and a block that is tried with fewer free rows, can find no rows.
 */
export const RESERVE_ROWS = 384;
/** The rows that a far block not built yet counts, as RESERVE_ROWS: more than any far block measured. */
export const FAR_RESERVE_ROWS = 20;
/** The growing waits before a cell whose inputs failed is asked for again: a short outage passes, then the cell fails. */
const RETRY_MS = [1000, 3000, 9000];
/**
 * After a cell fails its last try, a failure within this time fails its cell at once, and keeps the records down
 * longer: a lasting outage, or a tile broken for good, ends a load after one series of tries, not one per cell.
 */
const DOWN_MS = 60_000;

type Ranked = { node: Node; distance: number };
/** A cell's blocks: the near block, which the lookup pages and the mesh read, and the far block, which the stroke pages draw. */
type Kind = 'near' | 'far';
const KINDS: Kind[] = ['near', 'far'];
const RESERVE: Record<Kind, number> = { near: RESERVE_ROWS, far: FAR_RESERVE_ROWS };

/**
 * Where a page takes its ways from: none, a lookup of its cell's near block (model.wgsl), or the strokes of its cell's
 * far block (strokes.wgsl), whose first word in the texture is `far`.
 */
export type Source = { kind: 'none' } | { kind: 'lookup' } | { kind: 'strokes'; far: number; strokes: CellStrokes };
const NONE: Source = { kind: 'none' }, LOOKUP: Source = { kind: 'lookup' };

const rowsOf = (words: Uint32Array) => Math.ceil(words.length / MODEL_ROW);

/**
 * A block of known size: placed at row `first`, or over, without rows. An over block holds its `words` while a block
 * before it in the rank, on its way, decides whether it fits; without them, it builds again once the rank gives it rows.
 */
type Block = { rows: number; first?: number; words?: Uint32Array };
const placed = (block: Block | undefined): block is Block & { first: number } => block?.first !== undefined;
/** Whether a block is not here: not built, or over without its words. */
const missing = (block: Block | undefined) => !block || (block.first === undefined && !block.words);

type Cell = {
    node: Node;
    distance: number;
    /** 'asked' until a build answers. A built cell holds the blocks of its builds: a full build gives both, a far build the far block. */
    state: 'asked' | 'built' | 'empty' | 'failed';
    near?: Block;
    far?: Block;
    /** The build on its way, whether it is full, and whether it keeps the cell's mesh input. A cell keeps its blocks while it builds again. */
    job?: number;
    full?: boolean;
    keep?: boolean;
    rim?: Uint32Array;
    /** The strokes of its placed far block, none for an empty one. */
    strokes?: CellStrokes;
    /** The worker that keeps the cell's mesh input, and the request of the mesh on its way. */
    worker?: number;
    mesh?: 'asked' | 'done';
    meshJob?: number;
    /** A kept input was lost: the mesh still comes, but the cell's pages no longer wait for it. */
    lost?: boolean;
    /** The labels of its near block that are junctions with a stop arm (mouthLabels). */
    mouths?: Set<number>;
    /** The mesh asked for lacks the rim of a failed neighbour: it differs from a built one, so it is not cached. */
    partial?: string[];
    /** A partial mesh stays on screen while the worker builds its replacement. */
    shown?: boolean;
    /** The crate refused its far block, which is empty: the cell builds in full, and its pages look its near block up. */
    farFailed?: boolean;
    /** A failed full build leaves the far block in place until its input recovers. */
    fullFailed?: boolean;
    /** The failed fetches of its inputs since it last built, and whether it waits out RETRY_MS before it is asked again. */
    tries?: number;
    waiting?: boolean;
    /** After the last try, only a shared answer for the failed feature tile can reopen this cell. */
    recovered?: () => boolean;
};

class FeatureFailure {
    constructor(readonly recovered: () => boolean) {}
}

export interface RecordsStats {
    /** Cells with a placed block, and the bytes of their blocks on the device. */
    cells: number;
    bytes: number;
    /** Metres from the eye to the farthest cell with a block, and to the farthest wanted cell. */
    radius: number;
    wanted: number;
    building: number;
    /** The median full build of a cell in a worker, and of a mesh, in ms. */
    build: number;
    mesh: number;
    /** The cells read from the device cache, and the bytes that it holds. */
    hits: number;
    cacheBytes: number;
    restarts: number;
    /** The largest heap of a worker, in bytes. */
    heap: number;
    /** The cells whose build failed or whose far block the crate refused. */
    failed: number;
    /**
     * The full builds and the far builds that the workers answered; the near blocks of mesh cells whose rim no mesh reads,
     * and the far blocks of ranked cells, that found no rows; each arrival of a near block over RESERVE_ROWS and of a far
     * block over FAR_RESERVE_ROWS, from a worker or the cache and again for each build of the same cell: a build for such
     * a block can end without rows.
     */
    builds: number;
    farBuilds: number;
    refused: number;
    farRefused: number;
    large: number;
    farLarge: number;
    error?: string;
}

/** Row ranges [first, count], sorted, with touching ranges joined. */
const merged = (ranges: [number, number][]) => [...ranges].sort((a, b) => a[0] - b[0]).reduce<[number, number][]>((out, range) => {
    const last = out[out.length - 1];
    if (last && last[0] + last[1] === range[0]) last[1] += range[1];
    else out.push([...range]);
    return out;
}, []);

/** A cell's mesh (`mesh/mod.rs` of obc-ground-plan gives the bytes) and the first word of its near block in the texture. */
export interface CellMeshBytes { node: Node; bytes: ArrayBuffer; block: number; mouths: Set<number> }

/** As LABEL, the junction owner, the junction record (JR, JR_ARM) and ARM_STOP of the crate's `faces::records`. */
const LABEL_WORDS = 12, OWNER_JUNCTION = 2, JR = 3, JR_ARM = 3, ARM_STOP = 1 << 17;

/** The labels of a records block that are junctions with a stop arm: their faces draw with the mouth's look (plan/pieces.ts). */
export function mouthLabels(words: Uint32Array): Set<number> {
    const out = new Set<number>(), first = words[5];
    for (let id = 0; id < words[2]; id++) {
        const l = first + id * LABEL_WORDS;
        if (((words[l] >>> 8) & 0xff) !== OWNER_JUNCTION) continue;
        const jr = words[words[12] + words[l + 1]];
        for (let k = 0; k < (words[jr + 2] & 0xff); k++) if (words[jr + JR + JR_ARM * k] & ARM_STOP) out.add(id);
    }
    return out;
}

const around = ({ x, y }: Node): Node[] => [-1, 0, 1].flatMap(dy => [-1, 0, 1].flatMap(dx => (dx || dy ? [{ level: CELL_LEVEL, x: x + dx, y: y + dy }] : [])));

/**
 * A plan worker, its jobs by id, the build among them, its heap after its last build, the feature tiles that it parsed
 * (as column/row), and per job on its way the tiles whose body it carries: a tile counts as parsed once that job
 * answers with its build.
 */
interface Slot { worker: Worker; ready: boolean; jobs: Map<number, string>; build?: number; heap: number; tiles: Set<string>; carried: Map<number, string[]> }

/** A build asked for: it waits for its inputs, then for a free worker. */
interface Job { id: number; name: string; cell: Cell; inputs?: CellInputs }
/** A cell to build, in full or its far block alone. */
type Ask = Ranked & { full: boolean };
/** A placed block that can leave for the block of a target entry. */
type Leaving = { cell: Cell; kind: Kind; first: number; rows: number };

export class Records {
    private cells = new Map<string, Cell>();
    /**
     * The rows of the texture, from the budget's MiB: the nearest cells hold them, and a town shrinks how far they reach.
     * Free row ranges [first, count]; row 0 is the table.
     */
    readonly rows: number;
    private free: [number, number][];
    private uploads: { first: number; words: Uint32Array<ArrayBuffer> }[] = [];
    /** The cells whose blocks arrived or left since the last `takeChanged`. */
    private changed: Node[] = [];
    /**
     * The cells that want rows, nearest first, with their own metres from the eye. Each has a far entry; a mesh cell also
     * has a near entry, `guarded` for the mesh cells among the eye's cell and its eight neighbours.
     */
    private rank = new Map<string, Ranked>();
    private guarded = new Set<string>();
    /** The entries that get rows, and those that can still get rows once the blocks before them on their way are known. */
    private target: Record<Kind, Set<string>> = { near: new Set(), far: new Set() };
    private open: Record<Kind, Set<string>> = { near: new Set(), far: new Set() };
    private meshWanted = new Set<string>();
    private origin: [number, number] = [-1, -1];
    private tableDirty = true;
    private pool: Slot[] = [];
    /** The builds not posted yet, in the order of their asks. */
    private asked: Job[] = [];
    private module?: WebAssembly.Module;
    private words = 0;
    private next = 0;
    private times: number[] = [];
    private meshTimes: number[] = [];
    private restarts = 0;
    private builds = 0;
    private farBuilds = 0;
    private refused: Record<Kind, number> = { near: 0, far: 0 };
    private large: Record<Kind, number> = { near: 0, far: 0 };
    private error?: string;
    private wantedM = 0;
    private heap = 0;
    private cache?: Promise<DeviceCache | undefined>;
    /** The cache once open, for the stats. */
    private opened?: DeviceCache;
    private hits = 0;
    /** The arguments of the last `update`, which every answer of a worker asks again with. */
    private last?: Parameters<Records['update']>;
    /** Until this time a failed fetch fails its cell at once (DOWN_MS). */
    private down = 0;

    /**
     * `meshed` takes each cell's mesh as it arrives, `unmeshed` each cell whose mesh leaves. `cache` names the
     * data of the tiles and the version of the plan worker's input preparation (`virtual:plan-version`): without
     * it, nothing is cached. `budget` gives the plan workers and the heap past which a worker starts again.
     */
    constructor(private readonly features: FeatureTiles | undefined, private readonly stored: StoredTiles, private readonly onChange: () => void, private readonly stop: AbortSignal,
        private readonly meshed: (mesh: CellMeshBytes) => void = () => {}, private readonly unmeshed: (node: Node) => void = () => {}, private readonly cacheKey?: { release: string; version: string },
        private readonly budget: Budget = BUDGETS.desktop) {
        this.rows = (budget.recordsMb * MiB) / (MODEL_ROW * 4);
        this.free = [[1, this.rows - 1]];
        stop.addEventListener('abort', () => this.pool.forEach(({ worker }) => worker.terminate()));
        if (!features) {
            this.error = 'the release has no feature tiles';
            return;
        }
        if (features.loaded) {
            const loaded = features.loaded;
            this.features = (z, x, y) => features(z, x, y).catch(error => {
                if (stopped(error)) throw error;
                throw new FeatureFailure(() => loaded(z, x, y));
            });
        }
        void this.load();
    }

    private async load(): Promise<void> {
        try {
            const { module, vocabulary, digest } = await bridge();
            if (this.cacheKey) {
                const { release, version } = this.cacheKey;
                this.cache = DeviceCache.open('cells', release, `${digest}/${version}`, CAPS.cells).then(cache => (this.opened = cache), error => {
                    console.warn(`The ground plan's device cache did not open: ${error}`);
                    return undefined;
                });
            }
            this.words = vocabulary.words.wanted;
            this.module = module;
            for (let k = 0; k < this.budget.planWorkers; k++) this.spawn(k);
        } catch (error) {
            this.error = `the records bridge did not start: ${error instanceof Error ? error.message : error}`;
            this.onChange();
        }
    }

    private spawn(k: number): void {
        if (this.stop.aborted) return;
        const worker = planWorker();
        this.pool[k] = { worker, ready: false, jobs: new Map(), heap: 0, tiles: new Set(), carried: new Map() };
        worker.onmessage = ({ data }: MessageEvent<{ type: 'ready'; error?: string } | CellBuilt | FarBuilt | Meshed | Missing | Failed>) => this.receive(k, worker, data);
        worker.onerror = event => {
            if (worker !== this.pool[k].worker) return;
            this.error = `a records worker failed: ${event.message}`;
            this.pool[k].ready = false;
            this.onChange();
        };
        worker.postMessage({ type: 'start', module: this.module! } satisfies PlanRequest);
    }

    /** Ends worker k and starts another: its builds go back to not asked, its kept mesh inputs are gone. */
    private restart(k: number): void {
        const old = this.pool[k];
        old.worker.terminate();
        this.restarts++;
        for (const name of old.jobs.values()) {
            const cell = this.cells.get(name);
            if (cell?.state === 'asked') this.cells.delete(name);
            else if (cell) {
                cell.job = undefined;
                if (cell.mesh === 'asked') cell.mesh = undefined;
            }
        }
        for (const cell of this.cells.values()) {
            if (cell.worker !== k) continue;
            cell.worker = undefined;
            cell.lost = true;
        }
        this.spawn(k);
    }

    /**
     * Ends worker k once its heap is full, no build waits, it is idle, and it keeps no input of a mesh still to ask:
     * WASM memory never shrinks, and a restart that drops a kept input makes the cell build again.
     */
    private recycle(k: number): void {
        const slot = this.pool[k];
        if (slot.heap > this.budget.caps.planHeap * MiB && !slot.jobs.size && !this.asked.length && ![...this.cells.values()].some(cell => cell.worker === k)) this.restart(k);
    }

    private receive(k: number, worker: Worker, data: { type: 'ready'; error?: string } | CellBuilt | FarBuilt | Meshed | Missing | Failed): void {
        const slot = this.pool[k];
        if (worker !== slot.worker) return;
        if ('type' in data) {
            if (data.error) this.error = `the records worker did not start: ${data.error}`;
            else slot.ready = true;
            return this.answered();
        }
        const carried = slot.carried.get(data.id) ?? [];
        slot.carried.delete(data.id);
        if ('missing' in data) {
            for (let i = 0; i < data.missing.length; i += 2) slot.tiles.delete(`${data.missing[i]}/${data.missing[i + 1]}`);
            const name = slot.jobs.get(data.id) ?? '', cell = this.cells.get(name);
            // The job goes again with every body, so it cannot miss twice. The job of a cell that left the rank ends.
            if (cell?.job === data.id && this.rank.has(name)) void this.resend(k, data.id, cell);
            else {
                if (cell?.job === data.id) cell.job = undefined;
                slot.jobs.delete(data.id);
                slot.build = undefined;
                this.answered();
            }
            return;
        }
        if (slot.build === data.id) slot.build = undefined;
        if ('far' in data) carried.forEach(tile => slot.tiles.add(tile));
        const name = slot.jobs.get(data.id);
        slot.jobs.delete(data.id);
        const cell = name === undefined ? undefined : this.cells.get(name);
        if (!data.ok) {
            console.warn(`Ground plan cell ${name}: ${data.error}`);
            if (cell?.job === data.id && !cell.full) {
                // A far build that fails gives an empty far block: the cell's pages look its near block up, where it has one.
                cell.farFailed = true;
                this.built(cell, new Uint32Array(0));
            } else if (cell?.job === data.id) this.fail(cell);
            else if (cell?.mesh === 'asked' && cell.meshJob === data.id) {
                cell.mesh = 'done';
                cell.worker = undefined;
            }
            if (data.trapped) this.restart(k);
        } else if ('far' in data) {
            this.heap = Math.max(this.heap, data.heap);
            slot.heap = data.heap;
            if (cell?.job === data.id) {
                const far = 'error' in data.far ? new Uint32Array(0) : data.far;
                cell.farFailed = 'error' in data.far;
                if ('error' in data.far) console.warn(`Ground plan cell ${name}: far block: ${data.far.error}`);
                if ('words' in data) {
                    this.times = [...this.times.slice(-31), data.ms];
                    this.builds++;
                    this.keep(cell, 'cell', [data.words, data.rim, far]);
                    if (cell.keep && this.meshWanted.has(name!)) cell.worker = k;
                    else if (cell.keep) worker.postMessage({ type: 'drop', cell: cell.node } satisfies PlanRequest);
                    this.built(cell, far, { words: data.words, rim: data.rim });
                } else {
                    this.farBuilds++;
                    this.keep(cell, 'far', [far]);
                    this.built(cell, far);
                }
            }
        } else if (cell?.mesh === 'asked' && cell.meshJob === data.id) {
            cell.worker = undefined;
            if ('gone' in data) Object.assign(cell, { mesh: undefined, lost: true });
            else {
                if (!cell.partial) this.keep(cell, 'mesh', [new Uint32Array(data.mesh)]);
                cell.mesh = undefined;
                this.meshTimes = [...this.meshTimes.slice(-31), data.ms];
                this.mesh(cell, data.mesh);
            }
        }
        this.answered();
    }

    /** After an answer of a worker or the cache: the next cells are asked for at once, and the next frame draws what came. */
    private answered(): void {
        if (this.last && !this.stop.aborted) this.update(...this.last);
        this.onChange();
    }

    /**
     * Takes a cell's blocks, from its worker or the cache: its far block and, from a full build, its near block and rim.
     * A placed block stays: the cell built again for its mesh, or its far block arrives again.
     */
    private built(cell: Cell, far: Uint32Array, near?: { words: Uint32Array; rim: Uint32Array }): void {
        cell.job = undefined;
        cell.tries = undefined;
        if (cell.state === 'asked') cell.state = 'built';
        if (near) {
            cell.rim = near.rim;
            this.take(cell, 'near', near.words);
        }
        this.take(cell, 'far', far);
        this.decide();
    }

    private take(cell: Cell, kind: Kind, words: Uint32Array): void {
        if (placed(cell[kind])) return;
        const rows = rowsOf(words);
        if (rows > RESERVE[kind]) this.large[kind]++;
        cell[kind] = { rows, words };
    }

    /**
     * The entries whose blocks fit the rows, in three tiers: the guarded near entries, the far entry of each cell of the
     * rank, then the near entries of the other mesh cells. Each tier walks nearest first up to its first block that does
     * not fit, so no block is refused while a farther block of its tier gets rows, and the next tier takes the rows left.
     * A known block takes its rows. A block not built yet needs its kind's reserve, which it takes
     * from the blocks after it if `sure`. Where the reserve does not fit, the rows fill one block at a time: a block is
     * tried while the mean of the known blocks of its kind fits and, if `sure`, only once each block before it is known,
     * with no block after it. A block larger than the texture takes no part.
     */
    private fitting(sure: boolean): Record<Kind, Set<string>> {
        const out = { near: new Set<string>(), far: new Set<string>() }, known = { near: 0, far: 0 }, count = { near: 0, far: 0 };
        // A cell whose far block the crate refused ranks its near block in the far block's place.
        const names = [...this.rank.keys()], refused = (name: string) => this.cells.get(name)?.farFailed === true;
        const tiers: [Kind, string][][] = [
            names.filter(name => this.guarded.has(name)).map(name => ['near', name]),
            names.flatMap((name): [Kind, string][] => (!refused(name) ? [['far', name]] : this.guarded.has(name) ? [] : [['near', name]])),
            names.filter(name => this.meshWanted.has(name) && !this.guarded.has(name) && !refused(name)).map(name => ['near', name]),
        ];
        let left = this.rows - 1, coming = 0;
        for (const tier of tiers) for (const [kind, name] of tier) {
            const cell = this.cells.get(name);
            if (cell?.state === 'empty' || cell?.state === 'failed' || (kind === 'near' && cell?.fullFailed)) continue;
            const rows = cell?.[kind]?.rows;
            // With `sure`, a block that misses only for the reserves of the blocks on their way ends the walk: a later
            // tier must not take rows that those blocks get.
            if (rows !== undefined) {
                if (rows > this.rows - 1) continue;
                if (rows > left) {
                    if (sure && coming) return out;
                    break;
                }
                left -= rows;
                known[kind] += rows;
                count[kind]++;
            } else if (RESERVE[kind] <= left) {
                if (sure) left -= RESERVE[kind];
                coming++;
            } else if ((sure && coming) || !count[kind] || left < known[kind] / count[kind]) {
                if (sure && coming) return out;
                break;
            }
            else if (sure) {
                out[kind].add(name);
                return out;
            }
            out[kind].add(name);
        }
        return out;
    }

    /**
     * Makes the target: the entries that get rows also if each block on its way takes its reserve. An over block with its
     * words takes its rows when its entry is in the target. It waits while its entry is `open`: in the target if the
     * blocks before it on their way are small. Else its words go: the cell keeps the block's size.
     */
    private decide(): void {
        this.target = this.fitting(true);
        this.open = this.fitting(false);
        for (const [name, cell] of this.cells) for (const kind of KINDS) {
            const words = cell[kind]?.words;
            if (!words) continue;
            if (this.target[kind].has(name)) this.place(cell, kind, words);
            else if (!this.open[kind].has(name)) this.refuse(name, cell, kind);
        }
    }

    /** Lets the words of an over block go; those of a near block with the kept input of its mesh. */
    private refuse(name: string, cell: Cell, kind: Kind): void {
        const ranked = kind === 'far' ? this.rank.has(name) : this.meshWanted.has(name) && !around(cell.node).some(other => this.reads(key(other)));
        if (ranked) this.refused[kind]++;
        cell[kind] = { rows: cell[kind]!.rows };
        if (kind === 'near') this.unmesh(cell);
    }

    /** Whether a cell's mesh reads the rims of its neighbours: the mesh wants it, and its near block has rows or its build gets them. */
    private reads(name: string): boolean {
        return this.meshWanted.has(name) && (placed(this.cells.get(name)?.near) || (this.target.near.has(name) && this.coming(name, 'near')));
    }

    /** Draws a cell's mesh while the cell has its near block and the mesh wants it. */
    private mesh(cell: Cell, bytes: ArrayBuffer): void {
        if (!placed(cell.near) || !this.meshWanted.has(key(cell.node))) return;
        cell.mesh = 'done';
        cell.shown = true;
        this.meshed({ node: cell.node, bytes, block: cell.near.first * MODEL_ROW, mouths: cell.mouths ?? new Set() });
    }

    /** Writes a cell's entry to the device cache, off the critical path. */
    private keep(cell: Cell, part: 'cell' | 'far' | 'mesh', parts: Uint32Array[]): void {
        void this.cache?.then(cache => cache?.write(`${cell.node.x}/${cell.node.y}/${part}`, parts)).catch(error => console.warn(`The ground plan's device cache did not keep ${key(cell.node)}: ${error}`));
    }

    /**
     * A cell from the device cache. For a full build its blocks and rim, and its mesh when `mesh` and the cache holds it;
     * undefined without the cell's entry, or with an entry that lacks its far block. For a far build its far block, from
     * its own entry or from the cell's.
     */
    private async cached(node: Node, full: boolean, mesh: boolean): Promise<{ far: Uint32Array; near?: { words: Uint32Array; rim: Uint32Array }; mesh?: ArrayBuffer } | undefined> {
        const cache = await this.cache;
        if (!cache) return undefined;
        const read = (part: string) => cache.read(`${node.x}/${node.y}/${part}`);
        try {
            if (!full) {
                const far = (await read('far'))?.[0] ?? (await read('cell'))?.[2];
                return far && { far };
            }
            const [cell, meshed] = await Promise.all([read('cell'), mesh ? read('mesh') : undefined]);
            if (!cell || cell.length < 3) return undefined;
            return { far: cell[2], near: { words: cell[0], rim: cell[1] }, mesh: meshed?.[0].buffer as ArrayBuffer | undefined };
        } catch {
            return undefined;
        }
    }

    /**
     * The placed blocks that leave for the block of a target entry, in order: those past the rank, then those past the
     * target, each farthest first, and of two as far the near block first. An empty block holds no rows and stays.
     */
    private leaving(): Leaving[] {
        const out: (Leaving & { ranked: boolean })[] = [];
        for (const [name, cell] of this.cells) for (const kind of KINDS) {
            const block = cell[kind];
            if (placed(block) && block.rows && !this.target[kind].has(name)) out.push({ cell, kind, first: block.first, rows: block.rows, ranked: kind === 'far' ? this.rank.has(name) : this.meshWanted.has(name) });
        }
        return out.sort((a, b) => Number(a.ranked) - Number(b.ranked) || b.cell.distance - a.cell.distance || Number(a.kind === 'far') - Number(b.kind === 'far'));
    }

    /** Whether a run of `rows` free rows exists once the `leaving` blocks go. */
    private room(rows: number, leaving: Leaving[]): boolean {
        return merged([...this.free, ...leaving.map(({ first, rows }): [number, number] => [first, rows])]).some(([, count]) => count >= rows);
    }

    /**
     * Puts the words of an over block of a target entry into free rows; the `leaving` blocks go, in order, until they fit.
     * The target's blocks fit by their count of rows; where the free rows make no run of its size, the words go.
     */
    private place(cell: Cell, kind: Kind, words: Uint32Array): void {
        const rows = rowsOf(words), leaving = rows ? this.leaving() : [];
        if (rows && !this.room(rows, leaving)) return this.refuse(key(cell.node), cell, kind);
        let first = rows ? this.allocate(rows, kind) : 0;
        while (first === undefined) {
            const { cell: other, kind: its } = leaving.shift()!;
            this.evict(other, its);
            first = this.allocate(rows, kind);
        }
        cell[kind] = { rows, first };
        if (kind === 'near') {
            cell.mouths = mouthLabels(words);
            this.tableDirty = true;
        } else cell.strokes = words.length ? strokesOf(words) : undefined;
        const padded = new Uint32Array(rows * MODEL_ROW);
        padded.set(words);
        if (rows) this.uploads.push({ first, words: padded });
        this.changed.push(cell.node);
    }

    /**
     * Takes a run of free rows: a near block's from the first rows, a far block's from the last, so that the small far
     * blocks gather at the end and leave the near blocks' long runs whole.
     */
    private allocate(rows: number, kind: Kind): number | undefined {
        const fits = this.free.flatMap(([, count], k) => (count >= rows ? [k] : []));
        const k = (kind === 'near' ? fits[0] : fits.at(-1)) ?? -1;
        if (k < 0) return undefined;
        const [first, count] = this.free[k];
        if (count === rows) this.free.splice(k, 1);
        else this.free[k] = kind === 'near' ? [first + rows, count - rows] : [first, count - rows];
        return kind === 'near' ? first : first + count - rows;
    }

    /** Takes a placed block off its rows: the cell keeps the block's size, and a near block takes the cell's mesh with it. */
    private evict(cell: Cell, kind: Kind): void {
        const block = cell[kind];
        if (!placed(block)) return;
        if (block.rows) this.free = merged([...this.free, [block.first, block.rows]]);
        cell[kind] = { rows: block.rows };
        this.changed.push(cell.node);
        if (kind === 'far') cell.strokes = undefined;
        else {
            this.tableDirty = true;
            this.unmesh(cell);
        }
    }

    /** Takes a cell's mesh off, and frees its kept input. */
    private unmesh(cell: Cell): void {
        if (cell.shown) this.unmeshed(cell.node);
        if (cell.mesh === 'done') cell.recovered = undefined;
        cell.shown = false;
        cell.partial = undefined;
        if (cell.worker !== undefined && cell.mesh !== 'asked') this.pool[cell.worker]?.worker.postMessage({ type: 'drop', cell: cell.node } satisfies PlanRequest);
        cell.mesh = undefined;
        cell.worker = undefined;
    }

    /**
     * Takes the cells under the frame's wanted near pages and the cells of `mesh`, which get their meshes, each with
     * its metres from the eye; `near` gives those of a neighbour of a mesh cell, which wants rows as they do; `eye` is
     * the cell that holds the eye. The workers build the next blocks of the target and, for each mesh cell that has
     * rows or gets them, its neighbours for their rims. The full builds come first, in one near-first order, each
     * neighbour as near as its mesh cell and, of two as near, the nearer cell first: so the eye's cell comes first, then
     * its eight neighbours. The far builds follow, nearest first. With `meshLater` (the meshes do not draw) the
     * neighbours build only after the whole target.
     */
    update(cells: Ranked[], mesh: Ranked[] = [], meshLater = false, near: (node: Node) => number = () => Infinity, eye?: Node): void {
        this.last = [cells, mesh, meshLater, near, eye];
        const meshNames = new Set(mesh.map(({ node }) => key(node)));
        for (const name of this.meshWanted) {
            const cell = this.cells.get(name);
            if (cell && !meshNames.has(name)) this.unmesh(cell);
        }
        this.meshWanted = meshNames;
        this.guarded = new Set(eye ? [eye, ...around(eye)].map(key).filter(name => meshNames.has(name)) : []);
        const ranked = new Map([...cells, ...mesh].map(entry => [key(entry.node), entry]));
        for (const { node } of mesh) for (const other of around(node)) if (!ranked.has(key(other))) ranked.set(key(other), { node: other, distance: near(other) });
        this.rank = new Map([...ranked].sort(([a, ca], [b, cb]) => ca.distance - cb.distance || (a < b ? -1 : 1)));
        // A build not posted yet whose cell left the rank is not built.
        this.asked = this.asked.filter(({ name, cell }) => {
            if (this.rank.has(name)) return true;
            cell.job = undefined;
            return false;
        });
        for (const [name, cell] of this.cells) {
            const own = this.rank.get(name);
            if (own) {
                cell.distance = own.distance;
                if (cell.recovered?.()) {
                    cell.recovered = undefined;
                    if (cell.state === 'failed') cell.state = 'asked';
                    cell.fullFailed = false;
                    cell.mesh = undefined;
                }
                if (cell.mesh === 'done' && cell.shown && cell.partial?.some(name => this.cells.get(name)?.rim)) {
                    cell.mesh = undefined;
                    cell.partial = undefined;
                }
            }
            // A cell past the rank keeps its blocks until target entries take their rows, and its posted build until it
            // answers: the answer drops the mesh input that the worker kept for it.
            else if (!placed(cell.near) && !placed(cell.far) && cell.job === undefined) {
                this.unmesh(cell);
                this.cells.delete(name);
            }
        }
        // The eye moves on while builds wait: the cell that it stands in now goes first.
        const under = eye ? this.asked.findIndex(({ name }) => name === key(eye)) : -1;
        if (under > 0) this.asked.unshift(...this.asked.splice(under, 1));
        this.wantedM = cells.length ? cells[cells.length - 1].distance : 0;
        this.decide();
        // A cell is asked for while no build of it is on its way or waits out a failure.
        const idle = (cell: Cell | undefined) => !cell || (cell.state !== 'empty' && cell.state !== 'failed' && cell.job === undefined && !cell.waiting);
        // A target block is asked for when it is not built, or when it lost its rows and they are free again.
        const leaving = this.leaving();
        const lacks = (name: string, kind: Kind) => {
            const cell = this.cells.get(name), block = cell?.[kind];
            return this.target[kind].has(name) && idle(cell) && missing(block) && (!block || this.room(block.rows, leaving));
        };
        // A cell builds in full where its near block is wanted, not here and has room, or a mesh reads its rim.
        const full = (node: Node) => {
            const name = key(node), cell = this.cells.get(name), near = cell?.near;
            if (cell?.fullFailed) return false;
            return (this.open.near.has(name) && missing(near) && (!near || this.room(near.rows, leaving))) || (!cell?.rim && around(node).some(other => this.reads(key(other))));
        };
        // A mesh cell built without its input builds again first.
        const again = mesh.filter(({ node }) => {
            const cell = this.cells.get(key(node));
            return placed(cell?.near) && cell.job === undefined && cell.worker === undefined && cell.mesh === undefined && !cell.waiting;
        }).map(entry => ({ ...entry, full: true }));
        const rows = [...this.rank].flatMap(([name, entry]) => (lacks(name, 'near') || lacks(name, 'far') ? [{ ...entry, full: full(entry.node) }] : []));
        const rims = mesh.filter(({ node }) => this.reads(key(node))).flatMap(({ node, distance }) => around(node).filter(other => {
            const cell = this.cells.get(key(other));
            return idle(cell) && !cell?.rim && !cell?.fullFailed;
        }).map(other => ({ node: other, distance, full: true })));
        const own = (node: Node) => this.rank.get(key(node))?.distance ?? Infinity;
        const nearest = (list: Ask[]) => list.sort((a, b) => a.distance - b.distance || own(a.node) - own(b.node));
        const order = meshLater ? [...nearest(rows), ...again, ...nearest(rims)] : [...again, ...nearest([...rims, ...rows.filter(ask => ask.full)]), ...nearest(rows.filter(ask => !ask.full))];
        const asked = new Set<string>();
        for (const { node, distance, full } of order) {
            if (asked.has(key(node))) continue;
            asked.add(key(node));
            if (!this.ask(node, distance, full)) break;
        }
        // A mesh goes to its worker before the next build.
        for (const name of meshNames) this.meshIfReady(name);
        this.dispatch();
        this.pool.forEach((_, k) => this.recycle(k));
    }

    /**
     * Asks for a cell's build, in full with its mesh input kept when the mesh wants it, or its far block alone; false when
     * `planAsks` builds run or wait. The cell comes from the device cache, or its build waits for its inputs and then for
     * a free worker.
     */
    private ask(node: Node, distance: number, full: boolean): boolean {
        if (!this.module || this.asked.length + this.pool.filter(slot => slot.build !== undefined).length >= this.budget.planAsks) return false;
        const name = key(node), id = this.next++, keep = full && this.meshWanted.has(name);
        // A built cell keeps its blocks and its rim while it builds again; a cell whose inputs failed keeps its tries.
        const cell: Cell = this.cells.get(name) ?? { node, distance: this.rank.get(name)?.distance ?? distance, state: 'asked' };
        Object.assign(cell, { job: id, full, keep });
        this.cells.set(name, cell);
        const job: Job = { id, name, cell };
        this.asked.push(job);
        const leave = () => this.asked.includes(job) && this.asked.splice(this.asked.indexOf(job), 1).length > 0;
        void (async () => {
            try {
                const hit = await this.cached(node, full, keep);
                if (!this.asked.includes(job)) return;
                if (hit) {
                    this.hits++;
                    this.built(cell, hit.far, hit.near);
                    if (hit.mesh) this.mesh(cell, hit.mesh);
                    // A placed near block whose mesh the cache lacks builds again for the mesh's input; a block without rows has no mesh.
                    const done = hit.mesh || !keep || !placed(cell.near);
                    if (done) leave();
                    else cell.job = id;
                    this.answered();
                    if (done) return;
                }
                // A feature tile that every worker parsed goes by name.
                const inputs = await cellInputs(node, { feature_tiles, wanted, words: this.words }, this.features!, this.stored, (column, row) => this.pool.every(slot => slot.tiles.has(`${column}/${row}`)));
                if (!this.asked.includes(job)) return;
                if (inputs === 'empty') {
                    leave();
                    return this.empty(cell);
                }
                job.inputs = inputs;
                this.dispatch();
            } catch (error) {
                if (leave()) this.lose(cell, error);
            }
        })();
        return true;
    }

    /**
     * Posts the builds whose inputs are here to the free workers, in the order of their asks: a worker stays free for
     * each earlier build whose inputs are on their way. So the eye's cell is the first build of its worker.
     */
    private dispatch(): void {
        const free = this.pool.flatMap((slot, k) => (slot.ready && slot.build === undefined ? [k] : []));
        for (let at = this.asked.findIndex(job => job.inputs); at >= 0 && at < free.length; at = this.asked.findIndex(job => job.inputs)) {
            const [job] = this.asked.splice(at, 1);
            this.post(free.shift()!, job.id, job.cell, job.inputs!);
        }
    }

    /** Posts a build to worker k: a feature tile that the worker parsed goes by name, unless `bodies`. */
    private post(k: number, id: number, cell: Cell, inputs: CellInputs, bodies = false): void {
        const slot = this.pool[k];
        const tiles = inputs.tiles.map(({ column, row, body }) => (!bodies && slot.tiles.has(`${column}/${row}`) ? { column, row } : { column, row, body }));
        slot.jobs.set(id, key(cell.node));
        slot.build = id;
        const request: PlanRequest = cell.full ? { type: 'cell', id, cell: cell.node, ...inputs, tiles, mesh: !!cell.keep } : { type: 'far', id, cell: cell.node, ...inputs, tiles };
        slot.worker.postMessage(request, tiles.flatMap(({ body }) => (body ? [body] : [])));
        slot.carried.set(id, tiles.flatMap(({ column, row, body }) => (body ? [`${column}/${row}`] : [])));
    }

    /** Posts a build again with the body of every tile, after its worker missed one: so it cannot miss twice. */
    private async resend(k: number, id: number, cell: Cell): Promise<void> {
        const slot = this.pool[k];
        const leave = () => {
            slot.jobs.delete(id);
            if (slot.build === id) slot.build = undefined;
        };
        try {
            const inputs = await cellInputs(cell.node, { feature_tiles, wanted, words: this.words }, this.features!, this.stored);
            if (!slot.jobs.has(id) || slot !== this.pool[k]) return;
            if (inputs !== 'empty') return this.post(k, id, cell, inputs, true);
            leave();
            this.empty(cell);
        } catch (error) {
            // A restarted worker may have handed the cell to a newer job.
            if (!slot.jobs.has(id) || slot !== this.pool[k]) return;
            leave();
            this.lose(cell, error);
        }
    }

    /** A cell without a feature tile has no block. */
    private empty(cell: Cell): void {
        cell.job = undefined;
        if (cell.state === 'asked') cell.state = 'empty';
        this.answered();
    }

    /** A cell whose build failed for good: a cell with its near block placed gives up its mesh, any other cell fails. */
    private fail(cell: Cell): void {
        cell.job = undefined;
        if (placed(cell.near)) cell.mesh = 'done';
        else if (placed(cell.far)) cell.fullFailed = true;
        else cell.state = 'failed';
    }

    /**
     * A build whose inputs did not come. Its cell leaves the queue and is asked for again after its wait of RETRY_MS, and
     * counts as coming meanwhile. After its last try, or while the records are down, it fails (`fail`). Nothing is asked
     * for once the engine stopped.
     */
    private lose(cell: Cell, error: unknown): void {
        if (stopped(error)) return;
        cell.job = undefined;
        const tries = cell.tries ?? 0, now = Date.now();
        if (tries < RETRY_MS.length && now >= this.down) {
            Object.assign(cell, { tries: tries + 1, waiting: true });
            setTimeout(() => {
                if (this.stop.aborted) return;
                cell.waiting = false;
                this.answered();
            }, RETRY_MS[tries]);
        } else {
            this.down = now + DOWN_MS;
            this.fail(cell);
            if (error instanceof FeatureFailure) cell.recovered = error.recovered;
        }
        this.answered();
    }

    /** Asks for a cell's mesh once its near block is placed with its input kept and each neighbour has its rim or is empty. */
    private meshIfReady(name: string): void {
        const cell = this.cells.get(name);
        if (!placed(cell?.near) || cell.worker === undefined || cell.mesh !== undefined || !cell.rim) return;
        const rims: Uint32Array[] = [cell.rim];
        const missing: string[] = [];
        for (const other of around(cell.node)) {
            const neighbour = this.cells.get(key(other));
            if (neighbour?.rim) rims.push(neighbour.rim);
            else if (neighbour?.state === 'failed' || neighbour?.fullFailed) missing.push(key(other));
            // A neighbour on its way, or not asked yet: `update` asks for it, for its rim.
            else if (neighbour?.state !== 'empty') return;
        }
        const slot = this.pool[cell.worker], id = this.next++;
        const all = new Uint32Array(rims.reduce((sum, r) => sum + r.length, 0));
        rims.reduce((at, r) => (all.set(r, at), at + r.length), 0);
        Object.assign(cell, { mesh: 'asked', meshJob: id, partial: missing.length ? missing : undefined });
        slot.jobs.set(id, name);
        slot.worker.postMessage({ type: 'mesh', id, cell: cell.node, rims: all } satisfies PlanRequest, [all.buffer]);
    }

    /**
     * Whether a block of a cell is to come: its entry can still get rows, and the block is not built yet, waits with its
     * words for a block before it, or is asked for again. No block comes once the records failed.
     */
    private coming(name: string, kind: Kind): boolean {
        const cell = this.cells.get(name), block = cell?.[kind];
        return !this.error && this.open[kind].has(name) && (!block || !!block.words || (!placed(block) && cell!.job !== undefined && (kind === 'far' || !!cell!.full)));
    }

    /**
     * Whether a page of a near node waits for its cell's block: a page of the finest level for the near block where the
     * cell's near entry is open, any other page for the far block. Nothing waits for a block that gets no rows.
     */
    waits(node: Node): boolean {
        if (node.level < CELL_LEVEL) return false;
        const name = key(cellOf(node));
        const near = node.level >= FINEST && (placed(this.cells.get(name)?.near) || this.coming(name, 'near'));
        return this.coming(name, near ? 'near' : 'far');
    }

    /** Whether the pages of a cell wait for its mesh: the mesh wants the cell, it is not settled, and no kept input of it was lost. */
    meshComing(node: Node): boolean {
        const name = key(node);
        return this.meshWanted.has(name) && !this.cells.get(name)?.lost && !this.settled(node);
    }

    /** The rows of each placed block, for the determinism check. */
    blocks(): { name: string; first: number; rows: number }[] {
        return [...this.cells].flatMap(([name, cell]) => KINDS.flatMap(kind => {
            const block = cell[kind];
            return placed(block) && block.rows ? [{ name, first: block.first, rows: block.rows }] : [];
        }));
    }

    /**
     * Where the page of a node takes its ways from: a page of the finest level looks up its cell's placed near block; any
     * other page, or one whose cell's near block has no rows, draws the strokes of its cell's placed far block; else a page
     * looks up the placed near block, as where the crate refused the far block.
     */
    source(node: Node): Source {
        const shift = node.level - CELL_LEVEL, cell = shift < 0 ? undefined : this.cells.get(key({ level: CELL_LEVEL, x: node.x >> shift, y: node.y >> shift }));
        const lookup = placed(cell?.near);
        if (cell?.strokes && placed(cell.far) && !(lookup && node.level >= FINEST)) return { kind: 'strokes', far: cell.far.first * MODEL_ROW, strokes: cell.strokes };
        return lookup ? LOOKUP : NONE;
    }

    /** The first word of a cell's near block in the texture, undefined while it has none. */
    block(node: Node): number | undefined {
        const near = this.cells.get(key(node))?.near;
        return placed(near) ? near.first * MODEL_ROW : undefined;
    }

    /** Whether a cell is settled for the mesh: meshed, or with no mesh to come, as a cell whose near block gets no rows or any cell once the records failed. */
    settled(node: Node): boolean {
        const name = key(node), cell = this.cells.get(name);
        return placed(cell?.near) && !this.error ? cell.mesh === 'done' : !this.coming(name, 'near');
    }

    /** The cells whose blocks arrived or left since the last call: their pages are stamped again. */
    takeChanged(): Node[] {
        const out = this.changed;
        this.changed = [];
        return out;
    }

    /** Uploads the arrived blocks and the table of the near blocks of the cells about `eye` (a world point of level 30). */
    write(device: GPUDevice, texture: GPUTexture, eye: [number, number]): void {
        for (const { first, words } of this.uploads) device.queue.writeTexture({ texture, origin: [0, first] }, words, { bytesPerRow: MODEL_ROW * 4 }, [MODEL_ROW, words.length / MODEL_ROW]);
        this.uploads = [];
        const origin: [number, number] = [Math.floor(eye[0] / 2 ** 14) - TABLE / 2, Math.floor(eye[1] / 2 ** 14) - TABLE / 2];
        if (!this.tableDirty && origin[0] === this.origin[0] && origin[1] === this.origin[1]) return;
        this.origin = origin;
        this.tableDirty = false;
        const table = new Uint32Array(MODEL_ROW);
        table.set([TABLE_MAGIC, origin[0], origin[1], TABLE, TABLE]);
        for (const cell of this.cells.values()) {
            const i = cell.node.x - origin[0], j = cell.node.y - origin[1];
            if (placed(cell.near) && i >= 0 && j >= 0 && i < TABLE && j < TABLE) table[5 + j * TABLE + i] = cell.near.first * MODEL_ROW;
        }
        device.queue.writeTexture({ texture }, table, { bytesPerRow: MODEL_ROW * 4 }, [MODEL_ROW, 1]);
    }

    /** A new device holds no block: every placed block asks again. */
    lost(): void {
        for (const cell of this.cells.values()) for (const kind of KINDS) this.evict(cell, kind);
        this.changed = [];
        this.uploads = [];
        this.tableDirty = true;
    }

    /** True while a block is to come, or a mesh cell is not settled: never once the records failed, so a wait for an idle view ends. */
    get loading(): boolean {
        return KINDS.some(kind => [...this.open[kind]].some(name => this.coming(name, kind))) || [...this.meshWanted].some(name => !this.settled(nodeOf(name)));
    }

    get stats(): RecordsStats {
        const built = [...this.cells.values()].filter(c => placed(c.near) || placed(c.far));
        const rows = (c: Cell) => KINDS.reduce((sum, kind) => sum + (placed(c[kind]) ? c[kind]!.rows : 0), 0);
        const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)] ?? 0;
        return {
            cells: built.length, bytes: built.reduce((sum, c) => sum + rows(c) * MODEL_ROW * 4, 0), radius: Math.max(0, ...built.map(c => c.distance)), wanted: this.wantedM,
            building: this.asked.length + this.pool.reduce((sum, slot) => sum + (slot?.jobs.size ?? 0), 0), build: median(this.times), mesh: median(this.meshTimes), hits: this.hits, cacheBytes: this.opened?.bytes ?? 0,
            restarts: this.restarts, heap: this.heap, failed: [...this.cells.values()].filter(c => c.state === 'failed' || c.farFailed).length,
            builds: this.builds, farBuilds: this.farBuilds, refused: this.refused.near, farRefused: this.refused.far, large: this.large.near, farLarge: this.large.far,
            ...(this.error ? { error: this.error } : {}),
        };
    }
}

/** The cells under near nodes, each once, nearest first, with the metres from the eye to their squares. */
export function nearCells(nodes: Node[], eye: Parameters<typeof distances>[0]): { node: Node; distance: number }[] {
    const cells = new Map<string, Node>();
    for (const node of nodes) if (node.level >= CELL_LEVEL) cells.set(key(cellOf(node)), cellOf(node));
    return [...cells.values()].map(node => ({ node, distance: distances(eye, node)[0] })).sort((a, b) => a.distance - b.distance);
}
