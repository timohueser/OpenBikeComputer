// The model files of the build (models/model-file.ts), from the device cache or else from beside the bundle.
import { HttpStatusError, withRetry } from '../../download';
import { decodeModels, type Models, type Packed } from '../models/model-file';
import { CAPS, DeviceCache } from '../terrain/device-cache';

/**
 * The model files that the engine loads. A file's name changes with its content, so the device cache keeps each under its
 * address with no version. A load, with its body, tries again after a failure that can pass (`withRetry`): the network, a
 * server error, a rate limit. A file that still fails, that the server refuses (such as one that a deploy removed) or that
 * does not decode warns once: its models draw nothing until the page loads again. What the network gave goes to the device
 * cache once the view is idle (`save`), so a load does not wait for the writes. Each caller's load asks for a frame
 * (`wake`) when it settles.
 */
export class ModelFiles {
    private readonly cache: Promise<DeviceCache | undefined>;
    private readonly loads = new Map<string, Promise<Packed[] | undefined>>();
    private readonly users = new Map<string, number>();
    private readonly fetched = new Map<string, Uint8Array<ArrayBuffer>>();
    /** The files whose load ended, whether or not it failed. */
    private readonly ended = new Map<string, boolean>();
    private loading = 0;
    private arrived = false;
    /** Whether models arrived before the last update. */
    newContent = false;

    constructor(readonly models: Models, private readonly wake: () => void, private readonly stop: AbortSignal) {
        this.cache = DeviceCache.open('models', '', '', CAPS.models).catch(() => undefined);
    }

    /** The models of the file at `url`; undefined where it failed. */
    load(url: string): Promise<Packed[] | undefined> {
        this.users.set(url, (this.users.get(url) ?? 0) + 1);
        let load = this.loads.get(url);
        if (!load) {
            this.loading++;
            this.loads.set(url, (load = this.read(url).then(models => {
                this.loading--;
                if (!this.users.has(url) && models) this.loads.delete(url);
                else this.ended.set(url, !!models);
                return models;
            })));
        }
        // Each caller changes what the frames draw once the load settles, also a caller of a file that arrived earlier.
        return load.then(models => {
            this.arrived ||= !!models;
            this.wake();
            return models;
        });
    }

    /** Each shape that loaded a file releases it on leaving the view. A pending read stays shared. */
    release(url: string): void {
        const users = this.users.get(url)! - 1;
        if (users) return void this.users.set(url, users);
        this.users.delete(url);
        if (this.ended.get(url)) {
            this.ended.delete(url);
            this.loads.delete(url);
        }
    }

    get idle(): boolean {
        return this.loading === 0;
    }

    /** Whether the load of each of these files ended. */
    done(...urls: string[]): boolean {
        return urls.every(url => this.ended.has(url));
    }

    /** Takes what arrived since the last update, once a frame. */
    update(): void {
        this.newContent = this.arrived;
        this.arrived = false;
    }

    /** A file's models; undefined where it failed. */
    private async read(url: string): Promise<Packed[] | undefined> {
        const pending = this.fetched.get(url);
        if (pending) return decodeModels(pending).catch(() => undefined);
        const kept = await this.cache.then(cache => cache?.read(url)).catch(() => undefined);
        if (kept?.length === 1) {
            const models = await decodeModels(new Uint8Array(kept[0].buffer)).catch(() => undefined);
            if (models) return models;
        }
        try {
            const bytes = await withRetry(async () => {
                const response = await fetch(url, { signal: this.stop });
                if (!response.ok) throw new HttpStatusError(url, response.status, response.statusText, response.headers.get('Retry-After'));
                return new Uint8Array(await response.arrayBuffer());
            }, { signal: this.stop });
            const models = await decodeModels(bytes);
            this.fetched.set(url, bytes);
            return models;
        } catch (error) {
            if (!this.stop.aborted) console.warn(`The model file ${url} did not load: ${error instanceof Error ? error.message : error}`);
            return undefined;
        }
    }

    /** Whether files came from the network that the device cache lacks. */
    get unsaved(): boolean {
        return this.fetched.size > 0;
    }

    /** Writes the files that came from the network to the device cache. */
    save(): void {
        for (const [url, bytes] of this.fetched) void this.cache.then(cache => cache?.write(url, [new Uint32Array(bytes.buffer, bytes.byteOffset, bytes.byteLength / 4)])).catch(() => {});
        this.fetched.clear();
    }
}
