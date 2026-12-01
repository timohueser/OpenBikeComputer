// A served tune service on a folder of its own, and requests of it as the owner and the agent.

import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { crc32, deflateSync } from 'node:zlib';
import { environment, serve } from '../hub/src/local.mjs';

export const PIXEL = Uint8Array.from(atob('UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA=='), c => c.charCodeAt(0));
export const folder = () => mkdtempSync(join(tmpdir(), 'tune-'));

export async function service() {
    const env = environment(folder());
    const { origin, close } = await serve(env);
    const as = role => async (method, path, body) => {
        const response = await fetch(origin + path, { method, headers: { authorization: `Basic ${btoa(`x:${role}`)}` }, body: body instanceof Uint8Array ? body : body && JSON.stringify(body) });
        return response.json();
    };
    return { env, origin, close, owner: as('owner'), agent: as('agent') };
}

/** A PNG of one colour, `[red, green, blue]`. */
export function png(width, height, colour) {
    const chunk = (type, body) => {
        const data = Buffer.concat([Buffer.from(type), body]), out = Buffer.alloc(8 + data.length);
        out.writeUInt32BE(body.length, 0);
        data.copy(out, 4);
        out.writeUInt32BE(crc32(data), 4 + data.length);
        return out;
    };
    const header = Buffer.alloc(13);
    header.writeUInt32BE(width, 0);
    header.writeUInt32BE(height, 4);
    header.set([8, 2, 0, 0, 0], 8);
    const row = Buffer.concat([Buffer.from([0]), Buffer.alloc(width * 3, Buffer.from(colour))]);
    return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', header), chunk('IDAT', deflateSync(Buffer.concat(Array(height).fill(row)))), chunk('IEND', Buffer.alloc(0))]);
}
