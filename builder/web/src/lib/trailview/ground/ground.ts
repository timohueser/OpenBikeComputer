import type { Budget } from '../budget';
import type { Gpu } from '../gpu/device';
import { layouts } from '../gpu/layouts';
import { wgsl } from '../gpu/wgsl';
import { LOOK_CODES } from '../light/look';
import type { Rules } from '../rules/regions';
import type { GroundSource } from '../stream/ground';
import type { GroundPage } from '../stream/ground-pages';
import { PAGE } from '../stream/heights';
import { COARSEST, key, MAP, type Node } from '../terrain/lod';
import { rockPicture } from '../rock/picture';
import { ARRIVALS, GroundPages, MARCHES, REFRESHES, texelMetres, type Slot } from './pages';
import { packRulesOn, slots } from './rules';

/** Ground pages: whole layers of SIDE × SIDE pages, as GROUND_SIDE in look.wgsl. */
const SIDE = 4, LAYER_PAGES = SIDE * SIDE;
/** Compute jobs per frame at most: the pages that arrive and the pages whose heights changed, as `GroundPages` takes them. */
const RELIEF_JOBS = ARRIVALS + REFRESHES, JOBS = RELIEF_JOBS + MARCHES, JOB_BYTES = 32;
/** The work bits of a job, as `work` of Job in ground.wgsl. */
const RELIEF = 1, PARAMETERS = 2, HORIZONS = 4;
/** Texels a side of the noise table, as in look.wgsl. */
const NOISE = 256;
/**
 * Horizon texels a side of a page and its layers of 4 bearings each, as HORIZON and BEARINGS in
 * look.wgsl, and the lanes a side of a workgroup of horizon_main in ground.wgsl.
 */
const HORIZON = PAGE / 8, HORIZON_LAYERS = 4, HORIZON_LANES = 8;
/** Each relief job writes the cells with openness, then the two-byte normals of the coarse texels (ground.wgsl). */
const CACHE_PLANES = 3, COARSE = PAGE / 2, CELL_BYTES = PAGE * PAGE * 4, RELIEF_BYTES = CELL_BYTES + COARSE * COARSE * 2;

/** Without a ruleset, the ground is the palette under the light and haze of the prototype's `world` region. */
const NEUTRAL: Rules = {
    vocabulary: { materials: [{ id: 'none', cover: 'grass' }], lithologies: [{ id: 'unknown', hardness: 0.5 }] },
    regions: [{
        id: 'world', chain: ['world'], leaf: 'mixed', look: {
            snap: 0.4, hazeKm: 35, hazeHeight: 2500, mistTop: 0, softness: 0.08, gradient: 0.35, ramps: {}, outcrops: 0, turf_deg: 42,
            rock: '#8c877d', sea: { deep: '#2c5874', shallow: '#4f8088' }, grade: { shadow: [-0.004, 0, 0.012], light: [0.01, 0.004, -0.008], saturation: 1.08 },
        },
        houses: [0, 0],
        trees: [], herds: [],
        ground: [], rows: {},
    }],
    styles: [],
};

export interface GroundStats { resident: number; capacity: number; wanted: number; shortage: number; colour: string; requests: number; bytes: number; failed: number }

interface Resources {
    gpu: Gpu;
    cells: GPUTexture;
    cache: GPUTexture;
    normals: GPUTexture;
    stone: GPUTexture;
    relief: GPUBuffer;
    horizons: GPUTexture;
    /** The colour and the snow of the pages that a frame's jobs make, one layer per job. */
    colour: GPUTexture;
    snow: GPUTexture;
    rules: GPUTexture;
    noise: GPUTexture;
    map: GPUBuffer;
    jobs: GPUBuffer;
    group: GPUBindGroup;
    computeGroups: [GPUBindGroup, GPUBindGroup];
    compute: GPUComputePipeline;
    horizon: GPUComputePipeline;
}

/**
 * The ground pages on the GPU: the textures of the pool of `GroundPages`, the ground map, the rules of
 * the date, and the compute that makes the ground parameters, the relief and the horizons of a page.
 * A new date builds the pages again; they draw the old date until then.
 */
export class Ground {
    readonly rules: Rules;
    readonly finest: number;
    /** `codes` of the look: the finest level, the sizes of the vocabulary, and 0. */
    readonly codes: [number, number, number, number];
    private resources?: Resources;
    private surfaceGroup?: GPUBindGroup;
    private readonly pages: GroundPages;
    private jobs: { page: Slot; data?: GroundPage; work: number }[] = [];
    /** Whether the last frame draws another ground than the frame before it: new pages, a new map or a new date. */
    newContent = false;

    constructor(private readonly source: GroundSource | undefined, budget: Budget, changed: () => void) {
        this.rules = source?.rules ?? NEUTRAL;
        this.finest = source?.finest ?? COARSEST;
        const { materials, lithologies } = this.rules.vocabulary;
        this.codes = [this.finest, materials.length, lithologies.length, 0];
        const world = Math.max(0, this.rules.regions.findIndex(region => region.id === 'world'));
        this.pages = new GroundPages(source, budget.groundPages, this.finest, world, changed, budget.loads.ground);
    }

    get idle(): boolean {
        return this.pages.idle && this.jobs.length === 0;
    }

    /** Whether every ground page within NEAR_M of the eye has arrived and been built. */
    get nearIdle(): boolean {
        return this.idleWithin(this.pages.nearMissing, this.pages.nearDrawn);
    }

    /** `nearIdle` within EYE_M of the eye. */
    get eyeIdle(): boolean {
        return this.idleWithin(this.pages.eyeMissing, this.pages.eyeDrawn);
    }

    /** A job of a far page, such as a relief refresh after a terrain page arrives elsewhere, does not count. */
    private idleWithin(missing: number, drawn: Set<string>): boolean {
        return missing === 0 && !this.jobs.some(job => drawn.has(key(job.page.node)));
    }

    /** Whether the next frame has work that no load in flight wakes. */
    get working(): boolean {
        return this.pages.working || this.jobs.length > 0;
    }

    /** The terrain nodes that the relief of the ground reads: the terrain keeps them resident, so the relief does not hang on what the view happens to load. */
    get reads(): Node[] {
        return this.pages.reads;
    }

    get stats(): GroundStats {
        const { requests = 0, bytes = 0, failed = 0 } = this.source ?? {}, { wanted, shortage } = this.pages;
        return { resident: this.pages.resident, capacity: this.pages.capacity, wanted, shortage, colour: this.source?.colour ?? 'none', requests, bytes, failed };
    }

    get attribution(): string[] {
        return this.source?.attribution ?? [];
    }

    /**
     * The pools and the compute for a device. A new device builds every page again. `surface` is the
     * terrain's group 1; `shadow` holds bindings 8 to 10 of the render group: the object shadows (shadow.ts).
     */
    async attach(gpu: Gpu, look: GPUBuffer, surface: GPUBindGroup, shadow: GPUBindGroupEntry[]): Promise<void> {
        const { device } = gpu, layout = gpu.once(layouts), layers = this.pages.capacity / LAYER_PAGES, side = PAGE * SIDE;
        this.resources = undefined;
        this.lost();
        // The compute reads the codes, and a page can arrive before the first frame with an eye writes the look.
        device.queue.writeBuffer(look, LOOK_CODES, Uint32Array.from(this.codes));
        const usage = GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST;
        const texture = (pool: string, format: GPUTextureFormat, size: number, depth: number, usage: number) =>
            gpu.texture(pool, { size: [size, size, depth], format, usage }, size * size * depth * 4);
        const SLOT = slots(this.rules.vocabulary);
        const r = {
            gpu,
            cells: texture('ground', 'rgba8unorm', side, layers, usage),
            cache: texture('ground', 'rgba8unorm', side, CACHE_PLANES * layers, GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.STORAGE_BINDING),
            normals: gpu.texture('ground', { size: [COARSE * SIDE, COARSE * SIDE, layers], format: 'rg8unorm', usage }, 2 * (COARSE * SIDE) ** 2 * layers),
            stone: texture('ground', 'rgba8unorm', COARSE * SIDE, layers, GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.STORAGE_BINDING),
            relief: gpu.buffer('compute', RELIEF_JOBS * RELIEF_BYTES, GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC),
            horizons: texture('ground', 'rgba8unorm', HORIZON * SIDE, HORIZON_LAYERS * layers, GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.STORAGE_BINDING),
            colour: texture('compute', 'rgba8unorm', PAGE, ARRIVALS, usage), snow: texture('compute', 'rgba8unorm', PAGE, ARRIVALS, usage),
            rules: gpu.texture('ground', { size: [SLOT.count, this.rules.regions.length], format: 'rgba32float', usage }, SLOT.count * this.rules.regions.length * 16),
            noise: gpu.texture('ground', { size: [NOISE, NOISE], format: 'r8unorm', usage }, NOISE * NOISE),
            map: gpu.buffer('ground', (this.finest + 1) * MAP * MAP * 4, GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST),
            jobs: gpu.buffer('compute', JOBS * JOB_BYTES, GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST),
        };
        device.queue.writeTexture({ texture: r.noise }, noiseTable(), { bytesPerRow: NOISE }, [NOISE, NOISE]);
        // It repeats for the noise table; a cache read stays inside its page.
        const sampler = device.createSampler({ magFilter: 'linear', minFilter: 'linear', addressModeU: 'repeat', addressModeV: 'repeat' });
        const view = (t: GPUTexture) => t.createView({ dimension: '2d-array' });
        const inputs: GPUBindGroupEntry[] = [
            { binding: 0, resource: { buffer: look } }, { binding: 1, resource: { buffer: r.map } }, { binding: 2, resource: view(r.cells) },
            { binding: 3, resource: r.rules.createView() }, { binding: 4, resource: sampler },
        ];
        const [compute, horizon] = await gpu.once(groundPipelines);
        this.resources = {
            ...r, compute, horizon,
            group: device.createBindGroup({ layout: layout.ground, entries: [
                ...inputs, { binding: 5, resource: view(r.cache) }, { binding: 6, resource: r.noise.createView() }, { binding: 7, resource: view(r.horizons) }, ...shadow,
                { binding: 11, resource: view(r.normals) }, { binding: 12, resource: view(r.stone) },
                { binding: 13, resource: gpu.once(rockPicture).view }, { binding: 14, resource: gpu.once(rockPicture).sampler },
            ] }),
            computeGroups: [
                device.createBindGroup({ layout: layout.groundCompute[0], entries: [
                    { binding: 0, resource: { buffer: r.jobs } }, { binding: 1, resource: view(r.cache) }, { binding: 2, resource: view(r.colour) }, { binding: 3, resource: view(r.snow) },
                    { binding: 4, resource: view(r.horizons) }, { binding: 5, resource: { buffer: r.relief } }, { binding: 6, resource: view(r.stone) },
                ] }),
                device.createBindGroup({ layout: layout.groundCompute[1], entries: inputs }),
            ],
        };
        this.surfaceGroup = surface;
    }

    /** Group 2 of a compute pass that reads the ground pages, with the layout `groundCompute[1]` of gpu/layouts.ts. */
    get computeGroup(): GPUBindGroup | undefined {
        return this.resources?.computeGroups[1];
    }

    /** Group 2 of the terrain and the sky. */
    get group(): GPUBindGroup | undefined {
        return this.resources?.group;
    }

    /**
     * Takes the pages that the drawn nodes and the selection want about the eye (lon, lat), and the pages
     * that the instances `read`, on the date of the view. `arrived` are the terrain nodes whose drawn
     * heights changed, so the relief and the horizons that read them follow.
     */
    update(drawn: Node[], wanted: Node[], arrived: Node[], origins: [number, number][], date: string, eye: [number, number], read: Node[]): void {
        const r = this.resources;
        if (!r) return;
        const day = this.pages.setDate(date);
        if (day) {
            const SLOT = slots(this.rules.vocabulary), rows = this.rules.regions.length;
            r.gpu.device.queue.writeTexture({ texture: r.rules }, packRulesOn(this.rules.regions, this.rules.vocabulary, this.pages.day), { bytesPerRow: SLOT.count * 16 }, [SLOT.count, rows]);
        }
        const work = this.pages.update(drawn, wanted, arrived, origins, eye, read);
        // Jobs index the scratch layers directly. Uploads come first, then the remaining relief jobs.
        for (const { page, data, horizons } of work.uploads) this.jobs.push({ page, data, work: RELIEF | PARAMETERS | (horizons ? HORIZONS : 0) });
        for (const page of work.refreshes) this.jobs.push({ page, work: RELIEF });
        for (const page of work.horizons) this.jobs.push({ page, work: HORIZONS });
        if (work.map) r.gpu.device.queue.writeBuffer(r.map, 0, work.map);
        this.newContent = day || !!work.map || this.jobs.length > 0;
    }

    /**
     * Encodes the ground parameters, the relief and the horizons of the pages that arrived, and the
     * relief or the horizons of the pages whose terrain changed, timed by `timing` when it runs.
     */
    encode(encoder: GPUCommandEncoder, timing?: () => GPUComputePassTimestampWrites | undefined): void {
        const r = this.resources, jobs = this.jobs.splice(0, JOBS);
        if (!r || !jobs.length || !this.surfaceGroup) return;
        const data = new ArrayBuffer(jobs.length * JOB_BYTES), ints = new Int32Array(data), floats = new Float32Array(data);
        jobs.forEach(({ page: { node, slot }, data, work }, k) => {
            ints.set([node.x * PAGE, node.y * PAGE, node.level, slot], 8 * k);
            floats[8 * k + 4] = texelMetres(node);
            ints[8 * k + 5] = work;
            if (data) this.upload(r, slot, k, data);
        });
        r.gpu.device.queue.writeBuffer(r.jobs, 0, data);
        const pass = encoder.beginComputePass({ label: 'ground', timestampWrites: timing?.() });
        pass.setPipeline(r.compute);
        pass.setBindGroup(0, r.computeGroups[0]);
        pass.setBindGroup(1, this.surfaceGroup);
        pass.setBindGroup(2, r.computeGroups[1]);
        pass.dispatchWorkgroups(PAGE / 16, PAGE / 16, jobs.length);
        pass.setPipeline(r.horizon);
        pass.dispatchWorkgroups(HORIZON / HORIZON_LANES, HORIZON / HORIZON_LANES, HORIZON_LAYERS * jobs.length);
        pass.end();
        jobs.forEach(({ page, work }, k) => {
            if (!(work & RELIEF)) return;
            const offset = k * RELIEF_BYTES;
            // The compute reads the cells it updates. rg8unorm is not a storage format in core WebGPU.
            encoder.copyBufferToTexture({ buffer: r.relief, offset, bytesPerRow: PAGE * 4 }, { texture: r.cells, origin: origin(page.slot) }, [PAGE, PAGE, 1]);
            encoder.copyBufferToTexture({ buffer: r.relief, offset: offset + CELL_BYTES, bytesPerRow: COARSE * 2 }, { texture: r.normals, origin: origin(page.slot, COARSE) }, [COARSE, COARSE, 1]);
        });
    }

    /** A lost device keeps the tile bodies; every page comes again. */
    lost(): void {
        this.pages.lost();
        this.jobs = [];
    }

    /** Counts the changes of the resident pages. */
    get changes(): number {
        return this.pages.changes;
    }

    /** Region of the resident page at a point in world units. */
    regionAt(x: number, y: number) {
        const index = this.pages.regionAt(x, y);
        return index === undefined ? undefined : this.rules.regions[index];
    }

    /** The regions of the resident pages within `metres` of a point, across or along. */
    regionsNear(lon: number, lat: number, metres: number): Set<number> {
        return this.pages.regionsNear(lon, lat, metres);
    }

    /** The regions about a point and their weights, which sum to 1. */
    regionsAt(lon: number, lat: number): Map<number, number> {
        return this.pages.regionsAt(lon, lat);
    }

    /** The cells of a page into its slot, and its colour and snow into layer `job` of the inputs of the compute. */
    private upload(r: Resources, slot: number, job: number, data: GroundPage): void {
        const write = (texture: GPUTexture, at: [number, number, number], texels: Uint8Array<ArrayBuffer>) =>
            r.gpu.device.queue.writeTexture({ texture, origin: at }, texels, { bytesPerRow: 4 * PAGE }, [PAGE, PAGE, 1]);
        write(r.cells, origin(slot), data.cells);
        write(r.colour, [0, 0, job], data.colour);
        write(r.snow, [0, 0, job], data.snow);
    }
}

/** The compute of a page's ground parameters and relief, and that of its horizons. */
export function groundPipelines(gpu: Gpu): Promise<GPUComputePipeline[]> {
    const { device } = gpu, { surface, groundCompute } = gpu.once(layouts);
    const module = device.createShaderModule({ label: 'ground', code: wgsl('ground/ground.wgsl') });
    const layout = device.createPipelineLayout({ bindGroupLayouts: [groundCompute[0], surface, groundCompute[1]] });
    return Promise.all(['ground_main', 'horizon_main'].map(entryPoint => device.createComputePipelineAsync({ label: entryPoint, layout, compute: { module, entryPoint } })));
}

/** Where a ground page lies: one of SIDE × SIDE tiles of a layer, as `in_page` in look.wgsl. */
const origin = (slot: number, size = PAGE): [number, number, number] => [size * (slot % SIDE), size * (Math.floor(slot / SIDE) % SIDE), Math.floor(slot / LAYER_PAGES)];

/** The noise table of look.wgsl: one hash byte per texel, the same on every run. */
function noiseTable(): Uint8Array<ArrayBuffer> {
    const table = new Uint8Array(NOISE * NOISE);
    let x = 0x9e3779b9;
    for (let i = 0; i < table.length; i++) {
        x ^= x << 13;
        x ^= x >>> 17;
        x ^= x << 5;
        table[i] = x & 0xff;
    }
    return table;
}
