import { worldPixel } from '../../planner/layers/mercator';
import { anchorAt, UNITS } from '../frame/space';
import type { Gpu } from '../gpu/device';
import { layouts } from '../gpu/layouts';
import { wgsl } from '../gpu/wgsl';
import { EYE, Instances, VIEWS, type ModelSpec, type Producer, type Surfaces } from '../instances/instances';
import type { ModelFiles } from '../instances/model-files';
import { RegionalModels } from '../instances/regional-models';
import type { Packed } from '../models/model-file';
import { bits, named, seasonOf, SEASONS, type Rules, type Season } from '../rules/regions';
import { today } from '../view';
import { SEEDS } from '../vegetation/plants';
import { meets, type Reach } from '../vegetation/tree-models';

/** Herds stand within this many metres, rocks within this many; as HERDS of dressing.wgsl and ROCK_REACH_M of rocks.wgsl. */
const HERD_REACH_M = 1500, ROCK_REACH_M = 1000, HERDS = 4;
/** An animal draws its near tier to this many metres (specs/trailview-models.md). */
const ANIMAL_NEAR_M = 150;
/** Units along a herd cell, a rock point's cell and a stone point's, as HERD_SHIFT and STONE_SHIFT of dressing.wgsl and ROCK_SHIFT of rocks.wgsl. */
const HERD_CELL = 2 ** 14, ROCK_CELL = 2 ** 7, STONE_CELL = 2 ** 3;
/** Stones stand within this many metres, as STONE_REACH_M of dressing.wgsl. */
const STONE_REACH_M = 45;
/** Words of `Herd` and bytes of `Dressing` in dressing.wgsl. */
const HERD_WORDS = 8, DRESSING_BYTES = 64;

/**
 * The showroom (`showroom=lat,lon,heading,entries[,tier]` in the address), the engine view of the model review: in place
 * of the herds, a row of models across the view toward `heading` (degrees from north) at (lat, lon), each facing right
 * and turned SHOW_TURN toward the eye. An entry is a breed, which stands all its models, or `breed.k`, its model k, an
 * animal SHOW_SPACING times its height wide; with `tier` 1 every animal draws its far tier at any distance. An entry
 * `tree.<id>.<tier>[.<room>]` stands that tier of a tree species, SHOW_TREE_M tall, in the crown of the date's phase; an
 * entry `plant.<id>.<seed>[.<room>]` stands that shape of a plant (seed 1 to 3) as tall as the top of its `ground.height`,
 * in the date's season (`date` of the address). Either takes `room` metres of the row, its height by default.
 * A showroom stands on the ground but does not read its colour, so its trees and plants take no satellite hue: they show
 * their own colours.
 */
interface Showroom { lonLat: [number, number]; heading: number; entries: string[]; tier: number; season: Season }
const SHOW_SPACING = 2.3, SHOW_TURN = 0.45, SHOW_TREE_M = 10;

function showroom(): Showroom | undefined {
    const q = new URLSearchParams(globalThis.location?.search ?? ''), value = q.get('showroom');
    if (!value) return undefined;
    const [lat, lon, heading, entries, tier] = value.split(',');
    if (!entries) return undefined;
    return { lonLat: [Number(lon), Number(lat)], heading: (Number(heading) * Math.PI) / 180, entries: entries.split('|'), tier: Number(tier ?? 0), season: seasonOf(q.get('date') ?? today()) };
}

interface Resources { gpu: Gpu; herds: GPUComputePipeline; rocks: GPUComputePipeline; stones: GPUComputePipeline; groups: GPUBindGroup[]; params: GPUBuffer; table: GPUBuffer }

/**
 * The dressing of the ground (dressing.wgsl): the herds of the regions' packs on the materials that
 * they graze, and rocks on rough and rocky ground, placed on the GPU each frame. Their models come from
 * model files (models/model-file.ts): the rocks from the objects file, each breed from a file of its own. A
 * region's herds take their models when the region comes into reach: all breeds of all packs would not fit
 * in the instances' models.
 */
export class Dressing implements Producer {
    private resources?: Resources;
    private readonly table: Uint32Array<ArrayBuffer>;
    private readonly rockModel?: number;
    private herdSide = 0;
    private rockSide = 0;
    private stoneSide = 0;
    private readonly show = showroom();
    /** The first entry of the showroom's animals in the table, and their count. */
    private showFirst = 0;
    private showCount = 0;
    /** The files of the models. */
    private readonly urls: string[] = [];
    private readonly breeds = new Map<string, { first: number; users: Set<number> }>();
    private readonly herds: RegionalModels;
    private wanted?: Reach;

    constructor(private readonly rules: Rules, private readonly instances: Instances, private readonly files: ModelFiles) {
        instances.produce(this);
        this.herds = new RegionalModels(instances, files);
        const { objects, breeds: breedModels, plants } = files.models;
        const spec = ({ tiers: [mesh], shape }: Packed, until: number): ModelSpec => ({ tiers: [{ mesh, until }], shape });
        // No fade of the rocks' tier: rocks_of ends each rock at its own distance before the reach. A rock takes the
        // colour of the ground under it.
        this.rockModel = this.load(objects.file, objects.rocks, model => ({ ...spec(model, ROCK_REACH_M), fade: 0, tie: 1 }));
        // The showroom's models: an entry of a breed stands each of its models.
        const row = (this.show?.entries ?? []).map(entry => entry.split('.')).flatMap(([name, k, n, ...room]) => {
            if (name === 'tree' || name === 'plant') {
                const first = name === 'tree' ? this.tree(k, Number(n ?? 0)) : this.plant(k, Number(n));
                if (first === undefined) return [];
                const height = name === 'tree' ? SHOW_TREE_M : plants[k].ground.height[1];
                // A decimal room, such as 1.5, came apart in the split on '.'.
                return [{ model: first, height, room: Number(room.join('.')) || height }];
            }
            const first = this.breed(name)?.first;
            if (first === undefined) return [];
            const { coats, poses, height } = breedModels[name];
            return (k ? [Number(k)] : Array.from({ length: coats * poses }, (_, m) => m)).map(m => ({ model: first + m, height, room: SHOW_SPACING * height }));
        });
        this.showFirst = Math.max(1, rules.regions.length) * HERDS;
        this.showCount = row.length;
        this.table = new Uint32Array((this.showFirst + row.length) * HERD_WORDS);
        const floats = new Float32Array(this.table.buffer);
        if (this.show) {
            const across = -this.show.heading;
            let offset = -row.reduce((sum, { room }) => sum + room, 0) / 2;
            row.forEach(({ model, height, room }, k) => {
                const at = (this.showFirst + k) * HERD_WORDS;
                offset += room / 2;
                this.table[at] = model;
                floats.set([across - Math.PI / 2 - SHOW_TURN, height, offset * Math.cos(across), offset * Math.sin(across)], at + 2);
                offset += room / 2;
            });
        } else rules.regions.forEach((_, r) => this.place(r));
    }

    /** A breed's catalogue ids are consecutive, in coat and pose order. */
    private breed(name: string) {
        const entry = this.files.models.breeds[name];
        if (!entry) return undefined;
        if (!this.breeds.has(name)) {
            const count = entry.coats * entry.poses;
            const first = this.show ? this.load(entry.file, count, model => this.animal(model))
                : this.instances.add(...Array.from({ length: count }, () => ({ tiers: [] })));
            if (first !== undefined) this.breeds.set(name, { first, users: new Set() });
        }
        return this.breeds.get(name);
    }

    private animal({ tiers, shape }: Packed): ModelSpec {
        const near = this.show?.tier ? [] : [ANIMAL_NEAR_M];
        return { tiers: [...near, HERD_REACH_M].map((until, t) => ({ mesh: tiers[t + 1 - near.length], until })), shape };
    }

    /**
     * The instance model of a showroom tree's tier: its summer crown, whose phases draw the crown of a phase's own or the
     * summer crown through the phase's colour matrix, as the forest's trees do (vegetation/tree-models.ts).
     */
    private tree(id: string, tier: number): number | undefined {
        const entry = this.files.models.trees[id];
        if (!entry || ![0, 1, 2].includes(tier)) return undefined;
        const spec = ({ tiers, shape }: Packed): ModelSpec => ({ tiers: [{ mesh: tiers[tier], until: HERD_REACH_M }], shape });
        const own = entry.crowns.map(file => (file ? this.load(file, 1, spec) : undefined));
        const summer: number | undefined = this.load(entry.summer, 1, model => ({
            ...spec(model), phases: SEASONS.map((_, phase) => (own[phase] === undefined ? { model: summer!, tone: entry.tones[phase] ?? undefined } : { model: own[phase]! })),
        }));
        return summer;
    }

    /** The instance model of a showroom plant's shape `seed`, in the showroom's season, drawn as a ground plant to HERD_REACH_M; none in a season without a model. */
    private plant(id: string, seed: number): number | undefined {
        const file = this.files.models.plants[id]?.seasons[this.show!.season];
        if (!file || !(seed >= 1 && seed <= SEEDS)) return undefined;
        return this.load(file, 1, ({ tiers: [mesh], shape }) => ({ tiers: [{ mesh, until: HERD_REACH_M }], shape }), seed - 1);
    }

    /** Writes the herds of region `r` into the table, in the order of its pack: those whose breed has its models. */
    private place(r: number): void {
        const floats = new Float32Array(this.table.buffer), { breeds } = this.files.models;
        // Only the first HERDS herds with a model draw, so only theirs take instance models.
        this.rules.regions[r].herds.filter(herd => herd.model in breeds).slice(0, HERDS).forEach((herd, k) => {
            const breed = this.breed(herd.model);
            if (!breed) return;
            breed.users.add(r);
            const at = (r * HERDS + k) * HERD_WORDS, { coats, poses, height } = breeds[herd.model];
            this.table.set([breed.first, coats | (poses << 16)], at);
            floats.set([herd.groups, height, ...herd.size], at + 2);
            this.table.set(bits(named(this.rules.vocabulary, herd.on)), at + 6);
        });
    }

    /** The first of `count` models of the instances, which take `count` models of a file from its model `from` once it arrives. */
    private load(file: string, count: number, spec: (model: Packed) => ModelSpec, from = 0): number | undefined {
        const first = this.instances.add(...Array.from({ length: count }, () => ({ tiers: [] })));
        this.urls.push(file);
        void this.files.load(file).then(models => {
            if (first === undefined || !models) return;
            for (let k = 0; k < count; k++) this.instances.replace(first + k, spec(models[from + k]));
        });
        return first;
    }

    /** Whether the models of the regions in reach have arrived, or failed. */
    get idle(): boolean {
        return !!this.wanted && this.herds.idle && this.files.done(...this.urls);
    }

    async attach(gpu: Gpu, { surface, features }: Surfaces): Promise<void> {
        this.resources = undefined;
        const { device } = gpu;
        const herds = gpu.buffer('dressing', this.table.byteLength, GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST);
        const params = gpu.buffer('dressing', DRESSING_BYTES, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST);
        device.queue.writeBuffer(herds, 0, this.table);
        const [herdsOf, rocksOf, stonesOf] = await gpu.once(dressingPipelines);
        this.resources = {
            gpu, herds: herdsOf, rocks: rocksOf, stones: stonesOf, params, table: herds,
            groups: VIEWS.map(view => device.createBindGroup({ layout: herdsOf.getBindGroupLayout(0), entries: [...this.instances.emitResources(view), { binding: 8, resource: { buffer: params } }, { binding: 9, resource: { buffer: herds } }] })),
        };
        this.surface = surface;
        this.features = features;
    }

    private surface?: GPUBindGroup;
    private features?: GPUBindGroup;

    /** The windows of herd cells and rock points about the eye at (lon, lat), and the herds of the regions in reach. */
    update(lonLat: [number, number], reach: Reach): void {
        if (reach !== this.wanted && !this.showCount) {
            for (const [name, { first, users }] of this.breeds) {
                const { file, coats, poses } = this.files.models.breeds[name];
                this.herds.want(first, meets(users, reach.reach) ? file : undefined, meets(users, reach.near), coats * poses, models => models.map(model => this.animal(model)));
            }
        }
        this.wanted = reach;
        const r = this.resources;
        if (!r) return;
        const [ux, uy] = worldPixel(lonLat, UNITS), unit = anchorAt(...lonLat).unit;
        this.herdSide = 2 * Math.ceil(HERD_REACH_M / (HERD_CELL * unit)) + 2;
        this.rockSide = 2 * Math.ceil(ROCK_REACH_M / (ROCK_CELL * unit)) + 2;
        this.stoneSide = 2 * Math.ceil(STONE_REACH_M / (STONE_CELL * unit)) + 2;
        const params = new ArrayBuffer(DRESSING_BYTES), ints = new Int32Array(params), words = new Uint32Array(params), floats = new Float32Array(params);
        ints.set([Math.floor(ux / HERD_CELL) - this.herdSide / 2, Math.floor(uy / HERD_CELL) - this.herdSide / 2]);
        words.set([this.herdSide, this.rockSide], 2);
        ints.set([Math.floor(ux / ROCK_CELL) - this.rockSide / 2, Math.floor(uy / ROCK_CELL) - this.rockSide / 2], 4);
        words.set([this.rockModel ?? 0, this.stoneSide], 6);
        floats[8] = HERD_REACH_M;
        ints.set([Math.floor(ux / STONE_CELL) - this.stoneSide / 2, Math.floor(uy / STONE_CELL) - this.stoneSide / 2], 10);
        if (this.show) {
            const [sx, sy] = worldPixel(this.show.lonLat, UNITS);
            ints.set([Math.round(sx), Math.round(sy)], 12);
            words.set([this.showCount, this.showFirst], 14);
        }
        r.gpu.device.queue.writeBuffer(r.params, 0, params);
    }

    encode(pass: GPUComputePassEncoder, ground: GPUBindGroup, view: number): void {
        const r = this.resources;
        if (!r || !this.surface || !this.features || !this.herdSide) return;
        pass.setBindGroup(0, r.groups[view]);
        pass.setBindGroup(1, this.surface);
        pass.setBindGroup(2, ground);
        pass.setBindGroup(3, this.features);
        pass.setPipeline(r.herds);
        pass.dispatchWorkgroups(this.herdSide, this.herdSide);
        if (this.rockModel === undefined) return;
        pass.setPipeline(r.rocks);
        pass.dispatchWorkgroups(Math.ceil(this.rockSide / 8), Math.ceil(this.rockSide / 8));
        // The stones are too small to cast a shadow that shows.
        if (view !== EYE) return;
        pass.setPipeline(r.stones);
        pass.dispatchWorkgroups(Math.ceil(this.stoneSide / 8), Math.ceil(this.stoneSide / 8));
    }
}

/** The herds and the rocks about the eye. */
function dressingPipelines(gpu: Gpu): Promise<GPUComputePipeline[]> {
    const { device } = gpu, C = GPUShaderStage.COMPUTE, { surface, ground, features } = gpu.once(layouts);
    const group = device.createBindGroupLayout({ entries: [
        ...Instances.emitEntries(), { binding: 8, visibility: C, buffer: { type: 'uniform' } }, { binding: 9, visibility: C, buffer: { type: 'read-only-storage' } },
    ] });
    const module = device.createShaderModule({ label: 'dressing', code: wgsl('dressing/dressing.wgsl') });
    const layout = device.createPipelineLayout({ bindGroupLayouts: [group, surface, ground, features] });
    return Promise.all(['herds_of', 'rocks_of', 'stones_of'].map(entryPoint => device.createComputePipelineAsync({ label: entryPoint, layout, compute: { module, entryPoint } })));
}
