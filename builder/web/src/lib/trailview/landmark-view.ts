import type { Coordinate } from '../planner/geo';
import { worldPixel } from '../planner/layers/mercator';
import { NEAR } from './frame/camera';
import { CURVATURE, type Frame } from './frame/frame';
import { UNITS } from './frame/space';
import { aboutEye, onImage } from './route/pick';
import type { Terrain } from './terrain/terrain';

interface Picture {
    eye: number[];
    plain: Float32Array;
    depth: GPUTexture;
    pixels: [number, number];
}

/** Depth32Float copies cover the whole texture, including the margin outside the rendered viewport. */
async function readDepth(device: GPUDevice, texture: GPUTexture) {
    const stride = Math.ceil(texture.width / 64) * 64;
    const buffer = device.createBuffer({ size: stride * texture.height * 4, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST });
    try {
        const encoder = device.createCommandEncoder();
        encoder.copyTextureToBuffer({ texture, aspect: 'depth-only' }, { buffer, bytesPerRow: 4 * stride }, [texture.width, texture.height]);
        device.queue.submit([encoder.finish()]);
        await buffer.mapAsync(GPUMapMode.READ);
        const depths = new Float32Array(buffer.getMappedRange()).slice();
        return (x: number, y: number) => NEAR / depths[y * stride + x];
    } finally {
        buffer.destroy();
    }
}

/** Project landmarks and pick visible surfaces from the same depth image of a settled view. */
export async function landmarkView(device: GPUDevice, picture: Picture, frame: Frame, terrain: Terrain, canvas: HTMLCanvasElement) {
    const { eye, plain: m, pixels: [w, h] } = picture, { clientWidth: width, clientHeight: height } = canvas;
    const depth = await readDepth(device, picture.depth);
    async function project(line: readonly Coordinate[]) {
        const probes = new Float64Array(2 * line.length);
        line.forEach((point, i) => probes.set(worldPixel(point, UNITS), 2 * i));
        const ground = await terrain.probeAt(probes);
        return line.map((point, i) => {
            const p = aboutEye(eye, ...frame.local(...point), ground[i]);
            const at = onImage(m, p);
            if (!at || !at.every(v => v >= 0 && v < 1)) return;
            const [u, v] = at, x = Math.floor(u * w), y = Math.floor(v * h);
            const ahead = m[3] * p[0] + m[7] * p[1] + m[11] * p[2];
            // Allow for a summit's own slope and for roofs over a settlement centre.
            const near = ahead - 12 - ahead * 0.005;
            if (depth(x, y) < near && depth(x, Math.max(0, y - 3)) < near) return;
            return { x: u * width, y: v * height, ahead, distance: Math.hypot(...p), above: eye[2] - ground[i] };
        });
    }

    // Camera-axis distance at a CSS pixel. Sky has zero reversed depth, hence infinite distance.
    function depthAt(x: number, y: number) {
        if (x < 0 || y < 0 || x >= width || y >= height) return NaN;
        return depth(Math.floor(x * w / width), Math.floor(y * h / height));
    }

    // Undo viewProjection at the visible pixel, including the curvature of the terrain.
    const sx = m[0] ** 2 + m[4] ** 2, sy = m[1] ** 2 + m[5] ** 2 + m[9] ** 2;
    function surface(x: number, y: number) {
        const u = Math.floor(x * w / width), v = Math.floor(y * h / height);
        if (u < 0 || v < 0 || u >= w || v >= h) return;
        const d = depth(u, v);
        if (!(d < 120000)) return;
        const right = ((2 * u + 1) / w - 1) / sx, up = (1 - (2 * v + 1) / h) / sy;
        const east = eye[0] + d * (m[3] + right * m[0] + up * m[1]);
        const north = eye[1] + d * (m[7] + right * m[4] + up * m[5]);
        const horizontal = Math.hypot(east - eye[0], north - eye[1]);
        const above = -d * (m[11] + up * m[9]) - CURVATURE * horizontal ** 2;
        return { x, y, at: frame.lonLat(east, north), distance: Math.hypot(horizontal, above), above };
    }
    return { width, height, project, depthAt, surface, waterAt: (at: Coordinate) => Number.isFinite(terrain.waterUnder(at)) };
}
