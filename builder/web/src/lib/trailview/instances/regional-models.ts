import type { Packed } from '../models/model-file';
import type { Instances, ModelSpec } from './instances';
import type { ModelFiles } from './model-files';

interface Job { url: string; near: boolean; count: number; specs?: ModelSpec[] }

/** Plants and breeds keep a run of catalogue ids. Only a file still wanted by that run may install its meshes. */
export class RegionalModels {
    private readonly active = new Map<number, Job>();

    constructor(private readonly instances: Instances, private readonly files: ModelFiles) {}

    get idle(): boolean {
        for (const job of this.active.values()) if (!job.specs) return false;
        return true;
    }

    get nearIdle(): boolean {
        for (const job of this.active.values()) if (job.near && !job.specs) return false;
        return true;
    }

    want(first: number, url: string | undefined, near: boolean, count: number, build: (models: Packed[]) => ModelSpec[]): void {
        const old = this.active.get(first);
        if (!old && !url) return;
        const install = (job: Job) => job.specs?.forEach((spec, k) => this.instances.replace(first + k, { ...spec, priority: job.near ? 1 : 3 }));
        if (old && old.url === url) {
            if (old.near !== near) {
                old.near = near;
                install(old);
            }
            return;
        }
        if (old) {
            this.active.delete(first);
            this.files.release(old.url);
            for (let k = 0; k < old.count; k++) this.instances.replace(first + k, { tiers: [] });
        }
        if (!url) return;
        const job: Job = { url, near, count };
        this.active.set(first, job);
        void this.files.load(url).then(models => {
            if (this.active.get(first) !== job) return;
            job.specs = models ? build(models) : [];
            install(job);
        });
    }
}
