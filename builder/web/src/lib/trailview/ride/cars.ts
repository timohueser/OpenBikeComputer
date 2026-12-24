/** Draws the cars of the traffic in the engine's frames, as its guest. */
import type { Guest } from '../engine';
import { metresPerUnit } from '../frame/frame';
import type { Gpu } from '../gpu/device';
import { layouts } from '../gpu/layouts';
import { wgsl } from '../gpu/wgsl';
import { linear } from '../ground/rules';
import { CARS } from '../models/cars';
import { mesh, Sculpt } from '../models/sculpt';
import { DEPTH, sceneFormat } from '../resolve/targets';
import { pointOn, type Car, type Kind } from './traffic';

/** How often each model of models/cars.ts comes. */
const SHARES: Record<string, number> = { hatchback: 5, estate: 4, delivery: 2, camper: 1.5 };
/** The models as the traffic takes them. */
export const KINDS: readonly Kind[] = CARS.map(({ name, length, width, axle }) => ({ length, width, axle, share: SHARES[name] ?? 1 }));

/** Words of a car, as `Car` of cars.wgsl, and the most cars that its array takes. */
const CAR_WORDS = 24, MOST = 16;
const VERTEX_BYTES = 20;
/** The road's faces lie this far above its line, as LIFT_M of terrain/bins.ts. */
const LIFT_M = 0.03;
/** A car nearer than this draws with its details, and one nearer than SHADE_M with a shadow. */
const FINE_M = 55, SHADE_M = 160;
/** A model is built once in this colour, in whose place each car's paint draws. */
const KEY = 0xff00ff;

interface Part { first: number; count: number; base: number }
interface Meshes { vertices: ArrayBuffer; index: Uint16Array<ArrayBuffer>; /** The tiers of each model. */ parts: Part[][] }
interface Resources { gpu: Gpu; body: GPURenderPipeline; shadow: GPURenderPipeline; layouts: GPUBindGroupLayout[]; frame: GPUBuffer; cars: GPUBuffer; size: GPUBuffer; vertices: GPUBuffer; index: GPUBuffer; group: GPUBindGroup }

/** All models in one pair of buffers. */
function meshes(): Meshes {
    const built = CARS.map(car => [0, 1].map(tier => {
        const sculpt = new Sculpt(tier);
        car.build(sculpt, KEY);
        return mesh(sculpt.model);
    })), all = built.flat(), count = all.reduce((sum, { position }) => sum + position.length / 3, 0), vertices = new ArrayBuffer(count * VERTEX_BYTES);
    const floats = new Float32Array(vertices), signed = new Int8Array(vertices), bytes = new Uint8Array(vertices), index: number[] = [];
    let base = 0;
    const parts = built.map(tiers => tiers.map(({ position, normal, color, glow, index: triangles }) => {
        const part = { first: index.length, count: triangles.length, base };
        for (let v = 0; v < position.length / 3; v++, base++) {
            const at = base * VERTEX_BYTES, colour = [0, 1, 2].map(k => color[3 * v + k]), painted = colour[0] > 0.98 && colour[1] < 0.02 && colour[2] > 0.98;
            for (let k = 0; k < 3; k++) {
                floats[at / 4 + k] = position[3 * v + k];
                signed[at + 12 + k] = Math.round(127 * normal[3 * v + k]);
                bytes[at + 16 + k] = Math.round(255 * Math.sqrt(colour[k]));
            }
            signed[at + 15] = glow?.[v] ? 127 : 0;
            bytes[at + 19] = painted ? 0 : 255;
        }
        index.push(...Array.from(triangles));
        return part;
    }));
    // A buffer's size is a multiple of 4 bytes.
    if (index.length % 2) index.push(0);
    return { vertices, index: new Uint16Array(index), parts };
}

export class Cars implements Guest {
    newContent = false;
    private readonly data = new ArrayBuffer(4 * CAR_WORDS * MOST);
    private draws: { kind: number; tier: number }[] = [];
    private shaded = 0;
    private made?: Meshes;
    private resources?: Resources;

    /** Puts the cars on their streets for the next frame, whose eye stands at `x`, `y` in world units. */
    place(cars: readonly Car[], x: number, y: number): void {
        const words = new Int32Array(this.data), floats = new Float32Array(this.data), unit = metresPerUnit(y), far = (car: Car) => Math.hypot(car.x - x, car.y - y) * unit;
        // The cars with a shadow come first.
        const sorted = cars.map(car => ({ car, metres: far(car) })).sort((a, b) => a.metres - b.metres).slice(0, MOST);
        this.shaded = sorted.filter(({ metres }) => metres < SHADE_M).length;
        this.draws = sorted.map(({ car, metres }, k) => {
            const model = CARS[car.kind], slip = car.drift / Math.max(car.speed, 3) * model.axle, own = metresPerUnit(car.y);
            const front = pointOn(car.street, car.at + model.axle, car.aside + slip), back = pointOn(car.street, car.at - model.axle, car.aside - slip);
            const along = [(front[0] - back[0]) * own, (back[1] - front[1]) * own, front[2] - back[2]], long = Math.hypot(...along), forward = along.map(v => v / long);
            // Level but for the bank of the road, then square to the way forward.
            const level = Math.hypot(forward[0], forward[1]) || 1, rise = pointOn(car.street, car.at, car.aside + 1)[2] - pointOn(car.street, car.at, car.aside)[2];
            const over = [forward[1] / level, -forward[0] / level, rise], dot = over.reduce((sum, v, i) => sum + v * forward[i], 0), square = over.map((v, i) => v - dot * forward[i]), wide = Math.hypot(...square), right = square.map(v => v / wide);
            const up = [right[1] * forward[2] - right[2] * forward[1], right[2] * forward[0] - right[0] * forward[2], right[0] * forward[1] - right[1] * forward[0]];
            const east = (front[0] + back[0]) / 2, south = (front[1] + back[1]) / 2, at = k * CAR_WORDS, paint = model.paints[Math.min(model.paints.length - 1, Math.floor(car.paint * model.paints.length))];
            words.set([Math.floor(east), Math.floor(south)], at);
            // The van and the camper have their cab at the very front.
            floats.set([
                east - Math.floor(east), south - Math.floor(south), ...right, (front[2] + back[2]) / 2 + LIFT_M, ...forward, model.height > 2 ? 0.36 * model.length : 0.14 * model.length, ...up, 0,
                ...linear(`#${paint.toString(16).padStart(6, '0')}`), 0, model.width / 2, model.length / 2, model.length / 2, model.height,
            ], at + 2);
            return { kind: car.kind, tier: metres < FINE_M ? 0 : 1 };
        });
        this.newContent = true;
    }

    async attach(gpu: Gpu, frame: GPUBuffer): Promise<void> {
        this.resources = undefined;
        const { body, shadow, layouts } = await gpu.once(carPipelines), { vertices, index } = this.made ??= meshes(), { UNIFORM, VERTEX, INDEX, COPY_DST } = GPUBufferUsage;
        const r = {
            gpu, body, shadow, layouts, frame, cars: gpu.buffer('cars', this.data.byteLength, UNIFORM | COPY_DST), size: gpu.buffer('cars', 16, UNIFORM | COPY_DST),
            vertices: gpu.buffer('cars', vertices.byteLength, VERTEX | COPY_DST), index: gpu.buffer('cars', index.byteLength, INDEX | COPY_DST),
        };
        gpu.device.queue.writeBuffer(r.vertices, 0, vertices);
        gpu.device.queue.writeBuffer(r.index, 0, index);
        this.resources = { ...r, group: gpu.device.createBindGroup({ layout: layouts[0], entries: [{ binding: 0, resource: { buffer: frame } }, { binding: 1, resource: { buffer: r.cars } }] }) };
        this.newContent = true;
    }

    detach(): void {
        const r = this.resources;
        this.resources = undefined;
        if (r) for (const buffer of [r.cars, r.size, r.vertices, r.index]) r.gpu.destroy('cars', buffer);
    }

    draw(pass: GPURenderPassEncoder, surface: GPUBindGroup, ground: GPUBindGroup, features: GPUBindGroup): void {
        const r = this.resources;
        this.newContent = false;
        if (!r || !this.draws.length) return;
        r.gpu.device.queue.writeBuffer(r.cars, 0, this.data);
        [r.group, surface, ground, features].forEach((group, k) => pass.setBindGroup(k, group));
        pass.setPipeline(r.body);
        pass.setVertexBuffer(0, r.vertices);
        pass.setIndexBuffer(r.index, 'uint16');
        this.draws.forEach(({ kind, tier }, k) => {
            const { first, count, base } = this.made!.parts[kind][tier];
            pass.drawIndexed(count, 1, first, base, k);
        });
    }

    shade(encoder: GPUCommandEncoder, scene: GPUTexture, depth: GPUTexture, [width, height]: [number, number], surface: GPUBindGroup, ground: GPUBindGroup, features: GPUBindGroup): void {
        const r = this.resources;
        if (!r || !this.shaded) return;
        const { device } = r.gpu;
        device.queue.writeBuffer(r.size, 0, new Float32Array([width, height, 0, 0]));
        const group = device.createBindGroup({ layout: r.layouts[1], entries: [
            { binding: 0, resource: { buffer: r.frame } }, { binding: 1, resource: { buffer: r.cars } }, { binding: 2, resource: depth.createView() }, { binding: 3, resource: { buffer: r.size } },
        ] });
        const pass = encoder.beginRenderPass({
            label: 'car shadows', colorAttachments: [{ view: scene.createView(), loadOp: 'load', storeOp: 'store' }],
            depthStencilAttachment: { view: depth.createView(), depthReadOnly: true },
        });
        pass.setViewport(0, 0, width, height, 0, 1);
        pass.setPipeline(r.shadow);
        [group, surface, ground, features].forEach((g, k) => pass.setBindGroup(k, g));
        pass.draw(36, this.shaded);
        pass.end();
    }
}

async function carPipelines(gpu: Gpu) {
    const { device } = gpu, { surface, ground, features } = gpu.once(layouts), { VERTEX, FRAGMENT } = GPUShaderStage;
    const frame: GPUBindGroupLayoutEntry[] = [{ binding: 0, visibility: VERTEX | FRAGMENT, buffer: { type: 'uniform' } }, { binding: 1, visibility: VERTEX | FRAGMENT, buffer: { type: 'uniform' } }];
    const own = [device.createBindGroupLayout({ entries: frame }), device.createBindGroupLayout({ entries: [...frame, { binding: 2, visibility: FRAGMENT, texture: { sampleType: 'depth' } }, { binding: 3, visibility: FRAGMENT, buffer: { type: 'uniform' } }] })];
    const module = device.createShaderModule({ label: 'cars', code: wgsl('ride/cars.wgsl') }), [body, shaded] = own.map(layout => device.createPipelineLayout({ bindGroupLayouts: [layout, surface, ground, features] })), format = sceneFormat(gpu);
    // The frame keeps the share of its light that the shadow leaves.
    const keep: GPUBlendComponent = { srcFactor: 'zero', dstFactor: 'one-minus-src-alpha' };
    const [first, second] = await Promise.all([
        device.createRenderPipelineAsync({
            label: 'cars', layout: body,
            vertex: { module, entryPoint: 'car_vertex', buffers: [{ arrayStride: VERTEX_BYTES, attributes: [{ shaderLocation: 0, offset: 0, format: 'float32x3' }, { shaderLocation: 1, offset: 12, format: 'snorm8x4' }, { shaderLocation: 2, offset: 16, format: 'unorm8x4' }] }] },
            fragment: { module, entryPoint: 'car_fragment', targets: [{ format }] },
            primitive: { cullMode: 'back' },
            depthStencil: { format: DEPTH, depthWriteEnabled: true, depthCompare: 'greater' },
        }),
        device.createRenderPipelineAsync({
            label: 'car shadows', layout: shaded,
            vertex: { module, entryPoint: 'shadow_vertex' },
            fragment: { module, entryPoint: 'shadow_fragment', targets: [{ format, blend: { color: keep, alpha: keep } }] },
            // As the light pools: the back faces where the frame lies before them.
            primitive: { cullMode: 'front' },
            depthStencil: { format: DEPTH, depthWriteEnabled: false, depthCompare: 'less-equal' },
        }),
    ]);
    return { body: first, shadow: second, layouts: own };
}
