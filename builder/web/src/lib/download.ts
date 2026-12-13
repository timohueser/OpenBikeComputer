// Download one digest-pinned catalog object and refuse bytes that do not match
// the published size and SHA-256. Cells and satellite documents use the same
// verification path so the browser never assembles untrusted input.

export interface BytePin {
    bytes: number;
    sha256: string;
}

/**
 * Why the bytes were refused. The distinction is not cosmetic: `short` is what a
 * connection dropped mid-body looks like once the reader has ended cleanly, and that is
 * worth another attempt. `long` and `checksum` mean the origin served *something else*.
 */
export type VerificationFault = "short" | "long" | "checksum";

export class BytesVerificationError extends Error {
    constructor(
        readonly url: string,
        readonly detail: string,
        readonly fault: VerificationFault = "checksum",
    ) {
        super(`${url}: ${detail}`);
        this.name = "BytesVerificationError";
    }
}

/** A response that came back, but not with a body worth reading. */
export class HttpStatusError extends Error {
    constructor(
        readonly url: string,
        readonly status: number,
        statusText: string,
        /** The `Retry-After` header of the response. */
        readonly retryAfter: string | null = null,
    ) {
        super(`${url}: ${status} ${statusText}`);
        this.name = "HttpStatusError";
    }
}

export interface DownloadProgress {
    received: number;
    total: number;
}

/** How `withRetry` tries again. */
export interface RetryOptions {
    signal?: AbortSignal;
    /** How many times one request goes out before the failure is the answer.
     *  1 disables retrying. */
    attempts?: number;
    /** Injected by tests, so a retry costs no wall clock. A wait ends early when `signal` aborts. */
    sleep?: (ms: number, signal?: AbortSignal) => Promise<void>;
    /** Injected by tests: a number in [0, 1). */
    random?: () => number;
}

export interface DownloadOptions extends RetryOptions {
    onProgress?: (progress: DownloadProgress) => void;
    fetchImpl?: typeof fetch;
    digest?: (bytes: Uint8Array) => Promise<ArrayBuffer>;
}

/**
 * Five attempts. Without a `Retry-After` of a refusal the waits are 1, 2, 4 and 8 s: a block of the CDN's rate rule
 * lasts 10 s and comes as a network error without one, so the waits outlast it. Each wait takes a random 0 to 50 %
 * more, so clients that a server refused together do not come back together. A refusal that asks for more than
 * LONGEST_WAIT_MS is not waited for. A cell set is hundreds of objects, and a connection that the CDN drops part-way
 * through one would otherwise throw the whole download away.
 */
const DEFAULT_ATTEMPTS = 5;
const FIRST_WAIT_MS = 1000;
const LONGEST_WAIT_MS = 60_000;

/** A server that refuses for now. */
const refusal = (status: number) => status === 429 || status === 503;

/** A network error while the browser is offline: no wait mends it soon. */
class Offline {
    constructor(readonly error: unknown) {}
}

/**
 * Whether another attempt could plausibly answer differently.
 *
 * Deliberately narrow on the response side: a 404 or a 403 is the catalog and the store
 * disagreeing, and hammering it neither fixes that nor tells the user anything new. The
 * open-ended `true` at the end is for what `fetch` throws — a dropped connection, a DNS
 * blip, a reset — which is the whole point.
 */
function worthRetrying(cause: unknown): boolean {
    if (cause instanceof Offline) return false;
    if (cause instanceof BytesVerificationError) return cause.fault === "short";
    if (cause instanceof HttpStatusError) {
        return cause.status >= 500 || cause.status === 408 || cause.status === 429;
    }
    // An abort is the caller's decision, not a transport failure.
    if (cause instanceof DOMException && cause.name === "AbortError") return false;
    if (cause instanceof Error && cause.name === "AbortError") return false;
    return true;
}

/**
 * The wait that a `Retry-After` header asks for: digits are seconds, and an HTTP date names a weekday or a month.
 * Undefined for any other value, which `Date.parse` might still read, such as "1.5".
 */
function retryAfterMs(header: string | null): number | undefined {
    const value = header?.trim() ?? "";
    if (/^\d+$/.test(value)) return Number(value) * 1000;
    if (!/Mon|Tue|Wed|Thu|Fri|Sat|Sun|Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec/i.test(value)) return undefined;
    const ms = Date.parse(value) - Date.now();
    return Number.isNaN(ms) ? undefined : Math.max(0, ms);
}

/** The wait before retry `n` (from 0) after `cause`, without the spread; undefined where another attempt cannot help. */
function retryWait(cause: unknown, n: number): number | undefined {
    if (!worthRetrying(cause)) return undefined;
    const asked = cause instanceof HttpStatusError && refusal(cause.status) ? retryAfterMs(cause.retryAfter) : undefined;
    if (asked === undefined) return FIRST_WAIT_MS * 2 ** n;
    return asked > LONGEST_WAIT_MS ? undefined : asked;
}

const pause = (ms: number, signal?: AbortSignal) => new Promise<void>((resolve, reject) => {
    const abort = () => {
        clearTimeout(timer);
        reject(signal!.reason);
    };
    const timer = setTimeout(() => {
        signal?.removeEventListener("abort", abort);
        resolve();
    }, ms);
    signal?.addEventListener("abort", abort, { once: true });
});

/**
 * Run `attempt` until it succeeds, refuses in a way another try cannot mend, or runs out
 * of attempts.
 *
 * Exported because the catalog root is fetched before there is anything to pin it
 * against, and a dropped connection there is just as fatal to the run as one in the
 * middle of a cell.
 */
export async function withRetry<T>(attempt: () => Promise<T>, opts: RetryOptions = {}): Promise<T> {
    const attempts = Math.max(1, opts.attempts ?? DEFAULT_ATTEMPTS), { signal, sleep = pause, random = Math.random } = opts;
    for (let n = 0; ; n++) {
        try {
            return await attempt();
        } catch (cause) {
            const wait = retryWait(cause, n);
            // The signal is checked as well as the error: an aborted run must not
            // spend its wait sleeping before it agrees to stop.
            if (n + 1 >= attempts || signal?.aborted || wait === undefined) throw cause;
            await sleep(wait * (1 + random() / 2), signal);
        }
    }
}

/**
 * `fetch` that waits out a server that refuses for now: a 429 or a 503, or a network error, which is how the browser
 * shows a Cloudflare block (it comes without CORS headers). It tries again as `withRetry` does. After the last attempt
 * the answer is the last response or error. An abort of `init.signal` ends a wait and is never retried, nor is a
 * network error while the browser is offline. No DOM use, so a worker can call it.
 */
export async function patientFetch(url: string | URL, init: RequestInit = {}, opts: RetryOptions & { fetchImpl?: typeof fetch } = {}): Promise<Response> {
    let refused: Response | undefined;
    try {
        return await withRetry(async () => {
            // A refusal that is tried again is not read; the cancel of a body that failed rejects.
            void refused?.body?.cancel().catch(() => {});
            refused = undefined;
            const response = await (opts.fetchImpl ?? fetch)(url, init).catch((error: unknown) => {
                throw globalThis.navigator?.onLine === false ? new Offline(error) : error;
            });
            if (!refusal(response.status)) return response;
            refused = response;
            throw new HttpStatusError(String(url), response.status, response.statusText, response.headers.get("Retry-After"));
        }, { ...opts, signal: init.signal ?? undefined });
    } catch (error) {
        if (error instanceof Offline) throw error.error;
        if (!(error instanceof HttpStatusError && refused)) throw error;
        init.signal?.throwIfAborted();
        return refused;
    }
}

async function subtleDigest(bytes: Uint8Array): Promise<ArrayBuffer> {
    if (!globalThis.crypto?.subtle) {
        throw new Error(
            "this browser exposes no WebCrypto (a secure context is required), " +
                "so the download cannot be verified",
        );
    }
    return globalThis.crypto.subtle.digest("SHA-256", bytes as unknown as BufferSource);
}

function toHex(digest: ArrayBuffer): string {
    return [...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

/**
 * One digest-pinned object, fetched again if the first answer was a torn body rather
 * than a different one.
 *
 * Retrying is safe *because* every object is pinned: an attempt that returns the wrong
 * bytes cannot be mistaken for the right ones. Progress is reported per attempt and
 * therefore restarts from zero on a retry — callers track the in-flight figure as an
 * absolute, not a running sum.
 */
export async function fetchVerified(
    url: string,
    pin: BytePin,
    opts: DownloadOptions = {},
): Promise<Uint8Array> {
    return withRetry(() => fetchOnce(url, pin, opts), opts);
}

async function fetchOnce(url: string, pin: BytePin, opts: DownloadOptions): Promise<Uint8Array> {
    const response = await (opts.fetchImpl ?? globalThis.fetch)(url, { signal: opts.signal });
    if (!response.ok) throw new HttpStatusError(url, response.status, response.statusText, response.headers.get("Retry-After"));

    const total = pin.bytes;
    let bytes: Uint8Array;
    if (response.body) {
        const reader = response.body.getReader();
        const chunks: Uint8Array[] = [];
        let received = 0;
        for (;;) {
            const { done, value } = await reader.read();
            if (done) break;
            chunks.push(value);
            received += value.byteLength;
            if (received > total) {
                void reader.cancel();
                throw new BytesVerificationError(
                    url,
                    `the download is longer than the catalog's ${total} bytes`,
                    "long",
                );
            }
            opts.onProgress?.({ received, total });
        }
        bytes = new Uint8Array(received);
        let offset = 0;
        for (const chunk of chunks) {
            bytes.set(chunk, offset);
            offset += chunk.byteLength;
        }
    } else {
        bytes = new Uint8Array(await response.arrayBuffer());
        opts.onProgress?.({ received: bytes.byteLength, total });
    }

    if (bytes.byteLength !== total) {
        throw new BytesVerificationError(url, `expected ${total} bytes, got ${bytes.byteLength}`, "short");
    }
    const actual = toHex(await (opts.digest ?? subtleDigest)(bytes));
    if (actual !== pin.sha256) {
        throw new BytesVerificationError(
            url,
            `checksum mismatch — the catalog says ${pin.sha256.slice(0, 12)}…, ` +
                `the download is ${actual.slice(0, 12)}…`,
        );
    }
    return bytes;
}

/** Save a Blob as a file. A Blob is what a browser can spill to disk rather than keep in the tab's heap. */
export function saveBlob(blob: Blob, filename: string): void {
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = filename;
    anchor.click();
    // Deliberately never revoked. Firefox resolves the URL when the user *accepts* the
    // save dialog, not when `click()` runs — a revoke on a timer is a race that kills the
    // download and strands a `.part` file. The cost is one registry entry per save, and
    // the registry dies with the document.
}
