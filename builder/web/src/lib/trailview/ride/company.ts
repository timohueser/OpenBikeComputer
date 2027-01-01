/** Draws the company of a rider on the road in the engine's frames, as its guest: the cars of the traffic, and the rider ahead. */
import type { Guest } from '../engine';
import { metresPerUnit } from '../frame/frame';
import { UNITS } from '../frame/space';
import type { Gpu } from '../gpu/device';
import { layouts } from '../gpu/layouts';
import { wgsl } from '../gpu/wgsl';
import { linear } from '../ground/rules';
import { worldPixel } from '../../planner/layers/mercator';
import { CARS } from '../models/cars';
import { cross, type Vec } from '../models/flat';
import { BEHIND_M, figure, PIECE_COUNT, riderSkin } from '../models/rider';
import { along } from '../models/sculpt';
import { dot, unit, VERTEX_BYTES } from '../models/skin';
import { DEPTH, sceneFormat } from '../resolve/targets';
import type { Leader } from './leader';
import type { RideLine } from './ride';
import { pointOn, type Car } from './traffic';

/** Words of a car and of the rider ahead, as `Car` and `Leader` of company.wgsl, and the most cars and rods that they take. */
const CAR_WORDS = 24, MOST = 16, RODS = 12, LEADER_WORDS = 20 + 12 * PIECE_COUNT + 8 * RODS;
/** The road's faces lie this far above its line, as LIFT_M of terrain/bins.ts. */
const LIFT_M = 0.03;
/** A car nearer than this draws with its details, and one nearer than SHADE_M with a shadow. */
const FINE_M = 55, SHADE_M = 160;
/** As UNKNOWN_M of company.wgsl: no road is known, so the drawn ground holds the rider. */
const UNKNOWN_M = -1e4;
const G = 9.81;

interface Part { first: number; count: number; base: number }
interface Meshes { vertices: ArrayBuffer; index: Uint16Array<ArrayBuffer>; /** The tiers of each car. */ cars: Part[][]; leader: Part }
interface Resources {
    gpu: Gpu; pipelines: Pipelines; frame: GPUBuffer; cars: GPUBuffer; leader: GPUBuffer; size: GPUBuffer; vertices: GPUBuffer; index: GPUBuffer; group: GPUBindGroup;
    /** What the shadows draw with, for these textures. */
    shade?: { scene: GPUTexture; depth: GPUTexture; group: GPUBindGroup; views: [GPUTextureView, GPUTextureView] };
}

/** All models in one pair of buffers. */
function meshes(): Meshes {
    const cars = CARS.map(car => [0, 1].map(tier => car.build(tier))), leader = riderSkin(), all = [...cars.flat(), leader];
    const vertices = new ArrayBuffer(all.reduce((sum, skin) => sum + skin.vertices, 0) * VERTEX_BYTES), index: number[] = [];
    let base = 0;
    const parts = new Map(all.map(skin => {
        const part = { first: index.length, count: 3 * skin.triangles, base };
        skin.write(vertices, base, index);
        base += skin.vertices;
        return [skin, part];
    }));
    // A buffer's size is a multiple of 4 bytes.
    if (index.length % 2) index.push(0);
    return { vertices, index: new Uint16Array(index), cars: cars.map(tiers => tiers.map(skin => parts.get(skin)!)), leader: parts.get(leader)! };
}

/** The ways to the right, forward and up of what stands on two points of a road, each [world x, world y, height], where the road rises by `bank` for each metre to the right. */
function axes(front: readonly number[], back: readonly number[], bank: number): [right: Vec, forward: Vec, up: Vec] {
    const own = metresPerUnit(back[1]), forward = unit([(front[0] - back[0]) * own, (back[1] - front[1]) * own, front[2] - back[2]]), level = Math.hypot(forward[0], forward[1]) || 1;
    // Level but for the bank of the road, then square to the way forward.
    const over: Vec = [forward[1] / level, -forward[0] / level, bank], right = unit(along(over, forward, -dot(over, forward)));
    return [right, forward, cross(right, forward)];
}

export class Company implements Guest {
    newContent = false;
    private readonly cars = new ArrayBuffer(4 * CAR_WORDS * MOST);
    private readonly leader = new ArrayBuffer(4 * LEADER_WORDS);
    private draws: { kind: number; tier: number }[] = [];
    private shaded = 0;
    private leads = false;
    private made?: Meshes;
    private resources?: Resources;
    /** Goes up with each attach and detach: an attach that another call has passed while it waited makes nothing. */
    private turn = 0;

    /** Puts the cars on their streets for the next frame, whose eye stands at `x`, `y` in world units, and a leader on the route ahead of `metres`. */
    place(cars: readonly Car[], x: number, y: number, leader?: Leader, route?: RideLine, metres = 0): void {
        const words = new Int32Array(this.cars), floats = new Float32Array(this.cars), perUnit = metresPerUnit(y), far = (car: Car) => Math.hypot(car.x - x, car.y - y) * perUnit;
        // The cars with a shadow come first.
        const sorted = cars.map(car => ({ car, metres: far(car) })).sort((a, b) => a.metres - b.metres).slice(0, MOST);
        this.shaded = sorted.filter(({ metres }) => metres < SHADE_M).length;
        this.draws = sorted.map(({ car, metres }, k) => {
            const model = CARS[car.kind], slip = car.drift / Math.max(car.speed, 3) * model.axle;
            const front = pointOn(car.street, car.at + model.axle, car.aside + slip), back = pointOn(car.street, car.at - model.axle, car.aside - slip);
            const [right, forward, up] = axes(front, back, pointOn(car.street, car.at, car.aside + 1)[2] - pointOn(car.street, car.at, car.aside)[2]);
            const east = (front[0] + back[0]) / 2, south = (front[1] + back[1]) / 2, at = k * CAR_WORDS, paint = model.paints[Math.min(model.paints.length - 1, Math.floor(car.paint * model.paints.length))];
            words.set([Math.floor(east), Math.floor(south)], at);
            floats.set([
                east - Math.floor(east), south - Math.floor(south), ...right, (front[2] + back[2]) / 2 + LIFT_M, ...forward, model.cab, ...up, 0,
                ...linear(paint), 0, model.width / 2, model.length / 2, model.length / 2, model.height,
            ], at + 2);
            return { kind: car.kind, tier: metres < FINE_M ? 0 : 1 };
        });
        // At the end of the route they have ridden out of sight.
        this.leads = !!leader && !!route && metres + leader.gap + BEHIND_M < route.length - 1;
        if (this.leads) this.lead(leader!, route!, metres + leader!.gap + BEHIND_M);
        this.newContent = true;
    }

    private lead(leader: Leader, route: RideLine, at: number): void {
        const on = (metres: number) => [...worldPixel(route.lane(metres), UNITS), route.ground(metres) ?? UNKNOWN_M], front = on(at + 0.6), back = on(at - 0.43), known = Math.min(front[2], back[2]) > UNKNOWN_M;
        if (!known) front[2] = back[2] = UNKNOWN_M;
        const [side, forward, rise] = axes(front, back, 0), { frames, rods, lamp, lean } = figure(leader.pose, leader.crank, leader.wheels, leader.look, leader.foot);
        // Into the bend, until the weight pushes along the bike.
        const tip = Math.atan(route.bend(at) * leader.speed ** 2 / G), right = along(along([0, 0, 0], side, Math.cos(tip)), rise, -Math.sin(tip)), up = cross(right, forward), own = metresPerUnit(back[1]);
        const share = 0.43 / 1.03, east = back[0] + (front[0] - back[0]) * share + side[0] * leader.weave / own, south = back[1] + (front[1] - back[1]) * share - side[1] * leader.weave / own;
        const words = new Int32Array(this.leader), floats = new Float32Array(this.leader);
        words.set([Math.floor(east), Math.floor(south)]);
        floats.set([
            east - Math.floor(east), south - Math.floor(south), ...right, known ? back[2] + (front[2] - back[2]) * share + LIFT_M : UNKNOWN_M, ...forward, leader.light, ...up, lean, ...lamp, 0,
            ...frames.flatMap(([x, y, z, at]) => [0, 1, 2].flatMap(k => [x[k], y[k], z[k], at[k]])), ...rods.flatMap(([from, to, radius]) => [...from, radius, ...to, 0]),
        ], 2);
    }

    async attach(gpu: Gpu, frame: GPUBuffer): Promise<void> {
        this.detach();
        const { turn } = this, pipelines = await gpu.once(companyPipelines);
        if (turn !== this.turn) return;
        const { vertices, index } = this.made ??= meshes(), { UNIFORM, VERTEX, INDEX, COPY_DST } = GPUBufferUsage, buffer = (bytes: number, usage: number) => gpu.buffer('company', bytes, usage | COPY_DST);
        const r = { gpu, pipelines, frame, cars: buffer(this.cars.byteLength, UNIFORM), leader: buffer(this.leader.byteLength, UNIFORM), size: buffer(16, UNIFORM), vertices: buffer(vertices.byteLength, VERTEX), index: buffer(index.byteLength, INDEX) };
        gpu.device.queue.writeBuffer(r.vertices, 0, vertices);
        gpu.device.queue.writeBuffer(r.index, 0, index);
        this.resources = { ...r, group: gpu.device.createBindGroup({ layout: pipelines.layouts[0], entries: [frame, r.cars, r.leader].map((buffer, binding) => ({ binding, resource: { buffer } })) }) };
        this.newContent = true;
    }

    detach(): void {
        const r = this.resources;
        this.turn++;
        this.resources = undefined;
        if (r) for (const buffer of [r.cars, r.leader, r.size, r.vertices, r.index]) r.gpu.destroy('company', buffer);
    }

    draw(pass: GPURenderPassEncoder, surface: GPUBindGroup, ground: GPUBindGroup, features: GPUBindGroup): void {
        const r = this.resources;
        this.newContent = false;
        if (!r || !this.draws.length && !this.leads) return;
        const { queue } = r.gpu.device, { cars, leader } = this.made!, { body, rider } = r.pipelines;
        [r.group, surface, ground, features].forEach((group, k) => pass.setBindGroup(k, group));
        pass.setVertexBuffer(0, r.vertices);
        pass.setIndexBuffer(r.index, 'uint16');
        if (this.draws.length) {
            queue.writeBuffer(r.cars, 0, this.cars, 0, 4 * CAR_WORDS * this.draws.length);
            pass.setPipeline(body);
        }
        this.draws.forEach(({ kind, tier }, k) => {
            const { first, count, base } = cars[kind][tier];
            pass.drawIndexed(count, 1, first, base, k);
        });
        if (!this.leads) return;
        queue.writeBuffer(r.leader, 0, this.leader);
        pass.setPipeline(rider);
        pass.drawIndexed(leader.count, 1, leader.first, leader.base);
    }

    shade(encoder: GPUCommandEncoder, scene: GPUTexture, depth: GPUTexture, [width, height]: [number, number], surface: GPUBindGroup, ground: GPUBindGroup, features: GPUBindGroup): void {
        const r = this.resources;
        if (!r || !this.shaded && !this.leads) return;
        const { device } = r.gpu, { shadow, riderShadow, halo, layouts } = r.pipelines;
        device.queue.writeBuffer(r.size, 0, new Float32Array([width, height, 0, 0]));
        if (r.shade?.scene !== scene || r.shade.depth !== depth) {
            const views: [GPUTextureView, GPUTextureView] = [scene.createView(), depth.createView()];
            r.shade = { scene, depth, views, group: device.createBindGroup({ layout: layouts[1], entries: [
                { binding: 0, resource: { buffer: r.frame } }, { binding: 1, resource: { buffer: r.cars } }, { binding: 2, resource: { buffer: r.leader } }, { binding: 3, resource: views[1] }, { binding: 4, resource: { buffer: r.size } },
            ] }) };
        }
        const { group, views } = r.shade, pass = encoder.beginRenderPass({
            label: 'company shadows', colorAttachments: [{ view: views[0], loadOp: 'load', storeOp: 'store' }],
            depthStencilAttachment: { view: views[1], depthReadOnly: true },
        });
        pass.setViewport(0, 0, width, height, 0, 1);
        [group, surface, ground, features].forEach((g, k) => pass.setBindGroup(k, g));
        if (this.shaded) {
            pass.setPipeline(shadow);
            pass.draw(36, this.shaded);
        }
        if (this.leads) {
            pass.setPipeline(riderShadow);
            pass.draw(36);
            pass.setPipeline(halo);
            pass.draw(6);
        }
        pass.end();
    }
}

type Pipelines = Awaited<ReturnType<typeof companyPipelines>>;
async function companyPipelines(gpu: Gpu) {
    const { device } = gpu, { surface, ground, features } = gpu.once(layouts), { VERTEX, FRAGMENT } = GPUShaderStage;
    const own: GPUBindGroupLayoutEntry[] = [0, 1, 2].map(binding => ({ binding, visibility: VERTEX | FRAGMENT, buffer: { type: 'uniform' } }));
    const both = [device.createBindGroupLayout({ entries: own }), device.createBindGroupLayout({ entries: [...own, { binding: 3, visibility: FRAGMENT, texture: { sampleType: 'depth' } }, { binding: 4, visibility: FRAGMENT, buffer: { type: 'uniform' } }] })];
    const module = device.createShaderModule({ label: 'company', code: wgsl('ride/company.wgsl') }), [drawn, shaded] = both.map(layout => device.createPipelineLayout({ bindGroupLayouts: [layout, surface, ground, features] })), format = sceneFormat(gpu);
    // The frame keeps the share of its light that a shadow leaves, and takes the light of the lamp.
    const keep: GPUBlendComponent = { srcFactor: 'one', dstFactor: 'one-minus-src-alpha' };
    const solid = (label: string, entryPoint: string) => device.createRenderPipelineAsync({
        label, layout: drawn,
        vertex: { module, entryPoint, buffers: [{ arrayStride: VERTEX_BYTES, attributes: [{ shaderLocation: 0, offset: 0, format: 'float32x3' }, { shaderLocation: 1, offset: 12, format: 'snorm8x4' }, { shaderLocation: 2, offset: 16, format: 'unorm8x4' }] }] },
        fragment: { module, entryPoint: 'solid_fragment', targets: [{ format }] },
        primitive: { cullMode: 'back' },
        depthStencil: { format: DEPTH, depthWriteEnabled: true, depthCompare: 'greater' },
    });
    const over = (label: string, entry: string, cullMode: GPUCullMode, depthCompare: GPUCompareFunction) => device.createRenderPipelineAsync({
        label, layout: shaded,
        vertex: { module, entryPoint: `${entry}_vertex` },
        fragment: { module, entryPoint: `${entry}_fragment`, targets: [{ format, blend: { color: keep, alpha: keep } }] },
        primitive: { cullMode },
        depthStencil: { format: DEPTH, depthWriteEnabled: false, depthCompare },
    });
    // The shadows as the light pools: the back faces where the frame lies before them.
    const [body, rider, shadow, riderShadow, halo] = await Promise.all([
        solid('cars', 'car_vertex'), solid('rider ahead', 'rider_vertex'), over('car shadows', 'shadow', 'front', 'less-equal'), over('rider shadow', 'rider_shadow', 'front', 'less-equal'), over('rear light', 'halo', 'none', 'greater'),
    ]);
    return { body, rider, shadow, riderShadow, halo, layouts: both };
}
