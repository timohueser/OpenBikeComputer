// The delivery origin of the measurement run: one HTTPS server on loopback that answers for every host the planner
// calls. The browser maps all names to it, so nothing leaves the browser but through here, and its log is the
// count of what was delivered: a cache hit of the browser never reaches it.
import { execFileSync } from 'node:child_process';
import { X509Certificate, createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { createSecureServer } from 'node:http2';
import https from 'node:https';
import { extname, join, normalize } from 'node:path';
import { brotliCompressSync, brotliDecompressSync, constants, gunzipSync, zstdDecompressSync } from 'node:zlib';
import { family } from './families.mjs';

/** The host of the site. A build named `label` is the planner at `https://SITE/plan/label/`. */
export const SITE = 'openbikecomputer.com';

const TYPES = {
  '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.wasm': 'application/wasm',
  '.svg': 'image/svg+xml', '.woff2': 'font/woff2', '.png': 'image/png', '.jpg': 'image/jpeg', '.webp': 'image/webp', '.txt': 'text/plain',
};
/** The site's host compresses these on the way out; the rest is compressed already. */
const COMPRESSED = new Set(['.html', '.js', '.css', '.json', '.wasm', '.svg', '.txt']);
/** The response headers of a recorded answer that the replay sends again. */
const KEPT = ['content-type', 'content-encoding', 'content-range', 'cache-control', 'etag', 'last-modified', 'vary', 'accept-ranges',
  'access-control-allow-origin', 'access-control-allow-methods', 'access-control-allow-headers', 'access-control-max-age', 'access-control-expose-headers'];
/** The request headers that reach the real host when an answer is recorded. */
const SENT = ['accept', 'accept-encoding', 'origin', 'range', 'content-type', 'access-control-request-method', 'access-control-request-headers'];

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

function certificate(dir) {
  const [key, cert] = [join(dir, 'origin-key.pem'), join(dir, 'origin-cert.pem')];
  if (!existsSync(cert)) {
    execFileSync('openssl', ['req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:prime256v1', '-nodes', '-days', '3650',
      '-subj', '/CN=obc-perf-origin', '-keyout', key, '-out', cert], { stdio: 'ignore' });
  }
  const pem = readFileSync(cert);
  const spki = createHash('sha256').update(new X509Certificate(pem).publicKey.export({ type: 'spki', format: 'der' })).digest('base64');
  return { key: readFileSync(key), cert: pem, spki };
}

/** The body of a route or search question with each number rounded to 10 m, so a click a pixel off asks the recorded question. */
const rounded = body => {
  try {
    return JSON.stringify(JSON.parse(body), (_, value) => typeof value === 'number' ? Math.round(value * 1e4) / 1e4 : value);
  } catch {
    return body.toString('latin1');
  }
};

const keyOf = (method, host, path, range = '', preflight = '', question = '') => createHash('sha256').update([method, host, path, range, preflight, question].join('\n')).digest('hex');
const CATALOGUE = ['maps.openbikecomputer.com', '/planner/catalog.json'];
const plain = ({ headers, body }) => ({ br: brotliDecompressSync, gzip: gunzipSync, zstd: zstdDecompressSync }[headers['content-encoding']] ?? (bytes => bytes))(body);

/** One GET or POST to the real host. The body stays as it came over the wire, compressed. */
const live = (url, method, headers, body) => new Promise((resolve, reject) => {
  const request = https.request(url, { method, headers }, response => {
    const chunks = [];
    response.on('data', chunk => chunks.push(chunk));
    response.on('end', () => resolve({ status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks) }));
    response.on('error', reject);
  });
  request.on('error', reject);
  request.end(body);
});

/**
 * Starts the origin. `dir` keeps the certificate and the recorded answers, `sites` maps a build label to its directory, and
 * `offline` refuses what is not recorded. Returns the port, the log of answers, the settings of the line, and `close`.
 */
export async function startOrigin({ dir, sites, offline = false }) {
  const store = join(dir, 'capture');
  mkdirSync(store, { recursive: true });
  const log = [];
  // One capture is one release: the recorded catalogue names it, and no answer of another release may join it.
  const catalogue = join(store, `${keyOf('GET', ...CATALOGUE)}`);
  const release = existsSync(`${catalogue}.json`) ? JSON.parse(plain({ headers: JSON.parse(readFileSync(`${catalogue}.json`, 'utf8')).headers, body: readFileSync(`${catalogue}.body`) })).active.id : null;
  if (release && !offline) {
    const now = JSON.parse(plain(await live(`https://${CATALOGUE.join('')}`, 'GET', {}))).active.id;
    if (now !== release) throw new Error(`the capture in ${store} is of release ${release}, and the live release is ${now}: replay it with OBC_PERF_OFFLINE=1, or move it away to record the new release`);
  }
  /** `down` and `up` in bytes each second, `latency` in ms of one round trip, `delays` in ms more for a family. */
  const line = { down: Infinity, up: Infinity, latency: 0, delays: {} };
  const connections = new WeakMap();
  let opened = 0;
  const packed = new Map();
  let free = 0;

  async function site(path) {
    const [, label, ...rest] = path.split('?')[0].split('/').slice(1);
    const root = sites[label];
    const file = root && normalize(join(root, rest.join('/') || 'planner.html'));
    if (!file?.startsWith(root) || !existsSync(file) || !statSync(file).isFile()) return { status: 404, headers: {}, body: Buffer.alloc(0) };
    const type = extname(file);
    if (!packed.has(file)) {
      const bytes = readFileSync(file);
      // Quality 4 is what the site's host makes of the entry script; a higher one would flatter the transfer.
      packed.set(file, COMPRESSED.has(type) ? brotliCompressSync(bytes, { params: { [constants.BROTLI_PARAM_QUALITY]: 4 } }) : bytes);
    }
    const body = packed.get(file);
    return {
      status: 200, body,
      headers: {
        'content-type': TYPES[type] ?? 'application/octet-stream', ...COMPRESSED.has(type) && { 'content-encoding': 'br' },
        etag: `"${createHash('sha256').update(body).digest('hex').slice(0, 16)}"`,
        // As the site's host answers: a hashed asset for good, the page with a question each time.
        'cache-control': rest[0] === 'assets' ? 'public, max-age=31536000, immutable' : 'public, max-age=0, must-revalidate',
      },
    };
  }

  async function recorded(entry, request, body) {
    const preflight = entry.method === 'OPTIONS' ? `${request.headers['access-control-request-method']} ${request.headers['access-control-request-headers']}` : '';
    entry.question = body.length ? createHash('sha256').update(rounded(body)).digest('hex').slice(0, 12) : undefined;
    const key = keyOf(entry.method, entry.host, entry.path, entry.range, preflight, entry.question);
    const [meta, bytes] = [join(store, `${key}.json`), join(store, `${key}.body`)];
    if (existsSync(meta)) return { ...JSON.parse(readFileSync(meta, 'utf8')), body: readFileSync(bytes) };
    if (offline) return { status: 504, headers: {}, body: Buffer.alloc(0), missing: true };
    entry.source = 'live';
    const headers = Object.fromEntries(SENT.filter(name => request.headers[name]).map(name => [name, request.headers[name]]));
    const answer = await live(`https://${entry.host}${entry.path}`, entry.method, headers, body);
    const kept = { url: `https://${entry.host}${entry.path}`, method: entry.method, range: entry.range, status: answer.status,
      headers: Object.fromEntries(KEPT.filter(name => answer.headers[name]).map(name => [name, answer.headers[name]])) };
    // A refusal of the moment is not an answer of the release.
    if (answer.status < 500 && answer.status !== 429) {
      writeFileSync(bytes, answer.body);
      writeFileSync(meta, JSON.stringify(kept));
    }
    return { ...kept, body: answer.body };
  }

  async function handle(request, response) {
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = Buffer.concat(chunks);
    const host = (request.headers[':authority'] ?? request.headers.host).split(':')[0];
    // The rest of the site (its icons, the pages around the planner) is recorded like any other host.
    const built = host === SITE && request.url.split('/')[1] === 'plan' && request.url.split('/')[2] in sites;
    const entry = { start: Date.now(), host, path: request.url, method: request.method, range: request.headers.range, source: built ? 'site' : 'capture', status: 0, bytes: 0, state: 'open' };
    // A new connection costs the round trips of TCP and TLS before its first answer.
    const wire = request.stream?.session ?? request.socket;
    const fresh = !connections.has(wire);
    if (fresh) connections.set(wire, ++opened);
    entry.connection = connections.get(wire);
    log.push(entry);
    response.on('close', () => {
      entry.end = Date.now();
      if (entry.state === 'open') entry.state = 'aborted';
    });
    try {
      const answer = built ? await site(request.url) : await recorded(entry, request, body);
      const unchanged = answer.headers.etag && request.headers['if-none-match'] === answer.headers.etag;
      entry.status = unchanged ? 304 : answer.status;
      if (answer.missing) entry.state = 'missing';
      await sleep(line.latency * (fresh ? 3 : 1) + (entry.method === 'OPTIONS' ? 0 : line.delays[family(entry)] ?? 0) + body.length / line.up * 1000);
      response.writeHead(entry.status, unchanged ? { etag: answer.headers.etag, 'cache-control': answer.headers['cache-control'] } : { ...answer.headers, 'content-length': answer.body.length });
      // One line for all answers: a piece waits until the pieces before it have passed.
      for (let at = 0; !unchanged && at < answer.body.length && !response.destroyed; at += 16384) {
        const piece = answer.body.subarray(at, at + 16384);
        if (line.down !== Infinity) {
          free = Math.max(free, Date.now()) + piece.length / line.down * 1000;
          await sleep(free - Date.now());
        }
        if (response.destroyed) break;
        response.write(piece);
        entry.bytes += piece.length;
      }
      if (!response.destroyed && entry.state === 'open') entry.state = 'done';
      response.end();
    } catch (error) {
      entry.state = 'failed';
      entry.error = String(error.message ?? error);
      if (!response.headersSent) response.writeHead(502);
      response.end();
    }
  }

  const { spki, ...pair } = certificate(dir);
  const server = createSecureServer({ ...pair, allowHTTP1: true }, (request, response) => void handle(request, response));
  await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve));
  return { port: server.address().port, spki, release, log, line, close: () => new Promise(resolve => server.close(resolve)) };
}
