import type { Bounds } from '../../planner/config';
import type { Budget } from '../budget';
import { worldPixel } from '../../planner/layers/mercator';
import { VFOV } from '../frame/camera';
import { CURVATURE, RAD, type Frame } from '../frame/frame';
import { anchorAt, cubic, lodSpace, renderMap, UNITS, type Anchor } from '../frame/space';
import type { Gpu } from '../gpu/device';
import { hashBytes, hashRegions, type Region } from '../gpu/hashes';
import { CLIP_DISTANCES } from '../gpu/include';
import { layouts } from '../gpu/layouts';
import { wgsl } from '../gpu/wgsl';
import { PAGE } from '../stream/heights';
import type { TerrainSource } from '../stream/terrain';
import { DEPTH, sceneFormat, type Targets } from '../resolve/targets';
import { featureTile, NEAR, profileTable, STAMP_WORDS, waterAt } from './bins';
import { CALM, cdlod, CELL_LEVEL, cellOf, COARSEST, distances, EYE_M, FINEST, GRID, key, MAP, NEAR_M, ownerOf, select, size, type Node, type Rule } from './lod';
import { ARRIVALS, copies, MODE, NO_LIMIT, Pages, type Kind, type Page, type Stamp, type Work } from './pages';
import { Stamps, type BakedNodes, type FeatureTiles } from './stamps';
import { Water, type LastPicture } from './water';
import { Plan } from '../plan/plan';
import { MODEL_ROW, nearCells, Records, type RecordsStats } from './model';
import { strokePipelines, Strokes, type StrokeJob } from './strokes';
import { CELLS_BYTES, COARSEST_MESH, meshCells, Pieces, stampNodes, type PiecesStats } from '../plan/pieces';
import { Structures } from '../structures/structures';
import { BOX } from '../structures/node';

/**
 * GPU memory for pages: the stored and the synthesized budgets of the desktop, in MiB. The feature masks
 * take their share of the synthesized budget; a tier holds its share of the pages (`terrainShare`). A shortage of
 * synthesized pages leaves out the farthest pages of the finest level, and their parents draw in their place: the
 * desktop's pool holds what a frame wants at the least range, whichever way it looks.
 */
const BUDGET: Record<Kind, number> = { stored: 104 * 2 ** 20, synth: 67 * 2 ** 20 };
/**
 * Feature masks of the near pages, 4 bytes per texel: 32 MiB of the synthesized budget. The views of
 * the test box draw up to 106 near pages with features, and every one of them needs its mask: a
 * page without one draws its roads unpainted. Each mask also has its paint (32 MiB in all)
 * and its moves (8 MiB): 40 MiB more, outside both budgets.
 */
const MASKS = 128, MASK_BYTES = PAGE * PAGE * MASKS * 4;
/** 16-bit heights. */
const PAGE_BYTES = PAGE * PAGE * 2;
/** The synthesized pages of the pool. */
export const SYNTH_PAGES = Math.floor((BUDGET.synth - MASK_BYTES) / PAGE_BYTES);
/** Per mask, the snaps of its page's 64 × 64 mesh vertices, 4 bytes each, as `snaps` in features.wgsl. */
const SNAP_BYTES = (PAGE / 4) ** 2 * 4;
/** Boxes in the terrain's holes at most: the portals' boxes and the parts', several to a part. */
const MAX_HOLES = 64;
/** Nodes drawn per frame at most. */
const MAX_NODES = 4096;
/** The grid cell that a level has at the far end of its range, in pixels. */
const CELL_PIXELS = 4;
/** Heights that a node of unknown range may have, and the margin about a known range: micro-relief and bicubic overshoot. */
const ANY_HEIGHT: [number, number] = [-500, 9000];
const MARGIN = 50;
/** Pages per texture array layer: 8 × 8, so a device with the least layers that WebGPU allows holds every pool. */
const LAYER_PAGES = 64;
/** Points of a check at most. */
const CHECKS = 64;
/** The probe reads the eye and four points this many metres east, west, north and south of it, for the slope. */
const PROBE_STEP = 1;
/**
 * The probe runs again when the eye's height above the ground moves more than this many metres from that of the
 * last probe. The probe's answer sets that height, and the height moves the answer through the morph of `lod`
 * (drawn-height.wgsl) by at most D / (morph · above · ln 2) per metre for a gap D between two levels. The eye's
 * point morphs only above the start of the finest level's band, range · 2^−(18 + morph): 3.3 level-18 nodes on
 * the phone, at least 166 m up to 71° N, where the bound is 0.06 D. At a walk's eye height the point lies on the
 * finest level's plateau and the answer does not move. So repeated probes converge; float rounding then leaves a
 * last swing of one step. The band ends it: 1 cm is 20
 * times the float32 step of a ground height below 8,192 m (at most 0.5 mm), and no change that a view shows.
 */
const PROBE_ABOVE_M = 0.01;
const READBACKS = 3;
/** Bytes of `Surface` and `Job` in the WGSL, and of a node instance. */
const SURFACE_BYTES = 432, JOB_BYTES = 24, STAMP_JOB_BYTES = 32, NODE_BYTES = 16;
/** A stamp job whose base is the synthesized page in `out`, as SYNTHESIZED in stamp.wgsl. */
export const SYNTHESIZED = 0xffffffff;
/** Audit samples per run at most, words per sample, and words of results, as in audit.wgsl. */
const SAMPLES = 2 ** 18, SAMPLE_WORDS = 12, COUNTS = 45, FOUND = 64;
/** Cells per strip of the grid's index order. */
const STRIP = 8;
const GRID_INDICES = gridIndices();

/** What the terrain draws from: the eye, its height above the ground, and the camera. */
export interface View {
    lonLat: [number, number];
    /** Metres above the ground; over an unknown ground, the pose's height. */
    above: number;
    /** Metres above sea level, when known. */
    z?: number;
    viewProj: Float32Array;
    /** Pixels of the render target's height. */
    pixels: number;
    /** The horizontal view direction in world units (x east, y south); undefined when the view looks nearly straight down or up. */
    ahead?: [number, number];
}

export interface TerrainStats {
    nodes: number;
    triangles: number;
    /** Milliseconds of the CPU selection in the last frame. */
    selection: number;
    resident: Record<Kind, number>;
    capacity: Record<Kind, number>;
    /** 0 is the best; each step draws coarser to stay in the pools. */
    quality: number;
    /** Per level, the pages that the last frame left out: they found no room in their pool. */
    left: number[];
    /** The stamp jobs of the last frame: heights on near pages, heights on coarser pages (lakes), and masks only. */
    jobs: { near: number; coarse: number; masks: number };
    /** Masks in use. */
    masks: number;
    /** Water and structure meshes of the last frame that did not fit in their pools. */
    waterDropped: number;
    structuresDropped: number;
    /** How often the stamp workers hit a limit of a node's stamps: it left a primitive out, or took a cell origin near a shore. */
    stampLimits: number;
    /** The records on the device, and the meshes near the eye. */
    records: RecordsStats;
    pieces: PiecesStats;
}

/** What the audit counts, as audit.wgsl does. */
export interface Audit {
    /**
     * Per check: samples checked, violations, misses in a conflict, misses within the reach of a junction,
     * where the simple profiles of the bake meet, and the largest error elsewhere and at a junction in metres.
     */
    checks: Record<'crossFall' | 'roadHeight' | 'inWater' | 'onBank' | 'shoreSide' | 'underDeck', { checked: number; violations: number; conflicts: number; junctions: number; largest: number; junctionLargest: number }>;
    /** Lakes of the frame's feature tiles, and those with more than one level. */
    levels: { lakes: number; mixed: number };
    /** Rivers of the frame's feature tiles, and those whose level rises downstream. */
    rivers: { checked: number; rising: number };
    apron: { checked: number; differ: number };
    /** The first violations: kind, level, the point in LOD space, drawnHeight and the expected height. */
    found: { kind: number; level: number; s: [number, number]; drawn: number; expected: number; detail: number }[];
}

interface Resources extends Pipelines {
    gpu: Gpu;
    heights: GPUTexture;
    mask: GPUTexture;
    masks: GPUBuffer;
    snaps: GPUTexture;
    /** The records, and per mask their paint and the move of their heights (stamp.wgsl). */
    model: GPUTexture;
    paint: GPUTexture;
    moved: GPUTexture;
    stampJobs: GPUBuffer;
    stampData: GPUBuffer;
    /** Two words per texel of each stamp job, from `stamp` for `stamp_heights` (stamp.wgsl). */
    lookups: GPUBuffer;
    profiles: GPUBuffer;
    surface: GPUBuffer;
    map: GPUBuffer;
    scales: GPUBuffer;
    nodes: GPUBuffer;
    holes: GPUBuffer;
    /** The cells whose meshes draw, as plan/cells.wgsl reads them. */
    cells: GPUBuffer;
    synthJobs: GPUBuffer;
    synthOut: GPUBuffer;
    extent: GPUBuffer;
    codes: GPUBuffer;
    indices: GPUBuffer;
    points: GPUBuffer;
    probed: GPUBuffer;
    readbacks: GPUBuffer[];
    surfaceGroup: GPUBindGroup;
    meshGroup: GPUBindGroup;
    synthGroup: GPUBindGroup;
    quantizeGroup: GPUBindGroup;
    probeGroup: GPUBindGroup;
    /** The frame uniform as storage, for `clampEye`. */
    eyeGroup: GPUBindGroup;
    stampGroup: GPUBindGroup;
    snapGroup: GPUBindGroup;
    featureGroup: GPUBindGroup;
    emptyGroup: GPUBindGroup;
    /** The draw of the nodes with a tunnel's portal, after `attachParts`: until then they draw without their hole. */
    holedMesh?: GPURenderPipeline;
    /** The pipelines that colour the terrain once per pixel, after `attachParts`. */
    once?: Awaited<ReturnType<typeof oncePipelines>>;
}

/**
 * The rank of a stamp wish in the order of the stamp workers (Stamps.send), and with `meshes` of an owner node's structure
 * job: the `first` wishes, then the others, each by its metres from the eye. A structure job is never first: the view
 * about the eye does not wait for it.
 */
export const stampRank = (first: boolean, metres: number, meshes = false): number => (first && !meshes ? 0 : NO_LIMIT) + metres;

/** A page can paint the approaches while its mesh builds once the local structures or roadside models arrive. */
export function pageWaits(node: Node, records: Pick<Records, 'waits' | 'meshComing'>, pieces: Pick<Pieces, 'level' | 'ready'>, stamps: Pick<Stamps, 'known'>): boolean {
    if (records.waits(node)) return true;
    if (node.level !== pieces.level) return false;
    const cell = cellOf(node);
    if (!records.meshComing(cell) && pieces.ready(cell) !== false) return false;
    const meshes = stamps.known(ownerOf(node))?.meshes;
    return !meshes?.far.structures && !meshes?.points;
}

/**
 * The terrain: CDLOD by distance over pages of the stored terrain and of
 * levels synthesized below it, in fixed pools. One instanced grid mesh draws every node.
 */
export class Terrain {
    readonly pages: Pages;
    readonly stamps: Stamps;
    /** Whether the last frame draws other content than the frame before it: new pages, masks, nodes or water. */
    newContent = false;
    /** The metres on the ground from the eye to the nearest page whose heights the last frame changed, 0 for new structures: casters stand on them. */
    reshaped = Infinity;
    private readonly water: Water;
    private readonly structures: Structures;
    /** Whether the first view about the eye is drawn: until then the plan's debug build would take its share of the CPU. */
    private planFree = false;
    /** The ground plan's debug draw. */
    readonly plan: Plan;
    /** The records that shape and paint the ways, and the meshes near the eye. */
    private readonly records: Records;
    private readonly strokes: Strokes;
    private readonly pieces: Pieces;
    /** The meshes' attach, which `attach` starts: they draw the view about the eye, so they compile beside the first frame. */
    private piecesAttached?: Promise<void>;
    /**
     * The probed ground under the eye at `lonLat`: NaN where no level knows it, a slope of 0 where no
     * level knows a point about it, and the frame that it comes from.
     */
    ground?: { height: number; slope: [number, number]; lonLat: [number, number]; frame: number };
    private resources?: Resources;
    private readonly bounds: [number, number, number, number];
    private readonly lod: Budget['lod'];
    private nodes: Node[] = [];
    /** The first drawn nodes that hold a tunnel's portal: they draw with its hole. */
    private holed = 0;
    /** The first drawn nodes, with the holed ones, that draw the detail of the look (DETAIL of look.wgsl). */
    private detailed = 0;
    /** The portals' boxes of those nodes, as BOX words per box. */
    private boxes: Float64Array[] = [];
    private wantedNodes: Node[] = [];
    private work?: Work;
    private jobs = { near: 0, coarse: 0, masks: 0 };
    private anchor?: Anchor;
    /** The quality, its calm frames, and whether it holds until the camera moves (stepQuality). */
    private quality = 0;
    private calm = 0;
    private held = false;
    private selection = 0;
    private frameNumber = 0;
    private probing = 0;
    /** Whether each selected node within NEAR_M, and within EYE_M, drew its own page in the last frame, with its road paint. */
    private nearDrawn = false;
    private eyeDrawn = false;
    /**
     * The state that the last probe read and its height above the ground, what the probe reads of the pages
     * (`probeKey`), a count of the frames that changed it and the last of those frames.
     */
    private probed = '';
    private probedAbove = NaN;
    private probeReads = '';
    private changes = 0;
    private changedAt = 0;
    private above = 0;
    private lonLat: [number, number] = [0, 0];
    /** The camera of the last frame, for the audit: only what the frame shows counts. */
    private seen?: { viewProj: Float32Array; z: number; forward: Float64Array };
    /** The frame's uniform, and the picture of what each pixel sees of the terrain, of the targets' `version`. */
    private frameUniform?: GPUBuffer;
    private picture?: { texture: GPUTexture; mark: GPUTexture; version: number; group: GPUBindGroup };
    /** The anchor and the view projection of the last frame: the pages rank with a margin while they change. */
    private camera: number[] = [];
    private floor = 0;
    private instances = new Int32Array(0);
    /** The road and path profiles, as stamp-core.wgsl reads them. */
    private readonly profileTable: Float32Array<ArrayBuffer>;

    /**
     * An abort of `stop` ends the stamp workers; `budget` sizes the page pools and the loads;
     * `finest` caps the finest level (a debug option). The stamps read the nodes that `baked` holds. `cache` names the data of
     * the tiles and the versions of the stamp code and of the plan's input preparation, under which the nodes' stamps and the
     * plan's cells are cached on the device.
     */
    constructor(private readonly frame: Frame, source: TerrainSource, features: FeatureTiles | undefined, bounds: Bounds, private readonly changed: () => void, stop: AbortSignal, budget: Budget, private readonly finest = FINEST, baked?: BakedNodes, cache?: { release: string; version: string; plan: string }) {
        const [west, north] = worldPixel([bounds[0], bounds[3]], UNITS), [east, south] = worldPixel([bounds[2], bounds[1]], UNITS);
        this.bounds = [west, north, east, south];
        this.lod = budget.lod;
        // Whole layers inside the two budgets; the synthesized pool takes its share, the stored pool the rest.
        const pages = Math.floor((BUDGET.stored + BUDGET.synth - MASK_BYTES) / PAGE_BYTES / LAYER_PAGES) * LAYER_PAGES;
        this.profileTable = profileTable();
        this.stamps = new Stamps(features, changed, stop, baked, cache, budget);
        this.plan = new Plan(features, (z, x, y) => this.pages.body(z, x, y), this.bounds, changed, stop, budget);
        this.water = new Water(this.stamps);
        this.structures = new Structures(this.stamps);
        const pieces = this.pieces = new Pieces(node => this.stamps.get(node));
        const records = this.records = new Records(features, (z, x, y) => this.pages.body(z, x, y), changed, stop, mesh => pieces.add(mesh.node, mesh.bytes, mesh.block, mesh.mouths), node => pieces.remove(node), cache && { release: cache.release, version: cache.plan }, budget);
        const waits = (node: Node) => pageWaits(node, records, pieces, this.stamps);
        const stamps = { get: (node: Node) => (waits(node) ? undefined : this.stamps.get(node)), known: (node: Node) => (waits(node) ? undefined : this.stamps.known(node)), ways: (node: Node) => records.source(node) };
        this.strokes = new Strokes(budget.strokeTiles);
        this.pages = new Pages(source, { stored: Math.round(budget.terrainShare * (pages - SYNTH_PAGES)), synth: Math.round(budget.terrainShare * SYNTH_PAGES) }, this.bounds, changed, stamps, MASKS, budget);
    }

    /** No page loads, and the meshes are not waiting out the CALM frames that follow a rest (`Pieces.returning`). */
    get idle(): boolean {
        return this.pages.idle && this.calm > 0 && this.probing === 0 && !this.pieces.returning;
    }

    /** The feature tiles that failed. */
    get failed(): number {
        return this.stamps.failed;
    }

    /** Whether feature tiles, which carry the structure meshes, records or meshes are on their way. The view about the eye waits for none. */
    get meshesLoading(): boolean {
        return this.stamps.loading || (this.plan.debug && this.plan.loading) || this.records.loading || this.pieces.loading;
    }

    /**
     * Whether the near field draws its final heights: each selected node within NEAR_M draws its own
     * page with its stamps and masks, and the probe under the eye ran after the last change of what it
     * reads.
     */
    get near(): boolean {
        return this.nearDrawn && !!this.ground && this.ground.frame >= this.changedAt;
    }

    /** `near` within EYE_M of the eye. */
    get eye(): boolean {
        return this.eyeDrawn && !!this.ground && this.ground.frame >= this.changedAt;
    }

    /** Whether each drawn node of `near` has the road paint of its mask where the mask pool reaches it. */
    private painted(nodes: Node[], near: Set<string>, anchor: Anchor): boolean {
        return nodes.every(node => {
            const page = this.pages.pages.get(key(node));
            return !near.has(key(node)) || page?.drawn === undefined || node.level < NEAR || page.mask !== undefined || !this.stamps.known(node)?.mask
                || distances({ anchor, above: 0 }, node)[0] >= this.pages.maskReach;
        });
    }

    /** True while the terrain needs frames that no tile load, feature tile or probe will ask for. */
    get working(): boolean {
        // A frame that changed nothing while feature tiles are on their way waits for them. A still view takes the frame after a
        // quality step, in which a finer quality is tried (stepQuality). Only frames count the calm that brings the meshes back, so
        // a still view goes on until they do.
        return (!this.pages.idle && this.pages.loads === 0 && (this.newContent || !this.stamps.loading)) || this.calm === 0 || this.pieces.returning;
    }

    /** A new view: a probe from before it never sets the ground. */
    forget(): void {
        this.ground = undefined;
        this.floor = this.frameNumber;
    }

    /** Nodes drawn in the last frame. */
    get drawn(): number {
        return this.nodes.length;
    }

    get stats(): TerrainStats {
        const resident = { stored: 0, synth: 0 };
        let masks = 0;
        for (const page of this.pages.pages.values()) {
            if (page.ready) resident[page.kind] += page.copy === undefined ? 1 : 2;
            if (page.mask !== undefined) masks++;
        }
        return {
            nodes: this.nodes.length, triangles: 2 * GRID * GRID * this.nodes.length, selection: this.selection, resident, capacity: { ...this.pages.capacity }, quality: this.quality, left: [...this.pages.left],
            jobs: this.jobs, masks, waterDropped: this.water.dropped, structuresDropped: this.structures.dropped, stampLimits: this.stamps.limits,
            records: this.records.stats, pieces: this.pieces.stats,
        };
    }

    /** The nodes that the last frame drew and wanted, the nodes whose drawn heights it changed, and the LOD map windows. */
    get selected(): { drawn: Node[]; wanted: Node[]; arrived: Node[]; origins: [number, number][] } {
        return { drawn: this.nodes, wanted: this.wantedNodes, arrived: this.work?.fresh.map(page => page.node) ?? [], origins: this.work?.origins ?? [] };
    }

    /** Encodes the heights of the structures' anchors into a compute pass of the frame. */
    encodeAnchors(pass: GPUComputePassEncoder): void {
        const r = this.resources;
        if (r) this.structures.encode(pass, r.surfaceGroup, r.featureGroup);
    }

    /** The models on the surface of the kinds of the drawn nodes, a list per node. */
    get kindPoints(): Uint32Array[] {
        return this.structures.points;
    }

    /** A new walk takes the highest floor directly at the point. In motion, stay in the given height range. */
    floorAt(lonLat: [number, number], low: number, high?: number, ground?: number): number | undefined {
        return this.structures.floor(...worldPixel(lonLat, UNITS), low, high, ground);
    }

    /** The drawn surface's pages for other passes: group 1 of the terrain. drawn_height reads the feature mask of group 3 too. */
    get surface(): GPUBindGroup | undefined {
        return this.resources?.surfaceGroup;
    }

    /** The feature mask for other passes: group 3 of the terrain, which drawn_height reads. */
    get features(): GPUBindGroup | undefined {
        return this.resources?.featureGroup;
    }

    /** The boxes of the tunnels' portals and parts near the eye, as `holes` of terrain.wgsl reads them. */
    get holes(): GPUBuffer | undefined {
        return this.resources?.holes;
    }

    /**
     * Takes the pools and the pipelines of the first frame on a device. A new device gets every page
     * again, from the kept tile bodies. The meshes' pipelines start once `first`, the first frames' pipelines, resolves
     * (Pieces.attach).
     */
    async attach(gpu: Gpu, frameUniform: GPUBuffer, first: Promise<unknown>): Promise<void> {
        this.frameUniform = frameUniform;
        this.picture = undefined;
        // Blocks go to a device only once it has resources: the cells built before the first attach upload at its first frame.
        if (this.resources) this.records.lost();
        this.resources = undefined;
        this.pages.lost();
        const { device } = gpu, pages = this.pages.capacity.stored + this.pages.capacity.synth;
        const layers = Math.ceil(pages / LAYER_PAGES), side = PAGE * Math.sqrt(LAYER_PAGES);
        const texels = PAGE * PAGE;
        // COPY_SRC for the determinism check's reads (`hashes`).
        const usage = GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST | GPUTextureUsage.COPY_SRC;
        const heights = gpu.texture('pages', { size: [side, side, layers], format: 'r16uint', usage }, layers * side * side * 2);
        // The masks: written by the stamp pass, read by the shaders that draw.
        const mask = gpu.texture('features', {
            size: [side, Math.ceil(Math.min(MASKS, LAYER_PAGES) / 8) * PAGE, Math.ceil(MASKS / LAYER_PAGES)], format: 'rgba8unorm', usage: GPUTextureUsage.STORAGE_BINDING | GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_SRC,
        }, MASK_BYTES);
        const snaps = gpu.texture('features', {
            size: [PAGE / 4, PAGE / 4, MASKS], format: 'r32uint', usage: GPUTextureUsage.STORAGE_BINDING | GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_SRC,
        }, MASKS * SNAP_BYTES);
        // The records, the paint of each mask in the mask's format, and the move of the heights, four texels of a row in one texel.
        const written = GPUTextureUsage.STORAGE_BINDING | GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_SRC;
        const model = gpu.texture('records', { size: [MODEL_ROW, this.records.rows], format: 'r32uint', usage }, MODEL_ROW * this.records.rows * 4);
        const paint = gpu.texture('features', { size: [mask.width, mask.height, mask.depthOrArrayLayers], format: 'rgba8unorm', usage: written }, MASK_BYTES);
        const moved = gpu.texture('features', { size: [mask.width / 4, mask.height, mask.depthOrArrayLayers], format: 'rgba8unorm', usage: written }, MASK_BYTES / 4);
        const storage = GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST;
        const r: Omit<Resources, keyof Pipelines | 'holedMesh' | 'surfaceGroup' | 'meshGroup' | 'synthGroup' | 'quantizeGroup' | 'probeGroup' | 'eyeGroup' | 'stampGroup' | 'snapGroup' | 'featureGroup' | 'emptyGroup'> = {
            gpu, heights,
            mask, snaps, model, paint, moved,
            masks: gpu.buffer('features', (1 + pages) * 4, storage),
            stampJobs: gpu.buffer('compute', ARRIVALS * STAMP_JOB_BYTES, storage),
            stampData: gpu.buffer('compute', STAMP_WORDS * 4, storage),
            lookups: gpu.buffer('compute', ARRIVALS * texels * 8, GPUBufferUsage.STORAGE),
            profiles: gpu.buffer('compute', this.profileTable.byteLength, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST),
            surface: gpu.buffer('terrain', SURFACE_BYTES, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST),
            map: gpu.buffer('terrain', (FINEST + 1) * MAP * MAP * 4, storage),
            scales: gpu.buffer('terrain', pages * 8, storage | GPUBufferUsage.COPY_SRC),
            nodes: gpu.buffer('terrain', MAX_NODES * NODE_BYTES, storage),
            holes: gpu.buffer('terrain', (1 + 4 * MAX_HOLES) * 16, storage),
            cells: gpu.buffer('plan', CELLS_BYTES, storage),
            synthJobs: gpu.buffer('compute', ARRIVALS * JOB_BYTES, storage),
            synthOut: gpu.buffer('compute', ARRIVALS * texels * 4, GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC),
            extent: gpu.buffer('compute', ARRIVALS * 8, storage),
            codes: gpu.buffer('compute', ARRIVALS * texels * 2, GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC),
            indices: gpu.buffer('terrain', GRID_INDICES.byteLength, GPUBufferUsage.INDEX | GPUBufferUsage.COPY_DST),
            // The eye and four points about it, for the slope.
            points: gpu.buffer('probe', 40, storage),
            probed: gpu.buffer('probe', 20, GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC),
            readbacks: Array.from({ length: READBACKS }, () => gpu.buffer('probe', 20, GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST)),
        };
        device.queue.writeBuffer(r.indices, 0, GRID_INDICES);
        device.queue.writeBuffer(r.profiles, 0, this.profileTable);
        device.queue.writeBuffer(r.scales, 0, new Float32Array(2 * pages).fill(1));

        const L = gpu.once(terrainLayouts), { surface: surfaceLayout, features: featureLayout } = gpu.once(layouts), pipelines = await gpu.once(terrainPipelines), strokes = this.strokes.attach(gpu, model, pipelines.strokes);
        const group = (layout: GPUBindGroupLayout, resources: GPUBindingResource[]) => device.createBindGroup({ layout, entries: resources.map((resource, binding) => ({ binding, resource })) });
        const view = (texture: GPUTexture) => texture.createView({ dimension: '2d-array' });
        // No mask yet, and a reach of the paint that no view meets.
        device.queue.writeBuffer(r.masks, 0, new Float32Array(1 + pages).fill(NO_LIMIT, 0, 1));
        this.resources = {
            ...r, ...pipelines,
            stampGroup: device.createBindGroup({
                layout: L.stamp, entries: [
                    ...[{ buffer: r.stampJobs }, { buffer: r.stampData }, { buffer: r.synthOut }, { buffer: r.extent }, { buffer: r.profiles }, view(r.mask)].map((resource, binding) => ({ binding, resource })),
                    { binding: 8, resource: r.model.createView() }, { binding: 9, resource: view(r.paint) }, { binding: 10, resource: view(r.moved) }, { binding: 11, resource: { buffer: r.lookups } },
                    ...strokes.map((resource, k) => ({ binding: 12 + k, resource })), { binding: 17, resource: { buffer: this.strokes.tiles! } },
                ],
            }),
            snapGroup: device.createBindGroup({
                layout: L.snap, entries: [{ binding: 0, resource: { buffer: r.stampJobs } }, { binding: 2, resource: { buffer: r.synthOut } }, { binding: 4, resource: { buffer: r.profiles } }, { binding: 6, resource: view(r.mask) }, { binding: 7, resource: view(r.snaps) }],
            }),
            featureGroup: group(featureLayout, [{ buffer: r.masks }, view(r.mask), view(r.snaps), view(r.paint), view(r.moved)]),
            emptyGroup: group(L.empty, []),
            surfaceGroup: group(surfaceLayout, [{ buffer: r.surface }, { buffer: r.map }, heights.createView({ dimension: '2d-array' }), { buffer: r.scales }, device.createSampler()]),
            meshGroup: group(L.mesh, [{ buffer: frameUniform }, { buffer: r.nodes }, { buffer: r.holes }, { buffer: r.cells }]),
            synthGroup: group(L.job, [{ buffer: r.synthJobs }, { buffer: r.synthOut }, { buffer: r.extent }]),
            quantizeGroup: group(L.quantize, [{ buffer: r.synthJobs }, { buffer: r.synthOut }, { buffer: r.extent }, { buffer: r.codes }, { buffer: r.scales }]),
            probeGroup: group(L.probe, [{ buffer: r.points }, { buffer: r.probed }]),
            eyeGroup: device.createBindGroup({ layout: L.eye, entries: [{ binding: 2, resource: { buffer: frameUniform } }] }),
        };
        this.piecesAttached = this.pieces.attach(gpu, frameUniform, r.cells, r.holes, model, r.profiles, first);
        // `attachParts` reports a failure.
        this.piecesAttached.catch(() => {});
    }

    /**
     * Takes the water, the structures and the holes of the tunnels' portals on the device of `attach`:
     * they draw once compiled. `frames` are the frame uniforms of the eye's view and of the sun's, whose
     * casters draw into the shadow map. It also waits for the meshes that `attach` started.
     */
    async attachParts(frames: GPUBuffer[]): Promise<void> {
        const r = this.resources!;
        await Promise.all([
            this.water.attach(r.gpu, frames[0], r.nodes, r.cells), this.structures.attach(r.gpu, frames, r.holes, r.cells), this.piecesAttached,
            r.gpu.once(holedPipeline).then(pipeline => void (r.holedMesh = pipeline)),
            r.gpu.once(oncePipelines).then(once => void (r.once = once)),
        ]);
        this.pieces.castWith(frames[1]);
    }

    /**
     * Selects the nodes for a view and takes the pages that they want, and the pages of `reads`, which
     * the ground's relief reads. A page that finds no room in its pool is left out, the finest and
     * farthest first (Pages.fit), and the coarser page draws in its place; the quality goes down only
     * as `stepQuality` has it. Before `attach` it only asks for the records and the stamps of the meshes,
     * so that their workers start before the device draws.
     */
    update(view: View, reads: Node[] = []): void {
        const r = this.resources;
        const anchor = anchorAt(...view.lonLat), eye = { anchor, above: view.above };
        const quality = this.quality, rule = this.rule(eye, view.pixels, quality);
        const forward = renderMap(this.frame, anchor);
        const start = performance.now();
        const { nodes, wanted } = select(rule, this.bounds, node => this.visible(node, eye, forward, view));
        this.selection = performance.now() - start;
        // Below COARSEST_MESH the meshes rest: their cells stay, but build after the target and wish for no stamp.
        const meshes = meshCells(rule, eye), resting = rule.finest < COARSEST_MESH, ground = { anchor, above: 0 };
        const ex = anchor.whole[0] + anchor.part[0], ey = anchor.whole[1] + anchor.part[1];
        this.records.update(nearCells(wanted, ground), meshes, resting, node => distances(ground, node)[0], { level: CELL_LEVEL, x: Math.floor(ex / size(CELL_LEVEL)), y: Math.floor(ey / size(CELL_LEVEL)) });
        for (const cell of this.records.takeChanged()) this.pages.restamp(cell);
        const restamped = this.stamps.takeRestamped();
        for (const node of restamped) this.pages.unstampNode(node);
        this.pieces.restamp(restamped);
        if (!r) return this.sendStamps(resting ? [] : meshes, eye, forward, view);
        this.frameNumber++;
        const far = (node: Node) => Math.hypot((node.x + 0.5) * size(node.level) - ex, (node.y + 0.5) * size(node.level) - ey) / size(node.level);
        const order = (a: Node, b: Node) => a.level - b.level || far(a) - far(b), keys = new Set(wanted.map(key));
        // The ground takes the selection alone: with its own reads it would want the ground of coarser and coarser pages.
        this.wantedNodes = wanted.sort(order);
        const field = (metres: number) => nodes.filter(node => distances({ anchor, above: 0 }, node)[0] <= metres);
        const nearField = new Set(field(NEAR_M).map(key));
        // The eye field: its nodes and the parents that they morph toward.
        const eyeField = new Set(field(EYE_M).flatMap(({ level, x, y }) => [key({ level, x, y }), key({ level: level - 1, x: x >> 1, y: y >> 1 })]).filter(name => keys.has(name)));
        const camera = [...anchor.whole, ...anchor.part, ...view.viewProj], moving = camera.some((v, i) => v !== this.camera[i]);
        this.camera = camera;
        const work = this.pages.update([...wanted, ...reads.filter(node => !keys.has(key(node)))].sort(order), anchor, nearField, eyeField, moving);
        // After the update, so that a page draws in the frame that it arrives in. The nodes that draw the
        // detail of the look come first, those with a tunnel's portal first of all, with its hole. A node
        // coarser than NEAR draws without the detail only when its distance keeps it from splitting: the
        // option `finest` can make a coarser level the finest, under the eye. Each pipeline draws near to far,
        // so that a GPU without hidden-surface removal shades few hidden fragments.
        const drawn = nodes.slice(0, MAX_NODES).filter(node => this.pages.covers(node));
        const group = drawn.map(node => (node.level < Math.min(NEAR, rule.finest) ? 2 : this.stamps.known(node)?.portals ? 0 : 1)), near = drawn.map(node => distances(eye, node)[0]);
        this.boxes = drawn.flatMap((node, i) => (group[i] === 0 ? [this.stamps.known(node)!.portals!] : []));
        this.nodes = drawn.map((_, i) => i).sort((a, b) => group[a] - group[b] || near[a] - near[b]).map(i => drawn[i]);
        this.holed = group.filter(g => g === 0).length;
        this.detailed = group.filter(g => g < 2).length;
        const drawing = this.nodes.map(node => this.pages.drawing(node)!);
        const water = this.water.update(drawing);
        const structures = this.structures.update(this.nodes, { x: ex, y: ey, unit: anchor.unit });
        this.planFree ||= this.eye || this.pages.idle;
        // The plan builds only for its debug draw: the records' workers build every cell for the far look and the meshes.
        const planned = (this.plan.debug && this.plan.update({ x: ex, y: ey, unit: anchor.unit, above: view.above }, view.ahead, this.planFree)) || false;
        const records = this.records;
        // The corners read the drawn and the raw stored heights of the finest level and coarser: the LOD map changes with them.
        const meshed = this.pieces.update(rule, eye, node => records.block(node), (box, stored) => this.pages.reads(box, FINEST, stored), work.touched,
            node => this.visible(node, eye, forward, view), node => records.settled(node));
        // The slots per pool that the pages coarser than the meshes' levels need at a quality, from its own selection.
        const coarse = (quality: number) => this.pages.demand([...select(this.rule(eye, view.pixels, quality), this.bounds, node => this.visible(node, eye, forward, view)).wanted, ...reads],
            anchor, COARSEST_MESH);
        const short = this.pages.left.some((pages, level) => pages > 0 && level < COARSEST_MESH), { capacity } = this.pages;
        ({ quality: this.quality, calm: this.calm, held: this.held } = stepQuality({ quality: this.quality, calm: this.calm, held: this.held }, short, this.pages.missing === 0, moving,
            () => this.quality < qualitySteps(this.lod, view.pixels) && lowers(coarse(this.quality), coarse(this.quality + 1), capacity),
            () => fits(coarse(this.quality - 1), capacity)));
        // The level that the probe reads splits by the height of the last probe, as `encode` decides the next probe by it.
        const above = this.heldAbove(view.above), probeReads = this.probeKey(above === view.above ? rule : this.rule({ anchor, above }, view.pixels, quality), anchor);
        if (probeReads !== this.probeReads) {
            this.probeReads = probeReads;
            this.changes++;
            this.changedAt = this.frameNumber;
        }
        this.work = work;
        this.nearDrawn = this.pages.nearMissing === 0 && this.painted(nodes, nearField, anchor);
        this.eyeDrawn = this.pages.eyeMissing === 0 && this.painted(nodes, eyeField, anchor);
        this.jobs = { near: 0, coarse: 0, masks: 0 };
        for (const { page, mode } of work.stamps) this.jobs[!(mode & MODE.HEIGHTS) ? 'masks' : page.node.level >= NEAR ? 'near' : 'coarse']++;
        this.anchor = anchor;
        this.above = view.above;
        this.lonLat = view.lonLat;
        this.seen = view.z === undefined ? undefined : { viewProj: view.viewProj, z: view.z, forward };
        const level = { anchor, above: 0 }, pages = [...work.uploads, ...work.syntheses, ...work.stamps.filter(({ mode }) => mode & MODE.HEIGHTS)];
        this.reshaped = structures ? 0 : Math.min(...pages.map(({ page }) => distances(level, page.node)[0]));
        this.newContent = this.write(r, anchor, rule, forward, work, view.above) || water || structures || planned || meshed || !!(work.map || work.masks || work.uploads.length || work.syntheses.length || work.stamps.length);
        this.sendStamps(resting ? [] : meshes, eye, forward, view);
    }

    /**
     * One near-first order for the stamp workers: every wish within EYE_M and the nodes that the meshes in view read, then every
     * other wish and the structure jobs, each by its distance from the eye. The coarse pages over the eye count, as they draw until
     * the eye's own do. A mesh's nodes are wished for before it comes, so its corners need not wait; those of a mesh out of view
     * wait their turn.
     */
    private sendStamps(meshes: { node: Node }[], eye: { anchor: Anchor; above: number }, forward: Float64Array, view: View): void {
        const shown = new Set<string>(), hidden = new Set<string>(), level = { anchor: eye.anchor, above: 0 };
        for (const { node: cell } of meshes) {
            if (this.pieces.ready(cell)) continue;
            const nodes = this.visible(cell, eye, forward, view) ? shown : hidden;
            for (const node of stampNodes(cell)) {
                this.stamps.get(node);
                nodes.add(key(node));
            }
        }
        const first = (name: string, node: Node) => shown.has(name) || (!hidden.has(name) && distances(level, node)[0] <= EYE_M);
        this.stamps.send((node, meshes) => stampRank(first(key(node), node), distances(eye, node)[0], meshes));
    }

    /**
     * Encodes this frame's compute: the heights of synthesized pages, the stamps, and the probe under
     * the eye when the view or the pages changed. Call the returned function after the submit.
     */
    encode(encoder: GPUCommandEncoder, time: (pass: string) => GPUComputePassTimestampWrites | undefined = () => undefined): () => void {
        const r = this.resources, work = this.work;
        if (!r || !work) return () => {};
        const texels = PAGE * PAGE;
        if (work.syntheses.length) {
            const pass = encoder.beginComputePass({ label: 'synthesis' });
            pass.setPipeline(r.synthesize);
            pass.setBindGroup(0, r.synthGroup);
            pass.setBindGroup(1, r.surfaceGroup);
            pass.dispatchWorkgroups(PAGE / 8, PAGE / 8, work.syntheses.length);
            pass.end();
        }
        if (work.stamps.length) {
            this.strokes.encode(encoder, strokeJobs(work.stamps), time);
            const pass = encoder.beginComputePass({ label: 'stamp', timestampWrites: time('stamp') });
            pass.setPipeline(r.stamp);
            pass.setBindGroup(0, r.stampGroup);
            pass.setBindGroup(1, r.surfaceGroup);
            pass.dispatchWorkgroups(PAGE / 8, PAGE / 8, work.stamps.length);
            pass.setPipeline(r.stampHeights);
            pass.dispatchWorkgroups(PAGE / 8, PAGE / 8, work.stamps.length);
            // The snaps of the mesh vertices, from the masks just written: one vertex per 4 × 4 texels.
            pass.setPipeline(r.snap);
            pass.setBindGroup(0, r.snapGroup);
            pass.dispatchWorkgroups(PAGE / 32, PAGE / 32, work.stamps.length);
            pass.end();
        }
        // The heights of page k of `out` go to its layer: the syntheses, then the stamped copies of stored pages.
        const targets = [...work.syntheses.map(({ page }) => page.slot), ...copies(work).map(({ target }) => target)];
        if (targets.length) {
            const quantize = encoder.beginComputePass({ label: 'quantize' });
            quantize.setPipeline(r.quantize);
            quantize.setBindGroup(0, r.quantizeGroup);
            quantize.dispatchWorkgroups(PAGE / 16, PAGE / 8, targets.length);
            quantize.end();
            targets.forEach((slot, k) => encoder.copyBufferToTexture(
                { buffer: r.codes, offset: k * texels * 2, bytesPerRow: PAGE * 2 },
                { texture: r.heights, origin: origin(slot) }, [PAGE, PAGE, 1]));
        }
        // After the pages: the meshes' corners read the stored pages and the records.
        if (this.anchor) this.pieces.encode(encoder, r.surfaceGroup, { anchor: this.anchor, above: this.above }, () => time('pieces'));
        const state = `${this.anchor?.whole}/${this.anchor?.part}/${this.quality}/${this.changes}`;
        const due = state !== this.probed || this.heldAbove(this.above) !== this.probedAbove;
        const readback = due ? r.readbacks.pop() : undefined;
        if (!readback) return () => {};
        this.probed = state;
        this.probedAbove = this.heldAbove(this.above);
        const probe = encoder.beginComputePass({ label: 'probe' });
        probe.setPipeline(r.probe);
        probe.setBindGroup(0, r.probeGroup);
        probe.setBindGroup(1, r.surfaceGroup);
        probe.setBindGroup(2, r.emptyGroup);
        probe.setBindGroup(3, r.featureGroup);
        probe.dispatchWorkgroups(1);
        probe.end();
        encoder.copyBufferToBuffer(r.probed, 0, readback, 0, 20);
        const frame = this.frameNumber, lonLat = this.lonLat;
        this.probing++;
        return () => readback.mapAsync(GPUMapMode.READ).then(() => {
            const [height, east, west, north, south] = new Float32Array(readback.getMappedRange());
            readback.unmap();
            r.readbacks.push(readback);
            const known = (h: number) => h > -1e29, step = 2 * PROBE_STEP, water = this.waterUnder(lonLat);
            // The eye stands on the water of a lake or the sea, not on its bed.
            const slope: [number, number] = [east, west, north, south].every(known) && water < height ? [(east - west) / step, (north - south) / step] : [0, 0];
            if (frame > this.floor && (!this.ground || frame > this.ground.frame)) this.ground = { height: known(height) ? Math.max(height, water) : NaN, slope, lonLat, frame };
        }, () => {}).finally(() => {
            this.probing--;
            this.changed();
        });
    }

    /** The level of the lakes and the sea at a point in the stamps of the page that draws there; -Infinity in none. */
    waterUnder(lonLat: [number, number]): number {
        const [x, y] = worldPixel(lonLat, UNITS), node = this.pages.drawing({ level: FINEST, x: Math.floor(x / size(FINEST)), y: Math.floor(y / size(FINEST)) });
        const data = node && this.stamps.known(node)?.data;
        return node && data ? waterAt(data, node, x, y) : -Infinity;
    }

    /**
     * Lifts the camera of the frame uniform above the drawn surface under the eye, after `encode` and
     * before every pass that reads the view projection (clamp_eye of probe.wgsl).
     */
    clampEye(encoder: GPUCommandEncoder): void {
        const r = this.resources;
        if (!r) return;
        const pass = encoder.beginComputePass({ label: 'eye' });
        pass.setPipeline(r.clampEye);
        pass.setBindGroup(0, r.eyeGroup);
        pass.setBindGroup(1, r.surfaceGroup);
        pass.setBindGroup(2, r.emptyGroup);
        pass.setBindGroup(3, r.featureGroup);
        pass.dispatchWorkgroups(1);
        pass.end();
    }

    /** Draws the structures and the ground plan's storeys into the shadow map (light/shadow.ts) as casters. */
    cast(pass: GPURenderPassEncoder): void {
        const r = this.resources;
        if (!r) return;
        this.structures.cast(pass, r.surfaceGroup, r.featureGroup);
        this.pieces.cast(pass, r.surfaceGroup, r.emptyGroup, r.featureGroup);
    }

    /** Before `draw`: the last frame that drew, for the water's mirror image (Water.mirror). */
    mirror(targets: Targets, last?: LastPicture): void {
        this.water.mirror(targets, last);
    }

    /**
     * With `owned` (the debug view), only the meshes and the terrain draw. `part` draws what comes before the nodes
     * ('under') or after them ('over') and leaves the nodes to `once`.
     */
    draw(pass: GPURenderPassEncoder, ground: GPUBindGroup, owned = false, part: 'all' | 'under' | 'over' = 'all'): void {
        const r = this.resources;
        if (!r || !this.nodes.length) return;
        // Before the terrain: the terrain that they hide fails the depth test, also on a GPU without
        // hidden-surface removal, where the draw order decides what early-Z rejects. The structures and
        // the pieces that fade (CUT) can discard: a GPU shades each of their pixels that passes the
        // depth test, and with hidden-surface removal also the water drawn before them under them. So
        // the lakes and the seas, whose beds lie under the pieces near a shore, come first, and the
        // river areas, which bridges and the pieces cross in a town, after them. The ribbons blend
        // over the terrain.
        if (part !== 'over') {
            if (!owned) this.water.draw(pass, r.surfaceGroup, ground, r.featureGroup, ['lakes', 'seas']);
            if (!owned) this.structures.draw(pass, r.surfaceGroup, ground, r.featureGroup);
            this.pieces.draw(pass, r.surfaceGroup, ground, r.featureGroup);
            if (!owned) this.water.draw(pass, r.surfaceGroup, ground, r.featureGroup, ['areas']);
        }
        if (part === 'all') this.meshes(pass, ground, r.holedMesh ?? r.mesh, r.mesh, r.farMesh);
        if (part !== 'under' && !owned) this.water.draw(pass, r.surfaceGroup, ground, r.featureGroup, ['ribbons']);
    }

    /** Draws the nodes: those with a portal, the other near ones and the far ones, each with its pipeline. */
    private meshes(pass: GPURenderPassEncoder, ground: GPUBindGroup, holedMesh: GPURenderPipeline, mesh: GPURenderPipeline, farMesh: GPURenderPipeline): void {
        const r = this.resources!, { detailed, holed } = this;
        pass.setBindGroup(0, r.meshGroup);
        pass.setBindGroup(1, r.surfaceGroup);
        pass.setBindGroup(2, ground);
        pass.setBindGroup(3, r.featureGroup);
        pass.setIndexBuffer(r.indices, 'uint16');
        pass.setPipeline(holedMesh);
        if (holed) pass.drawIndexed(GRID_INDICES.length, holed);
        pass.setPipeline(mesh);
        if (detailed > holed) pass.drawIndexed(GRID_INDICES.length, detailed - holed, 0, 0, holed);
        pass.setPipeline(farMesh);
        if (detailed < this.nodes.length) pass.drawIndexed(GRID_INDICES.length, this.nodes.length - detailed, 0, 0, detailed);
    }

    /** Whether `once` can draw the nodes. */
    get sees(): boolean {
        return !!this.resources?.once && this.nodes.length > 0 && !!this.frameUniform;
    }

    /**
     * Draws the nodes and colours them once per pixel, in three passes of its own between the frame's. The first
     * draws them into a picture of what each pixel sees of the terrain (visible_main of terrain.wgsl) and into the
     * frame's depth: it runs after all that draws before the nodes, so the picture holds only the ground that nothing
     * hides. The second writes each pixel's mark into a depth of its own, and the third colours the pixels of each mark
     * at the points that the frame's depth gives (once.wgsl). `writes` gives the timestamps of a pass by its name.
     */
    once(encoder: GPUCommandEncoder, targets: Targets, [width, height]: number[], ground: GPUBindGroup, writes: (pass: string) => GPURenderPassTimestampWrites | undefined): void {
        const r = this.resources, once = r?.once;
        if (!r || !once || !this.sees || !targets.scene || !targets.depth || !this.frameUniform) return;
        if (this.picture?.version !== targets.version) {
            if (this.picture) {
                r.gpu.destroy('terrain seen', this.picture.texture);
                r.gpu.destroy('terrain seen', this.picture.mark);
            }
            const size = [targets.scene.width, targets.scene.height];
            const texture = r.gpu.texture('terrain seen', { size, format: SEEN, usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.TEXTURE_BINDING }, size[0] * size[1]);
            const mark = r.gpu.texture('terrain seen', { size, format: MARK, usage: GPUTextureUsage.RENDER_ATTACHMENT }, 2 * size[0] * size[1]);
            const group = r.gpu.device.createBindGroup({ layout: once.mark.getBindGroupLayout(0), entries: [{ binding: 0, resource: { buffer: this.frameUniform } }, { binding: 9, resource: texture.createView() }, { binding: 10, resource: targets.depth.createView() }] });
            this.picture = { texture, mark, version: targets.version, group };
        }
        const seen = encoder.beginRenderPass({
            colorAttachments: [{ view: this.picture.texture.createView(), loadOp: 'clear', storeOp: 'store', clearValue: [0, 0, 0, 0] }],
            depthStencilAttachment: { view: targets.depth.createView(), depthLoadOp: 'load', depthStoreOp: 'store' },
            timestampWrites: writes('seen'),
        });
        seen.setViewport(0, 0, width, height, 0, 1);
        this.meshes(seen, ground, once.holed, once.near, once.far);
        seen.end();
        const marks = encoder.beginRenderPass({
            colorAttachments: [],
            depthStencilAttachment: { view: this.picture.mark.createView(), depthClearValue: 0, depthLoadOp: 'clear', depthStoreOp: 'store' },
            timestampWrites: writes('mark'),
        });
        marks.setViewport(0, 0, width, height, 0, 1);
        marks.setBindGroup(0, this.picture.group);
        marks.setPipeline(once.mark);
        marks.draw(3);
        marks.end();
        const pass = encoder.beginRenderPass({
            colorAttachments: [{ view: targets.scene.createView(), loadOp: 'load', storeOp: 'store' }],
            depthStencilAttachment: { view: this.picture.mark.createView(), depthReadOnly: true },
            timestampWrites: writes('once'),
        });
        pass.setViewport(0, 0, width, height, 0, 1);
        pass.setBindGroup(0, this.picture.group);
        pass.setBindGroup(1, r.surfaceGroup);
        pass.setBindGroup(2, ground);
        pass.setBindGroup(3, r.featureGroup);
        for (const pipeline of once.shade) {
            pass.setPipeline(pipeline);
            pass.draw(3);
        }
        pass.end();
    }

    /**
     * drawnHeight at points, from the probe's compute shader and from a vertex shader as an object
     * instance has it, and the share of the sun there under the ground group `ground`, with the state
     * of the last frame.
     */
    async check(points: [number, number][], ground: GPUBindGroup): Promise<{ probe: number[]; instance: number[]; sun: number[] }> {
        const r = this.resources, anchor = this.anchor;
        if (!r || !anchor || points.length > CHECKS) throw new Error(`A check takes up to ${CHECKS} points after the first frame.`);
        const { device } = r.gpu, n = points.length, row = 256, L = r.gpu.once(terrainLayouts), [check, sunProbe] = await r.gpu.once(checkPipelines);
        const at = new Float32Array(points.flatMap(([lon, lat]) => lodSpace(anchor, ...worldPixel([lon, lat], UNITS))));
        const input = device.createBuffer({ size: at.byteLength, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST });
        const [output, shares] = [0, 1].map(() => device.createBuffer({ size: 4 * n, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC }));
        const target = device.createTexture({ size: [n, 1], format: 'r32float', usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC });
        const read = [4 * n, row, 4 * n].map(size => device.createBuffer({ size, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST }));
        device.queue.writeBuffer(input, 0, at);
        const encoder = device.createCommandEncoder();
        const compute = encoder.beginComputePass();
        compute.setPipeline(r.probe);
        compute.setBindGroup(0, device.createBindGroup({ layout: L.probe, entries: [{ binding: 0, resource: { buffer: input } }, { binding: 1, resource: { buffer: output } }] }));
        compute.setBindGroup(1, r.surfaceGroup);
        compute.setBindGroup(2, r.emptyGroup);
        compute.setBindGroup(3, r.featureGroup);
        compute.dispatchWorkgroups(1);
        compute.setPipeline(sunProbe);
        compute.setBindGroup(0, device.createBindGroup({ layout: L.probe, entries: [{ binding: 0, resource: { buffer: input } }, { binding: 1, resource: { buffer: shares } }] }));
        compute.setBindGroup(2, ground);
        compute.dispatchWorkgroups(1);
        compute.end();
        const render = encoder.beginRenderPass({ colorAttachments: [{ view: target.createView(), loadOp: 'clear', storeOp: 'store', clearValue: [0, 0, 0, 0] }] });
        render.setPipeline(check);
        render.setBindGroup(0, device.createBindGroup({ layout: L.check, entries: [{ binding: 0, resource: { buffer: input } }] }));
        render.setBindGroup(1, r.surfaceGroup);
        render.setBindGroup(2, r.emptyGroup);
        render.setBindGroup(3, r.featureGroup);
        render.draw(n);
        render.end();
        encoder.copyBufferToBuffer(output, 0, read[0], 0, 4 * n);
        encoder.copyTextureToBuffer({ texture: target }, { buffer: read[1], bytesPerRow: row }, [n, 1]);
        encoder.copyBufferToBuffer(shares, 0, read[2], 0, 4 * n);
        device.queue.submit([encoder.finish()]);
        const [probe, instance, sun] = await Promise.all(read.map(async buffer => {
            await buffer.mapAsync(GPUMapMode.READ);
            return Array.from(new Float32Array(buffer.getMappedRange(), 0, n), h => (h > -1e29 ? h : NaN));
        }));
        for (const resource of [input, output, shares, target, ...read]) resource.destroy();
        return { probe, instance, sun };
    }

    /**
     * At world points, x and y pairs in world units, with the state of the last frame: drawnHeight, or with
     * `kept` 1 where kept_off of features.wgsl keeps a thing off at clearance `kept.clear` metres and 0 where it
     * lets one stand, past the mask pool's reach too, from the mask of level `kept.level`, or of the drawn level
     * without one. NaN where no page knows the height. Each call dispatches once and waits for its read back.
     */
    async probeAt(points: Float64Array, kept?: { clear: number; level?: number }): Promise<Float32Array> {
        const r = this.resources, anchor = this.anchor, n = points.length / 2;
        if (!r || !anchor) throw new Error('A probe runs after the first frame.');
        if (!n) return new Float32Array(0);
        const { device } = r.gpu, L = r.gpu.once(terrainLayouts), at = new Float32Array(2 * n);
        for (let i = 0; i < n; i++) at.set(lodSpace(anchor, points[2 * i], points[2 * i + 1]), 2 * i);
        const input = device.createBuffer({ size: at.byteLength, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST });
        const output = device.createBuffer({ size: 4 * n, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC });
        const read = device.createBuffer({ size: 4 * n, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST });
        device.queue.writeBuffer(input, 0, at);
        const encoder = device.createCommandEncoder(), compute = encoder.beginComputePass();
        compute.setPipeline(kept ? await keptPipeline(r.gpu, kept.clear, kept.level ?? 0) : r.probe);
        compute.setBindGroup(0, device.createBindGroup({ layout: L.probe, entries: [{ binding: 0, resource: { buffer: input } }, { binding: 1, resource: { buffer: output } }] }));
        compute.setBindGroup(1, r.surfaceGroup);
        compute.setBindGroup(2, r.emptyGroup);
        compute.setBindGroup(3, r.featureGroup);
        compute.dispatchWorkgroups(Math.ceil(n / 64));
        compute.end();
        encoder.copyBufferToBuffer(output, 0, read, 0, 4 * n);
        device.queue.submit([encoder.finish()]);
        await read.mapAsync(GPUMapMode.READ);
        const out = Float32Array.from(new Float32Array(read.getMappedRange()), h => (h > -1e29 ? h : NaN));
        for (const buffer of [input, output, read]) buffer.destroy();
        return out;
    }

    /**
     * The invariant audit of the drawn nodes with the state of the last frame: drawnHeight at samples
     * along their roads and lakes, against what the stamps promise at the level that draws each one,
     * and the stamps of neighbouring nodes on both sides of their shared border.
     */
    async audit(): Promise<Audit> {
        const r = this.resources;
        if (!r || !this.anchor) throw new Error('The audit runs after the first frame.');
        const { device } = r.gpu, nodes = this.nodes;
        const results = await Promise.all(nodes.map(node => this.stamps.samples(node))), lists = results.map(({ samples }) => samples);
        // The water levels of each feature tile that a drawn node reads, once.
        const tiles = new Map(nodes.map((node, i) => [key(featureTile(node) ?? node), results[i]]));
        const sum = (name: 'lakes' | 'mixed' | 'rivers' | 'rising') => [...tiles.values()].reduce((total, result) => total + result[name], 0);
        // A drawn node at the edge of the frame borders culled nodes, whose pages may be absent: only what the frame shows counts.
        const visible = lists.map(list => Array.from({ length: list.length / SAMPLE_WORDS }, (_, k) => this.shows(list, k * SAMPLE_WORDS)));
        const total = visible.reduce((sum, list) => sum + list.filter(Boolean).length, 0), every = Math.max(1, Math.ceil(total / SAMPLES));
        const samples = new Uint32Array(Math.max(1, Math.ceil(total / every)) * SAMPLE_WORDS);
        let n = 0, seen = 0;
        lists.forEach((list, l) => visible[l].forEach((shown, k) => {
            if (shown && seen++ % every === 0) samples.set(list.subarray(k * SAMPLE_WORDS, (k + 1) * SAMPLE_WORDS), SAMPLE_WORDS * n++);
        }));
        // Side by side drawn nodes whose stamp data is known; below level 11 the buffer of the feature tiles is narrower than a texel.
        const drawn = new Map(nodes.map(node => [key(node), node]));
        // The node table of audit.wgsl, then the data of the nodes.
        const table = new Uint32Array((FINEST + 1) * MAP * MAP), origins = this.work!.origins;
        const data: Uint32Array<ArrayBuffer>[] = [table], offsets = new Map<string, number>();
        let words = table.length;
        const offset = (node: Node) => {
            const name = key(node);
            if (!offsets.has(name)) {
                const stamps = this.stamps.get(node);
                offsets.set(name, stamps?.data ? words : -1);
                if (stamps?.data) {
                    data.push(stamps.data);
                    words += stamps.data.length;
                }
            }
            return offsets.get(name)!;
        };
        // The stamp data of the drawn nodes and of their parents, by the LOD map window, for the conflicts near a violation.
        for (const node of [...nodes, ...nodes.map(({ level, x, y }) => ({ level: level - 1, x: x >> 1, y: y >> 1 }))]) {
            const [ox, oy] = origins[node.level] ?? [0, 0], i = node.x - ox, j = node.y - oy, at = offset(node);
            if (i >= 0 && j >= 0 && i < MAP && j < MAP && at >= 0) table[(node.level * MAP + j) * MAP + i] = at + 1;
        }
        const pairs: number[] = [];
        for (const a of nodes) {
            if (a.level < 11 || !featureTile(a)) continue;
            for (const axis of [0, 1]) {
                const b = drawn.get(key({ level: a.level, x: a.x + 1 - axis, y: a.y + axis }));
                if (!b) continue;
                const [da, db] = [offset(a), offset(b)];
                if (da >= 0 || db >= 0) pairs.push(a.x * PAGE, a.y * PAGE, b.x * PAGE, b.y * PAGE, a.level, da < 0 ? 0xffffffff : da, db < 0 ? 0xffffffff : db, axis);
            }
        }
        const packed = new Uint32Array(Math.max(1, words));
        data.reduce((at, list) => (packed.set(list, at), at + list.length), 0);
        const storage = (contents: Uint32Array<ArrayBuffer>) => {
            const buffer = device.createBuffer({ size: Math.max(16, contents.byteLength), usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST | GPUBufferUsage.COPY_SRC });
            device.queue.writeBuffer(buffer, 0, contents);
            return buffer;
        };
        const buffers = [storage(samples.subarray(0, Math.max(1, n) * SAMPLE_WORDS)), storage(packed), storage(new Uint32Array(COUNTS)), storage(new Uint32Array(FOUND * 8)),
            storage(new Uint32Array(pairs.length ? pairs : [0, 0, 0, 0, 0, 0, 0, 0]))];
        const read = [COUNTS * 4, FOUND * 32].map(size => device.createBuffer({ size, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST }));
        const [audit, apron] = await r.gpu.once(auditPipelines);
        const encoder = device.createCommandEncoder(), pass = encoder.beginComputePass();
        pass.setBindGroup(0, device.createBindGroup({ layout: r.gpu.once(terrainLayouts).audit, entries: [...buffers.slice(0, 4), r.profiles, buffers[4]].map((buffer, binding) => ({ binding, resource: { buffer } })) }));
        pass.setBindGroup(1, r.surfaceGroup);
        pass.setBindGroup(2, r.emptyGroup);
        pass.setBindGroup(3, r.featureGroup);
        if (n) {
            pass.setPipeline(audit);
            pass.dispatchWorkgroups(Math.ceil(n / 64));
        }
        if (pairs.length) {
            pass.setPipeline(apron);
            pass.dispatchWorkgroups(512 / 64, pairs.length / 8);
        }
        pass.end();
        encoder.copyBufferToBuffer(buffers[2], 0, read[0], 0, COUNTS * 4);
        encoder.copyBufferToBuffer(buffers[3], 0, read[1], 0, FOUND * 32);
        device.queue.submit([encoder.finish()]);
        const [counts, found] = await Promise.all(read.map(async buffer => {
            await buffer.mapAsync(GPUMapMode.READ);
            return buffer.getMappedRange().slice(0);
        }));
        for (const buffer of [...buffers, ...read]) buffer.destroy();
        const c = new Uint32Array(counts), f = new Float32Array(found);
        const check = (kind: number) => ({ checked: c[6 * kind], violations: c[6 * kind + 1], conflicts: c[6 * kind + 2], junctions: c[6 * kind + 3], largest: c[6 * kind + 4] / 1e6, junctionLargest: c[6 * kind + 5] / 1e6 });
        return {
            checks: { crossFall: check(1), roadHeight: check(2), inWater: check(3), onBank: check(4), shoreSide: check(5), underDeck: check(6) },
            levels: { lakes: sum('lakes'), mixed: sum('mixed') }, rivers: { checked: sum('rivers'), rising: sum('rising') },
            apron: { checked: c[42], differ: c[43] },
            found: Array.from({ length: Math.min(c[44], FOUND) }, (_, i) => ({
                kind: f[8 * i + 4], level: f[8 * i + 5], s: [f[8 * i], f[8 * i + 1]] as [number, number], drawn: f[8 * i + 2], expected: f[8 * i + 3], detail: f[8 * i + 6],
            })),
        };
    }

    /** Whether the last frame shows an audit sample, at its expected height. */
    private shows(list: Uint32Array, at: number): boolean {
        const seen = this.seen, anchor = this.anchor!;
        if (!seen) return false;
        const [sx, sy] = lodSpace(anchor, list[at] | 0, list[at + 1] | 0), z = new Float32Array(list.buffer, list.byteOffset + 4 * (at + 3), 1)[0];
        const x = cubic(seen.forward, sx, sy, 0), y = cubic(seen.forward, sx, sy, 10), h = z - seen.z - CURVATURE * (x * x + y * y), m = seen.viewProj;
        const clip = [0, 1, 3].map(i => m[i] * x + m[4 + i] * y + m[8 + i] * h + m[12 + i]);
        return clip[2] > 0 && Math.abs(clip[0]) < 0.98 * clip[2] && Math.abs(clip[1]) < 0.98 * clip[2];
    }

    /** The height of the last probe above the ground while `above` stays within PROBE_ABOVE_M of it, else `above`. */
    private heldAbove(above: number): number {
        return Math.abs(above - this.probedAbove) <= PROBE_ABOVE_M ? this.probedAbove : above;
    }

    /** The rule at a quality: each step makes the range a quarter step smaller, down to the least. No step lowers the finest level. */
    private rule(eye: { anchor: Anchor; above: number }, pixels: number, quality = this.quality): Rule {
        const lod = this.lod;
        return cdlod(eye, Math.max(lod.least, bestRange(lod, pixels) * 2 ** (-quality / 4)), lod.morph, this.finest);
    }

    /** Whether a node's box can show: render space corners at its range of heights, against the frustum. */
    private visible(node: Node, eye: { anchor: Anchor; above: number }, forward: Float64Array, view: View): boolean {
        if (view.z === undefined) return true;
        const [lo, hi] = this.pages.range(node) ?? ANY_HEIGHT;
        return this.inFrustum(node, lo, hi, eye, forward, view);
    }

    /** Whether the square of a node between heights `lo` and `hi` meets the frustum. */
    private inFrustum(node: Node, lo: number, hi: number, eye: { anchor: Anchor; above: number }, forward: Float64Array, view: View): boolean {
        const z = view.z!, [near, far] = distances({ ...eye, above: 0 }, node).map(d => d * d * CURVATURE);
        const s = size(node.level), [x0, y0] = lodSpace(eye.anchor, node.x * s, node.y * s), [x1, y1] = lodSpace(eye.anchor, (node.x + 1) * s, (node.y + 1) * s);
        const points: number[][] = [];
        for (const fx of [0, 0.5, 1]) for (const fy of [0, 0.5, 1]) {
            const sx = x0 + (x1 - x0) * fx, sy = y0 + (y1 - y0) * fy, rx = cubic(forward, sx, sy, 0), ry = cubic(forward, sx, sy, 10);
            points.push([rx, ry, lo - MARGIN - z - far], [rx, ry, hi + MARGIN - z - near]);
        }
        const m = view.viewProj, row = (i: number) => [m[i], m[4 + i], m[8 + i], m[12 + i]];
        const planes = [[3, 0, 1], [3, 0, -1], [3, 1, 1], [3, 1, -1], [3, 2, -1]].map(([w, axis, sign]) => row(w).map((v, k) => v + sign * row(axis)[k]));
        return planes.every(plane => points.some(([x, y, z]) => plane[0] * x + plane[1] * y + plane[2] * z + plane[3] >= 0));
    }

    /**
     * What the probe reads, as a key: the reach of the paint, which fades the snaps, and the layers, the writes of their
     * heights (a page made again can take its old layer) and the masks about the eye from the level that draws there down
     * to the first coarser level whose pages there all draw and know every height, which hides the levels below it. The
     * mesh about a point reads vertices up to 8 cells of the morph's coarser level away. The pages that stream in farther
     * away leave the key, so they do not hold `near` back.
     */
    private probeKey(rule: Rule, anchor: Anchor): string {
        const ex = anchor.whole[0] + anchor.part[0], ey = anchor.whole[1] + anchor.part[1], at = (level: number, u: number) => Math.floor(u / size(level));
        let top = COARSEST;
        while (rule.split({ level: top, x: at(top, ex), y: at(top, ey) })) top++;
        const reach = PROBE_STEP / anchor.unit + 16 * size(top) / GRID, out: (string | number)[] = [Math.min(this.pages.maskReach, 2 * reach * anchor.unit)];
        for (let level = top; level >= COARSEST; level--) {
            let hides = level < top;
            for (let y = at(level, ey - reach); y <= at(level, ey + reach); y++) for (let x = at(level, ex - reach); x <= at(level, ex + reach); x++) {
                const page = this.pages.pages.get(`${level}/${x}/${y}`);
                out.push(`${level}/${x}/${y}/${page?.drawn}/${page?.mask}/${page?.made}`);
                hides &&= page?.drawn !== undefined && page.complete;
            }
            if (hides) break;
        }
        return out.join();
    }

    /**
     * The determinism check: per drawn page in the LOD map a hash of its heights and their scale (`h/`) and of its mask,
     * paint, move and snaps (`m/`), per records block (`r/`), per piece the corners that the pass made (`p/`)
     * and its mesh from the worker (`w/`), with the
     * state of the last frame. Call it after `waitForIdle()`.
     */
    async hashes(): Promise<Record<string, string>> {
        const r = this.resources;
        if (!r) throw new Error('The hashes read after the first frame.');
        const regions: Region[] = [];
        const layer = (texture: GPUTexture, slot: number, texelBytes: number, name: string, width = PAGE) =>
            regions.push({ name, texture, origin: [width * (slot & 7), PAGE * ((slot >> 3) & 7), slot >> 6], size: [width, PAGE], texelBytes });
        for (const [name, page] of this.pages.pages) {
            if (page.drawn === undefined || !page.ready) continue;
            layer(r.heights, page.drawn, 2, `h/${name}`);
            regions.push({ name: `h/${name}`, buffer: r.scales, offset: 8 * page.drawn, bytes: 8 });
            if (page.mask === undefined) continue;
            layer(r.mask, page.mask, 4, `m/${name}`);
            regions.push({ name: `m/${name}`, texture: r.snaps, origin: [0, 0, page.mask], size: [PAGE / 4, PAGE / 4], texelBytes: 4 });
            layer(r.paint, page.mask, 4, `m/${name}`);
            layer(r.moved, page.mask, 4, `m/${name}`, PAGE / 4);
        }
        for (const { name, first, rows } of this.records.blocks()) regions.push({ name: `r/${name}`, texture: r.model, origin: [0, first, 0], size: [MODEL_ROW, rows], texelBytes: 4 });
        const meshes: Record<string, string> = {};
        for (const { name, mesh, buffer, offset, bytes } of this.pieces.buffers()) {
            regions.push({ name: `p/${name}`, buffer, offset, bytes });
            meshes[`w/${name}`] = hashBytes([mesh.corners, mesh.steps, mesh.triangles, mesh.sunk]);
        }
        return { ...(await hashRegions(r.gpu.device, regions)), ...meshes };
    }

    /** Writes the frame's buffers; true when the drawn nodes differ from the last frame's. */
    private write(r: Resources, anchor: Anchor, rule: Rule, forward: Float64Array, work: Work, above: number): boolean {
        const { device } = r.gpu;
        const surface = new ArrayBuffer(SURFACE_BYTES), ints = new Int32Array(surface), floats = new Float32Array(surface);
        ints.set(anchor.whole, 0);
        floats.set([...anchor.part, anchor.unit, above, rule.range], 2);
        new Uint32Array(surface)[7] = rule.finest;
        floats[104] = rule.morph;
        floats.set(forward, 8);
        work.origins.forEach((origin, level) => ints.set(origin, 28 + 4 * level));
        device.queue.writeBuffer(r.surface, 0, surface);
        // The points of the probe in LOD space, by the linear part of the cubic at the eye.
        const [a, b, c, d] = [forward[1], forward[2], forward[11], forward[12]], k = PROBE_STEP / (a * d - b * c);
        device.queue.writeBuffer(r.points, 0, new Float32Array([0, 0, d * k, -c * k, -d * k, c * k, -b * k, a * k, b * k, -a * k]));
        if (work.map) device.queue.writeBuffer(r.map, 0, work.map);
        if (work.masks) device.queue.writeBuffer(r.masks, 0, work.masks);
        for (const { page, data } of work.uploads) {
            device.queue.writeTexture({ texture: r.heights, origin: origin(page.slot) }, data.texels, { bytesPerRow: PAGE * data.texels.BYTES_PER_ELEMENT }, [PAGE, PAGE, 1]);
            device.queue.writeBuffer(r.scales, 8 * page.slot, new Float32Array([data.offset, data.scale]));
        }
        const heightsOf = new Set(work.stamps.filter(({ mode }) => mode & MODE.HEIGHTS).map(({ page }) => page));
        device.queue.writeBuffer(r.synthJobs, 0, jobs([
            ...work.syntheses.map(({ page, stored }) => ({ page, stored, slot: page.slot, stamped: heightsOf.has(page) })),
            ...copies(work).map(({ page, target }) => ({ page, stored: 0, slot: target, stamped: true })),
        ]));
        if (work.stamps.length) {
            const { jobs, data } = stampJobs(work.stamps, new Set(work.syntheses.map(({ page }) => page)));
            device.queue.writeBuffer(r.stampJobs, 0, jobs);
            if (data.length) device.queue.writeBuffer(r.stampData, 0, data);
        }
        device.queue.writeBuffer(r.extent, 0, new Uint32Array(2 * ARRIVALS).map((_, i) => (i % 2 ? 0 : 0xffffffff)));
        const instances = new Int32Array(4 * this.nodes.length);
        this.nodes.forEach(({ level, x, y }, i) => instances.set([x * size(level) - anchor.whole[0], y * size(level) - anchor.whole[1], level, 0], 4 * i));
        device.queue.writeBuffer(r.nodes, 0, instances);
        // After the structures' upload: a portal opens the ground only where its owner's bore and facade draw in this frame.
        this.structures.write();
        device.queue.writeBuffer(r.holes, 0, holes(this.boxes, anchor, (x, y) => this.structures.holds(x, y)));
        const changed = instances.length !== this.instances.length || instances.some((v, i) => v !== this.instances[i]);
        this.instances = instances;
        this.water.write();
        this.records.write(device, r.model, [anchor.whole[0] + anchor.part[0], anchor.whole[1] + anchor.part[1]]);
        this.pieces.write({ anchor, above });
        return changed;
    }
}

/** The range at which a level's grid cell spans CELL_PIXELS on a render target `pixels` high, within the tier's limits. */
const bestRange = ({ least, most }: Budget['lod'], pixels: number) => Math.min(most, Math.max(least, pixels / (2 * Math.tan(VFOV * RAD / 2)) / (GRID * CELL_PIXELS)));

/** The quality steps that make the range smaller: 0 on a usual screen, whose best range is the least already. */
const qualitySteps = (lod: Budget['lod'], pixels: number) => Math.ceil(4 * Math.log2(bestRange(lod, pixels) / lod.least));

/** Whether a demand of slots per pool lowers that of `now` in every pool that `now` overfills. */
const lowers = (now: Record<Kind, number>, next: Record<Kind, number>, capacity: Record<Kind, number>) =>
    (['stored', 'synth'] as const).some(kind => now[kind] > capacity[kind]) && (['stored', 'synth'] as const).every(kind => now[kind] <= capacity[kind] || next[kind] < now[kind]);

/** Whether a demand of slots per pool fits in the pools. */
const fits = (demand: Record<Kind, number>, capacity: Record<Kind, number>) => demand.stored <= capacity.stored && demand.synth <= capacity.synth;

/** The quality, its calm frames, and whether it holds until the camera moves. */
export interface QualityState { quality: number; calm: number; held: boolean }

/**
 * The quality after a frame. The pages of the meshes' levels leave a page at a time (Pages.fit), and those of coarser levels
 * too; a quality step makes the range of every level smaller (`rule`). It steps down when a page of a coarser level than
 * the meshes' was left out (`short`) once the pages that fit are in (`settled`: while pages load, their ranges are not known
 * and the selection is wider), and only where the step lowers the demand of the pool that is short (`lowers`). It steps up
 * after CALM frames, or at once in a still view whose pages are in, where the demand of the finer quality fits (`fits`);
 * where it does not, it holds until the camera moves. Down needs a demand that does not fit, up one that fits: for fixed
 * pages and pools the quality comes to a fixed point, and a still view's frames stop. `lowers` and `fits` select at another
 * quality, so they run only then.
 */
export function stepQuality({ quality, calm, held }: QualityState, short: boolean, settled: boolean, moving: boolean, lowers: () => boolean, fits: () => boolean): QualityState {
    held &&= !moving;
    if (short && settled && lowers()) return { quality: quality + 1, calm: 0, held: false };
    if (!short && quality > 0 && !held && (calm >= CALM || (settled && !moving))) return fits() ? { quality: quality - 1, calm: 0, held: false } : { quality, calm: 0, held: true };
    return { quality, calm: calm + 1, held };
}

/** The terrain's own bind group layouts; groups 1 to 3 are those of gpu/layouts.ts. */
function terrainLayouts({ device }: Gpu) {
    const layout = (entries: [GPUShaderStageFlags, Omit<GPUBindGroupLayoutEntry, 'binding' | 'visibility'>][]) =>
        device.createBindGroupLayout({ entries: entries.map(([visibility, entry], binding) => ({ binding, visibility, ...entry })) });
    const read: GPUBufferBindingLayout = { type: 'read-only-storage' }, write: GPUBufferBindingLayout = { type: 'storage' }, C = GPUShaderStage.COMPUTE;
    return {
        // The plan cells (binding 3) also in the fragment stage, for the debug view `owned`.
        mesh: layout([[GPUShaderStage.VERTEX | GPUShaderStage.FRAGMENT, { buffer: { type: 'uniform' } }], [GPUShaderStage.VERTEX, { buffer: read }], [GPUShaderStage.VERTEX | GPUShaderStage.FRAGMENT, { buffer: read }], [GPUShaderStage.VERTEX | GPUShaderStage.FRAGMENT, { buffer: read }]]),
        job: layout([[C, { buffer: read }], [C, { buffer: write }], [C, { buffer: write }]]),
        quantize: layout([[C, { buffer: read }], [C, { buffer: read }], [C, { buffer: read }], [C, { buffer: write }], [C, { buffer: write }]]),
        probe: layout([[C, { buffer: read }], [C, { buffer: write }]]),
        eye: device.createBindGroupLayout({ entries: [{ binding: 2, visibility: C, buffer: write }] }),
        check: layout([[GPUShaderStage.VERTEX, { buffer: read }]]),
        stamp: device.createBindGroupLayout({
            entries: [
                ...[read, read, write, write, { type: 'uniform' } as const].map((buffer, binding) => ({ binding, visibility: C, buffer })),
                ...[5, 9, 10].map(binding => ({ binding, visibility: C, storageTexture: { format: 'rgba8unorm', viewDimension: '2d-array' } as const })),
                { binding: 8, visibility: C, texture: { sampleType: 'uint' } },
                { binding: 11, visibility: C, buffer: write },
                // The stroke atlas (strokes.ts) and the far block of each tile.
                { binding: 12, visibility: C, texture: { sampleType: 'uint' } },
                ...[13, 14, 15, 16].map(binding => ({ binding, visibility: C, texture: { sampleType: 'unfilterable-float' } as const })),
                { binding: 17, visibility: C, buffer: { type: 'uniform' } as const },
            ],
        }),
        snap: device.createBindGroupLayout({
            entries: [
                { binding: 0, visibility: C, buffer: read }, { binding: 2, visibility: C, buffer: write }, { binding: 4, visibility: C, buffer: { type: 'uniform' } }, { binding: 6, visibility: C, texture: { sampleType: 'float', viewDimension: '2d-array' } },
                { binding: 7, visibility: C, storageTexture: { format: 'r32uint', viewDimension: '2d-array' } },
            ],
        }),
        // The audit, the probe and the check read the feature mask in group 3, where the terrain draw has it after the ground.
        empty: layout([]),
        audit: layout([[C, { buffer: read }], [C, { buffer: read }], [C, { buffer: write }], [C, { buffer: write }], [C, { buffer: { type: 'uniform' } }], [C, { buffer: read }]]),
    };
}

/** A terrain shader, with the includes of `clip-distances` on a device that has it. */
const shader = ({ device }: Gpu, file: string) => device.createShaderModule({ label: file, code: wgsl(`terrain/${file}.wgsl`, device.features.has('clip-distances') ? CLIP_DISTANCES : {}) });

/** A compute pipeline of a terrain shader, whose groups take the layouts `groups`. */
function compute(gpu: Gpu, file: string, entryPoint: string, groups: GPUBindGroupLayout[]): Promise<GPUComputePipeline> {
    return gpu.device.createComputePipelineAsync({ label: entryPoint, layout: gpu.device.createPipelineLayout({ bindGroupLayouts: groups }), compute: { module: shader(gpu, file), entryPoint } });
}

/** The draw of the nodes: with the detail of the look (DETAIL of look.wgsl), without it (the far nodes), or with the holes of the tunnels' portals. */
function meshPipeline(gpu: Gpu, detail: boolean, holes = false): Promise<GPURenderPipeline> {
    const { device } = gpu, L = gpu.once(terrainLayouts), shared = gpu.once(layouts), module = shader(gpu, 'terrain');
    return device.createRenderPipelineAsync({
        label: holes ? 'terrain with holes' : detail ? 'terrain' : 'far terrain',
        layout: device.createPipelineLayout({ bindGroupLayouts: [L.mesh, shared.surface, shared.ground, shared.features] }),
        vertex: { module, entryPoint: 'vertex_main', constants: { HOLES: holes ? 1 : 0 } },
        fragment: { module, entryPoint: 'fragment_main', targets: [{ format: sceneFormat(gpu) }], constants: { DETAIL: detail ? 1 : 0, HOLES: holes ? 1 : 0 } },
        // The far nodes cull back faces: no snap moves their vertices, so no triangle turns over, and a
        // ray from an eye above them meets a front face first. The other nodes draw both faces:
        // the eye can be under the near mesh for some frames, and its underside then hides what is behind.
        primitive: { topology: 'triangle-list', cullMode: detail ? 'none' : 'back' },
        depthStencil: { format: DEPTH, depthWriteEnabled: true, depthCompare: 'greater' },
    });
}

type Pipelines = Awaited<ReturnType<typeof terrainPipelines>>;

/** What the terrain draws and computes with from its first frame. */
export async function terrainPipelines(gpu: Gpu) {
    const L = gpu.once(terrainLayouts), { surface, features } = gpu.once(layouts);
    const [mesh, farMesh, synthesize, quantize, probe, clampEye, stamp, stampHeights, snap, strokes] = await Promise.all([
        meshPipeline(gpu, true), meshPipeline(gpu, false),
        compute(gpu, 'pages', 'synthesize', [L.job, surface]),
        compute(gpu, 'quantize', 'quantize', [L.quantize]),
        compute(gpu, 'probe', 'probe', [L.probe, surface, L.empty, features]),
        compute(gpu, 'probe', 'clamp_eye', [L.eye, surface, L.empty, features]),
        compute(gpu, 'stamp', 'stamp', [L.stamp, surface]),
        compute(gpu, 'stamp', 'stamp_heights', [L.stamp, surface]),
        compute(gpu, 'stamp', 'snap', [L.snap, surface]),
        gpu.once(strokePipelines),
    ]);
    return { mesh, farMesh, synthesize, quantize, probe, clampEye, stamp, stampHeights, snap, strokes };
}

/** The draw of the nodes with a tunnel's portal, with its hole. */
const holedPipeline = (gpu: Gpu) => meshPipeline(gpu, true, true);

/** The format of the picture of what each pixel sees of the terrain (visible_main of terrain.wgsl). */
const SEEN: GPUTextureFormat = 'r8uint';
/** The marks of the pixels that `once` colours, as depths: each of once.wgsl's is exact in it. */
const MARK: GPUTextureFormat = 'depth16unorm';

/**
 * The pipelines that colour the terrain once per pixel: the draws of the nodes into the picture of what each pixel sees (with a portal's hole,
 * near and far), the one that writes each pixel's mark, and the two that colour the pixels of their mark, with the
 * detail of the look and without (once.wgsl).
 */
async function oncePipelines(gpu: Gpu) {
    const { device } = gpu, L = gpu.once(terrainLayouts), shared = gpu.once(layouts), F = GPUShaderStage.FRAGMENT;
    const mesh = shader(gpu, 'terrain'), once = shader(gpu, 'once');
    const visible = (detail: boolean, holes: boolean) => device.createRenderPipelineAsync({
        label: 'terrain seen', layout: device.createPipelineLayout({ bindGroupLayouts: [L.mesh, shared.surface, shared.ground, shared.features] }),
        vertex: { module: mesh, entryPoint: 'vertex_main', constants: { HOLES: holes ? 1 : 0 } },
        fragment: { module: mesh, entryPoint: 'visible_main', targets: [{ format: SEEN }], constants: { DETAIL: detail ? 1 : 0, HOLES: holes ? 1 : 0 } },
        primitive: { topology: 'triangle-list', cullMode: detail ? 'none' : 'back' },
        depthStencil: { format: DEPTH, depthWriteEnabled: true, depthCompare: 'greater' },
    });
    const group = device.createBindGroupLayout({ entries: [{ binding: 0, visibility: F, buffer: { type: 'uniform' } }, { binding: 9, visibility: F, texture: { sampleType: 'uint' } }, { binding: 10, visibility: F, texture: { sampleType: 'depth' } }] });
    const mark = device.createRenderPipelineAsync({
        label: 'terrain mark', layout: device.createPipelineLayout({ bindGroupLayouts: [group] }),
        vertex: { module: once, entryPoint: 'screen_vertex' },
        fragment: { module: once, entryPoint: 'mark_main', targets: [] },
        primitive: { topology: 'triangle-list' },
        depthStencil: { format: MARK, depthWriteEnabled: true, depthCompare: 'always' },
    });
    const shade = (detail: boolean) => device.createRenderPipelineAsync({
        label: 'terrain once', layout: device.createPipelineLayout({ bindGroupLayouts: [group, shared.surface, shared.ground, shared.features] }),
        vertex: { module: once, entryPoint: 'screen_vertex', constants: { DETAIL: detail ? 1 : 0 } },
        fragment: { module: once, entryPoint: 'once_main', targets: [{ format: sceneFormat(gpu) }], constants: { DETAIL: detail ? 1 : 0 } },
        primitive: { topology: 'triangle-list' },
        // The step draws at the depth of its mark: the test passes only on the pixels that hold it.
        depthStencil: { format: MARK, depthWriteEnabled: false, depthCompare: 'equal' },
    });
    const [holed, near, far, marked, ...shades] = await Promise.all([visible(true, true), visible(true, false), visible(false, false), mark, shade(true), shade(false)]);
    return { holed, near, far, mark: marked, shade: shades };
}

/** The check's draw and the probe of the share of the sun: only tests check. */
function checkPipelines(gpu: Gpu): Promise<[GPURenderPipeline, GPUComputePipeline]> {
    const { device } = gpu, L = gpu.once(terrainLayouts), { surface, features, ground } = gpu.once(layouts), module = shader(gpu, 'probe');
    return Promise.all([
        device.createRenderPipelineAsync({
            label: 'check', layout: device.createPipelineLayout({ bindGroupLayouts: [L.check, surface, L.empty, features] }),
            vertex: { module, entryPoint: 'check_vertex' },
            fragment: { module, entryPoint: 'check_fragment', targets: [{ format: 'r32float' }] },
            primitive: { topology: 'point-list' },
        }),
        compute(gpu, 'sun-probe', 'sun_probe', [L.probe, surface, ground, features]),
    ]);
}

/** The probes of kept_off at a clearance and a level (0 for the drawn level), one pipeline per pair a device asks for. */
const keptPipelines = new WeakMap<Gpu, Map<string, Promise<GPUComputePipeline>>>();
function keptPipeline(gpu: Gpu, clear: number, level: number): Promise<GPUComputePipeline> {
    const made = keptPipelines.get(gpu) ?? new Map<string, Promise<GPUComputePipeline>>(), name = `${clear}/${level}`;
    keptPipelines.set(gpu, made);
    if (!made.has(name)) {
        const L = gpu.once(terrainLayouts), { surface, features } = gpu.once(layouts);
        const layout = gpu.device.createPipelineLayout({ bindGroupLayouts: [L.probe, surface, L.empty, features] });
        made.set(name, gpu.device.createComputePipelineAsync({ label: 'kept_probe', layout, compute: { module: shader(gpu, 'probe'), entryPoint: 'kept_probe', constants: { KEPT_CLEAR: clear, KEPT_LEVEL: level } } }));
    }
    return made.get(name)!;
}

/** The audit's pipelines: SwiftShader takes half a minute for them, and only tests audit. */
function auditPipelines(gpu: Gpu): Promise<GPUComputePipeline[]> {
    const L = gpu.once(terrainLayouts), { surface, features } = gpu.once(layouts);
    return Promise.all(['audit', 'apron'].map(entry => compute(gpu, 'audit', entry, [L.audit, surface, L.empty, features])));
}

/**
 * The frame's cuts, nearest head first. A head opens only when its mesh draws and all its boxes fit.
 * Several nodes can carry the same box, identified within a head by its start and way in.
 */
export function holes(lists: Float64Array[], anchor: Anchor, drawn: (x: number, y: number) => boolean): Float32Array<ArrayBuffer> {
    if (!lists.length) return new Float32Array(4);
    const heads = new Map<string, { x: number; y: number; away: number; boxes: Float64Array[] }>();
    for (const list of lists) {
        for (let k = 0; k < list.length; k += BOX) {
            const x = list[k + 14], y = list[k + 15], key = `${x},${y}`;
            let head = heads.get(key);
            if (!head) {
                head = { x, y, away: (x - anchor.whole[0]) ** 2 + (y - anchor.whole[1]) ** 2, boxes: [] };
                heads.set(key, head);
            }
            if (!head.boxes.some(b => b[0] === list[k] && b[1] === list[k + 1] && b[2] === list[k + 2] && b[3] === list[k + 3])) head.boxes.push(list.subarray(k, k + BOX));
        }
    }
    const out = new Float32Array(4 + BOX * MAX_HOLES);
    let n = 0;
    for (const { x, y, boxes } of [...heads.values()].sort((a, b) => a.away - b.away || a.x - b.x || a.y - b.y)) {
        if (n === MAX_HOLES) break;
        if (n + boxes.length > MAX_HOLES || !drawn(x, y)) continue;
        for (const box of boxes) {
            const at = 4 + BOX * n++;
            out[at] = box[0] - anchor.whole[0];
            out[at + 1] = box[1] - anchor.whole[1];
            out.set(box.subarray(2, 14), at + 2);
        }
    }
    out[0] = n;
    return out.subarray(0, 4 + BOX * n);
}

/** Where a page lies: one of 8 × 8 tiles of a layer, as `in_layer` in drawn-height.wgsl has it. */
const origin = (slot: number): [number, number, number] => [PAGE * (slot & 7), PAGE * ((slot >> 3) & 7), slot >> 6];

/** Jobs as `Job` in the WGSL: the node's first texel, its level, the stored level, the layer and whether a stamp follows. */
function jobs(list: { page: Page; stored: number; slot: number; stamped: boolean }[]): ArrayBuffer {
    const data = new ArrayBuffer(Math.max(1, list.length) * JOB_BYTES), ints = new Int32Array(data);
    list.forEach(({ page: { node: { level, x, y } }, stored, slot, stamped }, k) => ints.set([x * PAGE, y * PAGE, level, stored, slot, stamped ? 1 : 0], (JOB_BYTES / 4) * k));
    return data;
}

/** The stroke jobs of a frame's stamps, each in the tile that Pages gave its stamp. */
export function strokeJobs(stamps: Stamp[]): StrokeJob[] {
    return stamps.flatMap(({ page, ways, tile }) => (ways?.kind === 'strokes' ? [{ node: page.node, far: ways.far, strokes: ways.strokes, tile: tile! }] : []));
}

/** Stamp jobs as `StampJob` in stamp.wgsl, with their nodes' data packed after each other; `synthesized` holds the frame's syntheses. */
export function stampJobs(stamps: Stamp[], synthesized: Set<Page>): { jobs: ArrayBuffer; data: Uint32Array<ArrayBuffer> } {
    const jobs = new ArrayBuffer(Math.max(1, stamps.length) * STAMP_JOB_BYTES), words = new Uint32Array(jobs), ints = new Int32Array(jobs);
    const data = new Uint32Array(stamps.reduce((sum, { data }) => sum + (data?.length ?? 0), 0));
    let at = 0;
    stamps.forEach(({ page, out, data: node, mode: own, ways, tile }, k) => {
        const mode = own | (ways?.kind === 'lookup' ? MODE.LOOKUP : ways?.kind === 'strokes' ? MODE.STROKED | (tile! << MODE.TILE_SHIFT) : 0);
        const w = (STAMP_JOB_BYTES / 4) * k;
        ints.set([page.node.x * PAGE, page.node.y * PAGE], w);
        // A page synthesized in the frame has its heights in `out` until the quantize, also for a mask alone.
        const base = page.kind === 'stored' && mode & MODE.HEIGHTS ? page.slot : mode & MODE.HEIGHTS || synthesized.has(page) ? SYNTHESIZED : page.drawn!;
        words.set([page.node.level, node ? at : 0xffffffff, out, base, mode, page.mask ?? 0], w + 2);
        if (node) {
            data.set(node, at);
            at += node.length;
        }
    });
    return { jobs, data };
}

/**
 * The triangles of the grid mesh, with vertex j × 65 + i at cell column i and row j, counter-clockwise
 * from above. They go row by row in strips of STRIP columns: the vertex cache then still holds the
 * strip's last row of vertices, and most vertices run once.
 */
export function gridIndices(): Uint16Array<ArrayBuffer> {
    const out = new Uint16Array(6 * GRID * GRID), n = GRID + 1;
    let k = 0;
    for (let strip = 0; strip < GRID; strip += STRIP) for (let j = 0; j < GRID; j++) for (let i = strip; i < strip + STRIP; i++) {
        const a = j * n + i;
        out.set([a, a + n, a + 1, a + 1, a + n, a + n + 1], k);
        k += 6;
    }
    return out;
}
