// The stamp process of the `obc data` step `planner/trailview-stamps` (host/obc-trailview-features/src/stamps.rs).
// All numbers are little-endian. It writes the stamp version first: a u32 length and its UTF-8. Then it reads
// feature tiles until standard input ends, each a u8 zoom, u32 x, u32 y, u32 length and the tile body, and writes
// for each the u32 count of its baked nodes, each a u8 level, u32 x, u32 y, u32 length and the node bytes.
//
//   node builder/web/scripts/trailview-stamps.mjs < tiles > nodes
//   node builder/web/scripts/trailview-stamps.mjs --version

import { writeFileSync } from 'node:fs';

// The bundle module is TypeScript, which Node runs from 22.18 on.
const [major, minor] = process.versions.node.split('.').map(Number);
if (major < 22 || (major === 22 && minor < 18)) {
    console.error(`trailview-stamps: Node ${process.versions.node} runs no TypeScript module; it needs 22.18 or newer`);
    process.exit(1);
}
const { stampBundle } = await import('../vite/stamp-bundle.ts').catch(error => {
    console.error(`trailview-stamps: ${error.message}; run \`npm ci --prefix builder/web\` first`);
    process.exit(1);
});
const { code, version } = await stampBundle();
if (process.argv[2] === '--version') {
    writeFileSync(1, version);
    process.exit(0);
}
// The stamp worker sets `self.onmessage`. Standard output holds the frames, so the stamp code logs to standard error.
globalThis.self = globalThis;
console.log = console.info = console.debug = console.error;
const { bakeTile } = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`);

const write = chunk => new Promise((resolve, reject) => process.stdout.write(chunk, error => (error ? reject(error) : resolve())));
const u32 = value => {
    const out = Buffer.alloc(4);
    out.writeUInt32LE(value);
    return out;
};
const place = (z, x, y, length) => {
    const out = Buffer.alloc(13);
    out.writeUInt8(z, 0);
    out.writeUInt32LE(x, 1);
    out.writeUInt32LE(y, 5);
    out.writeUInt32LE(length, 9);
    return out;
};

/** The next `n` bytes of standard input; null at its end where `last` allows it. */
const input = process.stdin[Symbol.asyncIterator]();
let held = Buffer.alloc(0);
async function read(n, last = false) {
    while (held.length < n) {
        const { value, done } = await input.next();
        if (done) {
            if (last && !held.length) return null;
            throw new Error(`standard input ends inside a tile: ${held.length} of ${n} bytes`);
        }
        held = Buffer.concat([held, value]);
    }
    const out = held.subarray(0, n);
    held = held.subarray(n);
    return out;
}

await write(Buffer.concat([u32(Buffer.byteLength(version)), Buffer.from(version)]));
for (let head; (head = await read(13, true)); ) {
    const tile = { level: head.readUInt8(0), x: head.readUInt32LE(1), y: head.readUInt32LE(5) };
    const body = await read(head.readUInt32LE(9));
    const nodes = await bakeTile(tile, body.buffer.slice(body.byteOffset, body.byteOffset + body.byteLength));
    await write(Buffer.concat([u32(nodes.length), ...nodes.flatMap(([node, bytes]) => [place(node.level, node.x, node.y, bytes.byteLength), bytes])]));
}
