import { featureTile, NEAR, type NodeStamps } from './bins';
import { CAPS, DeviceCache } from './device-cache';
import { key, OWNER, type Node } from './lod';
import { BAKED, decodeNode, EMPTY_MESHES, encodeNode, unpackNode } from './node-bytes';
import type { StampSource } from './pages';
import type { Request } from './stamp-worker';
import type { NodeMeshes } from '../structures/node';
import type { WaterMesh } from './water-mesh';
import { Failures } from '../stream/failures';
import { stopped } from '../stream/terrain';
import { BUDGETS, MiB, type Budget } from '../budget';

/** What a kept entry costs besides its bytes. */
const ENTRY_BYTES = 64;

/**
 * What a node stamps, its water, the floors of its structures and the boxes of its tunnels' portals, from a worker;
 * and the structures and kinds of an owner node: null until their own job answers, and for every other node.
 */
export interface NodeFeatures extends NodeStamps {
    water: WaterMesh | null;
    meshes: NodeMeshes | null;
    floors: Float64Array<ArrayBuffer> | null;
    portals: Float64Array<ArrayBuffer> | null;
}

/** A worker's answer where it no longer holds a tile whose body went to it. */
const MISSING = Symbol('missing');

/**
 * The stamp worker of a feature tile, of `workers`: it takes every job of the tile, as a tile's first job, its decode and the
 * shapes that it builds once, costs the most. With three workers, two tiles of a level that share an edge go to two workers.
 */
const workerOf = ({ level, x, y }: Node, workers: number) => (x + 2 * y + level) % workers;

const NOTHING: NodeFeatures = { data: null, heights: false, mask: false, water: null, meshes: null, floors: null, portals: null };
/** A worker's error: a node or a tile that does not decode, which no new request mends. */
class Unmade extends Error {}
/** Whether a node lacks nothing: an owner node of a tile has its structure meshes. */
const whole = (node: Node, features: NodeFeatures) => node.level !== OWNER || features === NOTHING || features.meshes !== null;
const meshBytes = (mesh: { vertices: ArrayBuffer; indices: Uint32Array } | null) => (mesh ? mesh.vertices.byteLength + mesh.indices.byteLength : 0);
const kindBytes = ({ far, near, anchors, points }: NodeMeshes) =>
    [far.structures, far.anchored, near.structures, near.anchored].reduce((n, mesh) => n + meshBytes(mesh), (anchors?.byteLength ?? 0) + (points?.byteLength ?? 0));
const bytesOf = ({ data, water, meshes, floors, portals }: NodeFeatures) =>
    ENTRY_BYTES + (data?.byteLength ?? 0) + meshBytes(water) + (meshes ? kindBytes(meshes) : 0) + (floors?.byteLength ?? 0) + (portals?.byteLength ?? 0);

/** The body of feature tile z/x/y, undefined where it is absent. */
export interface FeatureTiles {
    (z: number, x: number, y: number): Promise<ArrayBuffer | undefined>;
    /** Whether the shared cache has an answer, including a known absence, without starting a read. */
    loaded?(z: number, x: number, y: number): boolean;
}
/** The bytes of node z/x/y of the stamp layer (node-bytes.ts), undefined where the layer holds none. */
export type BakedNodes = (z: number, x: number, y: number) => Promise<Uint8Array | undefined>;

/** The audit samples of a node, as audit.wgsl reads them, and the water levels of its feature tile. */
export interface NodeSamples {
    samples: Uint32Array<ArrayBuffer>;
    lakes: number;
    mixed: number;
    rivers: number;
    rising: number;
}

const NO_SAMPLES: NodeSamples = { samples: new Uint32Array(0), lakes: 0, mixed: 0, rivers: 0, rising: 0 };

/**
 * The binned features and the water mesh of each node, made in the stamp workers. A node without a feature tile
 * above it, or without a feature archive, stamps nothing and has no water.
 */
export class Stamps implements StampSource {
    private readonly nodes = new Map<string, NodeFeatures>();
    private nodeBytes = 0;
    /** The nodes on their way. */
    private readonly pending = new Map<string, Node>();
    /** References into worker results still waiting for the owner's packed mesh. */
    private readonly pendingFloors = new Map<string, Float64Array>();
    private readonly masks = new Map<string, Promise<number | undefined>>();
    /** The nodes that the frame asked for and that are not on their way. */
    private readonly wishes = new Map<string, Node>();
    /** The last frame's wishes that did not go yet, by rank: each answer sends the next. */
    private queue: Node[] = [];
    /** The owner nodes that are known without their structure meshes, whether one's meshes are on their way, and the last frame's rank. */
    private readonly unbuilt = new Map<string, Node>();
    private readonly building = new Set<number>();
    private rank: (node: Node, meshes?: boolean) => number = () => 0;
    /** The feature tiles of the frame's wishes, and of the near levels' nodes that the frame read and the frame before. */
    private queued = new Set<string>();
    private nearRead = new Set<string>();
    private nearTiles = new Set<string>();
    /**
     * The nodes that the last frame read up to its `send`, which ends the terrain's update, and the nodes read since:
     * `keep` evicts none of them, so a still view whose nodes pass the cap keeps them, and does not ask for them again in turns.
     */
    private reads = new Set<string>();
    private lastReads = new Set<string>();
    private readonly workers: Worker[] = [];
    private readonly waiting = new Map<number, { resolve: (result: unknown) => void; reject: (error: Error) => void }>();
    private next = 0;
    private readonly cache?: Promise<DeviceCache | undefined>;
    /** The feature tiles whose body went to their worker: it keeps them decoded while its budget holds them. */
    private readonly sent = new Set<string>();
    /** The nodes whose request failed: each stamps nothing while it waits, then it is unknown, and `get` asks for it again. */
    private readonly failures = new Failures(() => this.changed());
    /** The nodes whose features came after a failure, for their pages to stamp again (`takeRestamped`). */
    private restamped: Node[] = [];
    failed = 0;
    /** How often the nodes hit a limit of their stamps (NodeStamps.limits). */
    limits = 0;

    /**
     * An abort of `stop` ends the workers. The records draw the ways (nodeStamps of bins.ts). A node
     * that `baked` holds comes from it, with the same bytes as from a worker. With `cache`, the release and the
     * version of the stamp code (`virtual:stamp-version`), the nodes go to the device cache. `budget` gives the workers,
     * the requests to each in flight at most, the bytes of the binned nodes and their water meshes kept, and each worker's cap.
     */
    constructor(private readonly tiles: FeatureTiles | undefined, private readonly changed: () => void, stop: AbortSignal, private readonly baked?: BakedNodes, cache?: { release: string; version: string }, private readonly budget: Budget = BUDGETS.desktop) {
        if (!tiles) return;
        if (cache) this.cache = DeviceCache.open('stamps', cache.release, cache.version, CAPS.stamps).catch(error => {
            console.warn(`The stamps' device cache did not open: ${error}`);
            return undefined;
        });
        for (let k = 0; k < budget.stampWorkers; k++) {
            const worker = new Worker(new URL('./stamp-worker-page.ts', import.meta.url), { type: 'module' });
            stop.addEventListener('abort', () => worker.terminate());
            worker.onmessage = ({ data }) => {
                const wait = this.waiting.get(data.id);
                this.waiting.delete(data.id);
                if (data.error) wait?.reject(new Unmade(data.error));
                else wait?.resolve(data.missing ? MISSING : data.result);
            };
            this.workers.push(worker);
        }
    }

    /** Whether features are on their way: each wakes the engine when it arrives. A wish waits only while `loads.stamps` of the budget are on their way to its worker. */
    get loading(): boolean {
        return this.pending.size > 0 || this.unbuilt.size > 0;
    }

    /** The node's stamps and water, undefined while they are on their way: the node is a wish of this frame until `send`. */
    get(node: Node): NodeFeatures | undefined {
        const tile = featureTile(node);
        if (!this.tiles || !tile) return NOTHING;
        const known = this.known(node);
        if (known) return known;
        const name = key(node);
        if (!this.pending.has(name)) this.wishes.set(name, node);
        return undefined;
    }

    /**
     * Asks the workers for the frame's wishes, the lowest `rank` first, each while fewer than `loads.stamps` are on their
     * way to its worker. The rest go as answers come, until the next frame states its wishes again. With `meshes`,
     * `rank` ranks the structure job of an owner node.
     */
    send(rank: (node: Node, meshes?: boolean) => number): void {
        const ranks = new Map([...this.wishes.values()].map(node => [node, rank(node)]));
        this.queue = [...ranks.keys()].sort((a, b) => ranks.get(a)! - ranks.get(b)!);
        this.queued = new Set(this.queue.map(node => key(featureTile(node)!)));
        [this.nearTiles, this.nearRead] = [this.nearRead, new Set()];
        [this.lastReads, this.reads] = [this.reads, new Set()];
        this.wishes.clear();
        this.rank = rank;
        this.refill();
    }

    /**
     * The stamp wishes and the structure meshes of the owner nodes go in one order, the last frame's rank. The structure
     * meshes of a node are a job of their own, one per worker at a time, sent once no stamp wish of a lower rank waits or is on
     * its way: the tunnels and parts about the eye wait only for the far stamps already on their way, `loads.stamps` a worker at most,
     * and the stamps of a lower rank wait for no structure job of their frame. Each worker takes its jobs in turn, so a
     * stamp wish of a later frame waits for one structure job at most.
     */
    private refill(): void {
        const busy = this.workers.map(() => 0), of = (node: Node) => workerOf(featureTile(node)!, this.workers.length);
        for (const node of this.pending.values()) busy[of(node)]++;
        this.queue = this.queue.filter(node => {
            const k = of(node);
            if (this.pending.has(key(node)) || this.nodes.has(key(node))) return false;
            if (busy[k] >= this.budget.loads.stamps) return true;
            busy[k]++;
            this.request(node);
            return false;
        });
        if (!this.unbuilt.size || this.building.size === this.workers.length) return;
        // A mesh job posts immediately, so it must also yield to stamps still reading the device cache.
        let limit = this.queue.length ? this.rank(this.queue[0]) : Infinity;
        for (const node of this.pending.values()) limit = Math.min(limit, this.rank(node));
        const next = new Map<number, Node>();
        for (const node of this.unbuilt.values()) {
            const worker = of(node);
            if (this.building.has(worker)) continue;
            const best = next.get(worker);
            if (this.rank(node, true) < (best ? this.rank(best, true) : limit)) next.set(worker, node);
        }
        for (const [worker, node] of next) this.build(node, worker);
    }

    private request(node: Node): void {
        const tile = featureTile(node)!, name = key(node);
        this.pending.set(name, node);
        this.stamps(tile, node).then(stamps => {
            this.limits += stamps.limits ?? 0;
            if (this.failures.arrived(name)) this.restamped.push(node);
            this.keep(name, stamps);
            if (!whole(node, stamps)) this.unbuilt.set(name, node);
        }, error => {
            this.failed++;
            if (stopped(error)) return;
            console.warn(`Feature tile ${key(tile)}: ${error instanceof Error ? error.message : error}`);
            // A node that its worker cannot make stamps nothing for the session.
            if (error instanceof Unmade) this.keep(name, NOTHING);
            else this.failures.failed(name);
        }).finally(() => {
            this.pending.delete(name);
            this.pendingFloors.delete(name);
            this.refill();
            this.changed();
        });
    }

    /** Takes the nodes whose features came after a failure: their pages stamp again. */
    takeRestamped(): Node[] {
        return this.restamped.splice(0);
    }

    /** A node's stamps from the device cache, or from a worker, which the cache then keeps. */
    private async stamps(tile: Node, node: Node): Promise<NodeFeatures> {
        const cache = await this.cache, name = key(node);
        const hit = await cache?.read(name).catch(() => undefined);
        if (hit) return decodeNode(new Uint8Array(hit[0].buffer)) as NodeFeatures;
        const made = await this.features(tile, node);
        this.save(node, made);
        return made;
    }

    /** Keeps a node in the device cache, an owner node once it has its structure meshes: a cached node is whole. */
    private save(node: Node, made: NodeFeatures): void {
        if (made === NOTHING || !whole(node, made)) return;
        // Off the critical path; a value that encodeNode cannot give back exactly is not kept.
        void this.cache?.then(cache => cache?.write(key(node), [new Uint32Array(encodeNode(made).buffer)])).catch(() => {});
    }

    /**
     * A BAKED node, and an owner node's structure meshes, from the stamp layer where it holds
     * them; the rest from a worker. The mask of a feature tile says which of its owner nodes have meshes: the
     * others are EMPTY_MESHES and cost no request. An owner node that the layer cannot give its meshes waits for
     * the worker's structure job.
     */
    private async features(tile: Node, node: Node): Promise<NodeFeatures> {
        if (node.level >= BAKED.from && node.level <= BAKED.to) {
            const baked = await this.read(node);
            if (baked) return baked as NodeFeatures;
        }
        const worker = this.ask<NodeFeatures>(tile, node, 'stamps');
        if (node.level !== OWNER || !this.baked) return worker;
        const layer = this.layerMeshes(tile, node);
        const stamps = await worker;
        if (stamps.floors?.length) {
            this.pendingFloors.set(key(node), stamps.floors);
            this.changed();
        }
        const meshes = await layer;
        return stamps === NOTHING || !meshes ? stamps : { ...stamps, meshes };
    }

    /** Only the camera reads floors before the node is ready to draw. */
    floors(node: Node): Float64Array | undefined {
        return this.known(node)?.floors ?? this.pendingFloors.get(key(node));
    }

    /** An owner node's structure meshes as the stamp layer gives them; undefined where it cannot. */
    private async layerMeshes(tile: Node, node: Node): Promise<NodeMeshes | undefined> {
        const mask = await this.mask(tile);
        if (mask === undefined) return undefined;
        return (mask >> ((node.x & 3) + 4 * (node.y & 3))) & 1 ? ((await this.read(node)) as NodeMeshes | undefined) : EMPTY_MESHES;
    }

    /**
     * The structure meshes of an owner node from a worker: the node is whole when they come. A job that fails gives
     * none for this session and is not kept on the device: the next load asks again.
     */
    private build(node: Node, worker: number): void {
        const name = key(node);
        this.building.add(worker);
        this.ask<NodeMeshes>(featureTile(node)!, node, 'meshes').catch(error => {
            if (!stopped(error)) console.warn(`The structure meshes of ${name}: ${error instanceof Error ? error.message : error}`);
            this.failed++;
            return EMPTY_MESHES;
        }).then(meshes => {
            const known = this.nodes.get(name);
            if (!known) return;
            const built = { ...known, meshes };
            this.keep(name, built);
            // The worker's answer is never the constant itself.
            if (meshes !== EMPTY_MESHES) this.save(node, built);
        }).finally(() => {
            this.building.delete(worker);
            this.unbuilt.delete(name);
            this.refill();
            this.changed();
        });
    }

    /** The node as the stamp layer holds it; undefined where it holds none or its bytes do not decode. */
    private async read(node: Node): Promise<unknown> {
        try {
            const bytes = await this.baked?.(node.level, node.x, node.y);
            return bytes && (await unpackNode(bytes));
        } catch {
            return undefined;
        }
    }

    /** The mask of the owner nodes of feature tile `tile` that the stamp layer holds; undefined without one. */
    private mask(tile: Node): Promise<number | undefined> {
        const name = key(tile);
        let mask = this.masks.get(name);
        if (!mask) {
            const read = this.baked!(tile.level, tile.x, tile.y).then(bytes => (bytes?.byteLength === 2 ? bytes[0] | (bytes[1] << 8) : undefined));
            this.masks.set(name, (mask = read.catch(() => undefined)));
        }
        return mask;
    }

    /** The audit samples of a node. */
    async samples(node: Node): Promise<NodeSamples> {
        const tile = featureTile(node);
        return this.tiles && tile ? this.ask<NodeSamples>(tile, node, 'samples') : NO_SAMPLES;
    }

    /** The node's stamps and water once they are known. Only a node whose wait after a failure ended becomes a wish. */
    known(node: Node): NodeFeatures | undefined {
        const tile = featureTile(node);
        if (!this.tiles || !tile) return NOTHING;
        if (node.level >= NEAR) this.nearRead.add(key(tile));
        const name = key(node), known = this.nodes.get(name);
        this.reads.add(name);
        if (!known) {
            if (this.failures.waits(name)) return NOTHING;
            // A page that draws reads its features without asking for them: a failed node asks again here.
            if (this.failures.has(name) && !this.pending.has(name)) this.wishes.set(name, node);
            return undefined;
        }
        this.nodes.delete(name);
        this.nodes.set(name, known);
        return known;
    }

    private keep(name: string, stamps: NodeFeatures): void {
        const old = this.nodes.get(name);
        if (old) this.nodeBytes -= bytesOf(old);
        this.nodes.set(name, stamps);
        this.nodeBytes += bytesOf(stamps);
        for (const [first, kept] of this.nodes) {
            if (this.nodeBytes <= this.budget.caps.nodes * MiB) break;
            if (this.reads.has(first) || this.lastReads.has(first)) continue;
            this.nodes.delete(first);
            this.unbuilt.delete(first);
            this.nodeBytes -= bytesOf(kept);
        }
    }

    /** The body of a tile goes to its worker once, and again where the worker no longer holds it. */
    private async ask<T>(tile: Node, node: Node, what: Request): Promise<T> {
        const name = key(tile), sent = this.sent.has(name), body = sent ? undefined : await this.tiles!(tile.level, tile.x, tile.y);
        if (!sent && !body) return ({ stamps: NOTHING, meshes: EMPTY_MESHES, samples: NO_SAMPLES } as const)[what] as T;
        const id = this.next++;
        const answer = await new Promise<unknown>((resolve, reject) => {
            this.waiting.set(id, { resolve, reject });
            this.workers[workerOf(tile, this.workers.length)].postMessage({ id, tile, node, body, what, wanted: this.wanted(), bytes: this.budget.caps.stamp * MiB }, body ? [body] : []);
            if (body) this.sent.add(name);
        });
        if (answer !== MISSING) return answer as T;
        this.sent.delete(name);
        return this.ask(tile, node, what);
    }

    /**
     * The feature tiles of the nodes on their way, still wished or without their structure meshes, and of the near levels'
     * nodes that the last frame read: their workers keep them. The eye's own tile has no wish for seconds between its waves of levels.
     */
    private wanted(): string[] {
        const tiles = new Set([...this.queued, ...this.nearTiles, ...[...this.pending.values(), ...this.unbuilt.values()].map(node => key(featureTile(node)!))]);
        // A tile that no job reads now sends its body again when one does: its worker may have let it go.
        for (const name of this.sent) if (!tiles.has(name)) this.sent.delete(name);
        return [...tiles];
    }
}
