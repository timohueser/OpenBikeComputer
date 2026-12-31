/** Block indexes are immutable within a step folder. A missing map block means empty coverage. */
export type Pointer = { sha256: string; encoding: 'identity' | 'gzip'; bytes: number; decoded_bytes: number };
type Block = Record<string, Pointer>;
type Read = (url: string, init?: RequestInit) => Promise<Response>;

export function blockReader(read: Read, stop?: AbortSignal) {
    const cache = new Map<string, Promise<Block>>();
    async function load(url: string): Promise<Block> {
        const timeout = AbortSignal.timeout(20_000);
        const response = await read(url, { signal: stop ? AbortSignal.any([stop, timeout]) : timeout });
        if (response.status === 404) return {};
        if (!response.ok) throw Object.assign(new Error(`${url}: HTTP ${response.status}`), { status: response.status });
        const bytes = await response.arrayBuffer();
        if (bytes.byteLength > 65536) throw new Error(`Oversized block index at ${url}`);
        return JSON.parse(new TextDecoder().decode(bytes));
    }
    return (url: string) => {
        const entry: Promise<Block> = cache.get(url) ?? load(url).catch(error => {
            if (cache.get(url) === entry) cache.delete(url);
            throw error;
        });
        cache.delete(url);
        cache.set(url, entry);
        // Keep at most 4 MiB of encoded indexes, even on a long trip.
        if (cache.size > 64) cache.delete(cache.keys().next().value!);
        return entry;
    };
}

export function objectUrl(url: string, pointer: Pointer) {
    if (!/^[a-f0-9]{64}$/.test(pointer.sha256)) throw new Error(`Invalid object digest at ${url}`);
    return new URL('/objects/' + pointer.sha256, url).href;
}

export function cellReader(read: Read) {
    const block = blockReader(read);
    return async (url: string): Promise<Response> => {
        const cell = /\/(9|7)-(\d+)-(\d+)\.json$/.exec(url);
        if (!cell) return read(url);
        const [, z, x, y] = cell;
        const index = await block(url.slice(0, -cell[0].length) + `/${+z - 4}-${+x >> 4}-${+y >> 4}.json`);
        const pointer = index[cell[0].slice(1)];
        if (!pointer) throw new Error(`Missing route catalog cell ${url}`);
        const response = await read(objectUrl(url, pointer));
        if (!response.ok) return response;
        if (pointer.encoding === 'identity') return response;
        if (pointer.encoding !== 'gzip' || !response.body) throw new Error(`Invalid route file at ${url}`);
        return new Response(response.body.pipeThrough(new DecompressionStream('gzip')));
    };
}
