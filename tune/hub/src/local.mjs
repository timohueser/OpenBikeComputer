// The tune service on this machine: the Worker's handler in Node, with a folder as the bucket and a
// list in memory as GitHub. For the tests and for a look at the hub without Cloudflare.
//
//   node tune/hub/src/local.mjs [--dir DIR] [--port N]     # the passwords are `owner` and `agent`

import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { handle } from './worker.mjs';

const SITE = fileURLToPath(new URL('../site/', import.meta.url));
const TYPES = { '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.js': 'text/javascript', '.json': 'application/json', '.svg': 'image/svg+xml', '.webp': 'image/webp', '.png': 'image/png', '.jpg': 'image/jpeg', '.woff2': 'font/woff2' };

const etagOf = bytes => createHash('sha256').update(bytes).digest('hex');

/** A folder with the part of the R2 binding that the Worker uses. The etag is the hash of the bytes. */
export class Folder {
    constructor(root) {
        this.root = root;
    }
    #path(key) {
        if (key.split('/').some(part => part === '' || part === '..')) throw new Error(`not a key: ${key}`);
        return join(this.root, key);
    }
    #bytes(key) {
        try {
            return readFileSync(this.#path(key));
        } catch (error) {
            if (error.code === 'ENOENT' || error.code === 'EISDIR') return undefined;
            throw error;
        }
    }
    async get(key) {
        const bytes = this.#bytes(key);
        if (!bytes) return null;
        const response = () => new Response(bytes);
        return {
            etag: etagOf(bytes), size: bytes.length, body: response().body, httpMetadata: { contentType: TYPES[extname(key)] },
            json: () => response().json(), text: () => response().text(), arrayBuffer: () => response().arrayBuffer(),
        };
    }
    // No await between the check and the write: of two conditional writes, one loses, as in R2.
    // `etagDoesNotMatch: '*'` writes only a key that holds nothing.
    async put(key, value, options = {}) {
        const { etagMatches, etagDoesNotMatch } = options.onlyIf ?? {};
        const stored = this.#bytes(key);
        if (etagMatches !== undefined && (!stored || etagOf(stored) !== etagMatches)) return null;
        if (etagDoesNotMatch === '*' && stored) return null;
        const path = this.#path(key);
        mkdirSync(dirname(path), { recursive: true });
        writeFileSync(path, typeof value === 'string' ? value : Buffer.from(value));
        return { key };
    }
}

/** The static files of the hub, as the `ASSETS` binding answers them. */
const assets = {
    async fetch(request) {
        const path = new URL(request.url).pathname;
        const file = join(SITE, path === '/' ? 'index.html' : path.slice(1));
        if (!file.startsWith(SITE) || !statSync(file, { throwIfNoEntry: false })?.isFile()) return new Response('Not found', { status: 404 });
        return new Response(readFileSync(file), { headers: { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream', 'cache-control': 'no-store' } });
    },
};

/** A GitHub that keeps each call and numbers the issues from 1. `fail` makes every call throw. */
export function fakeGithub() {
    const calls = [];
    const call = async (method, path, body) => {
        if (call.fail) throw new Error(call.fail);
        calls.push({ method, path, body });
        return method === 'POST' && path === '/issues' ? { number: calls.filter(c => c.path === '/issues').length } : {};
    };
    call.calls = calls;
    return call;
}

/** The bindings of a service over `dir`. */
export function environment(dir, github = fakeGithub()) {
    return { BUCKET: new Folder(dir), ASSETS: assets, OWNER_PASSWORD: 'owner', AGENT_TOKEN: 'agent', REPO: 'owner/repository', github };
}

/** Serves `env` on a loopback port. Resolves with the origin and a function that stops the server. */
export function serve(env, port = 0) {
    const server = http.createServer(async (incoming, outgoing) => {
        try {
            const chunks = [];
            for await (const chunk of incoming) chunks.push(chunk);
            const method = incoming.method;
            const request = new Request(`http://${incoming.headers.host}${incoming.url}`, {
                method, headers: incoming.headers, body: method === 'GET' || method === 'HEAD' ? undefined : Buffer.concat(chunks),
            });
            const response = await handle(request, env);
            outgoing.writeHead(response.status, Object.fromEntries(response.headers));
            outgoing.end(Buffer.from(await response.arrayBuffer()));
        } catch (error) {
            outgoing.writeHead(500, { 'content-type': 'text/plain' });
            outgoing.end(String(error.stack ?? error));
        }
    });
    return new Promise(resolve => server.listen(port, '127.0.0.1', () => resolve({
        origin: `http://127.0.0.1:${server.address().port}`,
        close: () => new Promise(done => server.close(done)),
    })));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
    const { values } = parseArgs({ options: { dir: { type: 'string', default: join(tmpdir(), 'obc-tune-hub') }, port: { type: 'string', default: '8787' } } });
    mkdirSync(values.dir, { recursive: true });
    const { origin } = await serve(environment(values.dir), Number(values.port));
    console.log(`${origin}  bucket ${values.dir} (${readdirSync(values.dir).length} entries)  passwords: owner, agent`);
}
