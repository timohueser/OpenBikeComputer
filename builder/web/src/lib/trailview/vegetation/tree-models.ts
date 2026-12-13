import { dayOfYear } from '../ground/rules';
import type { Instances, ModelSpec } from '../instances/instances';
import type { ModelFiles } from '../instances/model-files';
import type { Packed } from '../models/model-file';
import { SEASONS } from '../rules/regions';
import { phasesOn } from './phenology';

/** Trees stand within this many metres of the eye: the stamps of main roads reach 4 km. */
export const TREE_REACH_M = 4500;
/**
 * The mesh tiers of a tree: three levels of detail, and where each ends for a tree TREE_SIZE_M tall; a
 * tree of another height switches where it draws as large. Impostors follow to the reach.
 */
const TIERS_M = [60, 300, 700], TREE_SIZE_M = 25;

/** Catalogue ids of a species and its seasonal crowns. A shrub may use the same file with a different tie. */
interface Entry {
    model: string; tie: number; evergreen: boolean; index: number; own: (number | undefined)[];
    regions: Set<number>; priority: number;
}
/** The regions whose trees and plants the view can show (`reach`), and those of the near field (`near`). */
export interface Reach { reach: Set<number>; near: Set<number> }
/** Whether two sets of regions share one. */
export function meets(a: Set<number>, b: Set<number>): boolean {
    for (const region of a) if (b.has(region)) return true;
    return false;
}

/** One job per file in reach. A null result is a failed load. */
interface Job { model: string; url: string; seasonal: boolean; near: boolean; started?: boolean; result?: Packed | null }

/**
 * Each species draws its summer crown in the colours of the phase until the phase's own model
 * arrives. All users of a file share one job. The last user leaving releases its decoded meshes.
 */
export class TreeModels {
    private readonly entries = new Map<string, Entry>();
    private readonly jobs = new Map<string, Job>();
    private loading = 0;
    private phases = new Set<number>();
    private day?: number;
    private wanted?: Reach;
    private stale = false;
    newContent = false;

    /** `near` gives the models about the eye, each with its share of the trees there. */
    constructor(private readonly instances: Instances, private readonly near: () => Map<string, number>, private readonly files: ModelFiles, private readonly loads: number) {}

    get idle(): boolean {
        for (const job of this.jobs.values()) if (job.result === undefined) return false;
        return !this.stale && !this.loading;
    }

    get nearIdle(): boolean {
        for (const job of this.jobs.values()) if (job.near && job.result === undefined) return false;
        return !this.stale;
    }

    /** The stable id of a model in the species, plant and row tables. */
    index(region: number, model: string, evergreen = false, tie = 0): number | undefined {
        const key = `${model}|${evergreen}|${tie}`;
        let entry = this.entries.get(key);
        if (!entry) {
            const index = this.instances.add({ tiers: [] });
            if (index === undefined) return undefined;
            const own = this.files.models.trees[model]?.crowns.map(file => file && !evergreen ? this.instances.add({ tiers: [] }) : undefined) ?? [];
            this.entries.set(key, entry = { model, evergreen, tie, index, own, regions: new Set(), priority: 0 });
        }
        entry.regions.add(region);
        return entry.index;
    }

    /** Only entries and phases in reach supply meshes to the instance pools. */
    update(date: string, reach: Reach): void {
        const day = dayOfYear(date);
        this.newContent = day !== this.day;
        if (this.newContent) {
            this.day = this.instances.day = day;
            this.phases = phasesOn(day);
            this.stale = true;
        }
        if (this.wanted !== reach) {
            this.wanted = reach;
            for (const entry of this.entries.values()) {
                const priority = meets(entry.regions, reach.near) ? 1 : meets(entry.regions, reach.reach) ? 3 : 0;
                if (priority === entry.priority) continue;
                entry.priority = priority;
                this.stale = true;
                if (!priority) {
                    this.instances.replace(entry.index, { tiers: [] });
                    for (const id of entry.own) if (id !== undefined) this.instances.replace(id, { tiers: [] });
                }
            }
        }
        if (!this.stale) return;
        this.ask();
        this.stale = false;
        this.newContent = true;
        for (const entry of this.entries.values()) if (entry.priority) this.install(entry);
    }

    /** A seasonal crown needs the summer model for its impostor and fallback. */
    private ask(): void {
        const wanted = new Set<string>();
        const use = ({ model, priority }: Entry, url: string, seasonal: boolean) => {
            const job = this.jobs.get(url) ?? { model, url, seasonal, near: false };
            job.near = priority === 1 || (wanted.has(url) && job.near);
            wanted.add(url);
            this.jobs.set(url, job);
            return job.result;
        };
        for (const entry of this.entries.values()) {
            const tree = this.files.models.trees[entry.model];
            if (!entry.priority || !tree || !use(entry, tree.summer, false)) continue;
            for (const phase of this.phases) {
                const url = tree.crowns[phase];
                if (url && entry.own[phase] !== undefined) use(entry, url, true);
            }
        }
        for (const [url, job] of this.jobs) if (!wanted.has(url)) {
            if (job.started) this.files.release(url);
            this.jobs.delete(url);
        }
        if (this.loading >= this.loads) return;
        const waiting = [...this.jobs.values()].filter(job => !job.started);
        if (!waiting.length) return;
        const near = this.near(), share = (job: Job) => near.get(job.model) ?? 0;
        waiting.sort((a, b) => +a.seasonal - +b.seasonal || +b.near - +a.near || share(b) - share(a));
        for (const job of waiting.slice(0, this.loads - this.loading)) {
            job.started = true;
            this.loading++;
            void this.files.load(job.url).then(models => {
                this.loading--;
                if (this.jobs.get(job.url) === job) {
                    job.result = models?.[0] ?? null;
                    this.stale = true;
                }
                this.ask();
            });
        }
    }

    private install({ model, evergreen, index, own, priority, tie }: Entry): void {
        const tree = this.files.models.trees[model], leafy = tree && this.jobs.get(tree.summer)?.result;
        if (!leafy) return;
        const spec = ({ tiers, shape }: Packed): ModelSpec => ({
            tiers: tiers.map((mesh, t) => ({ mesh, until: TIERS_M[t] })), shape, impostor: { until: TREE_REACH_M }, tie, sized: TREE_SIZE_M, priority,
        });
        const phases = evergreen ? undefined : SEASONS.map((_, phase) => {
            const id = own[phase], tone = tree.tones[phase] ?? undefined;
            const crown = this.phases.has(phase) && this.jobs.get(tree.crowns[phase] ?? '')?.result;
            if (id !== undefined) {
                this.instances.replace(id, crown ? { ...spec(crown), priority: priority + 1 } : { tiers: [] });
                if (crown) return { model: id, impostor: tone ? index : id, tone };
            }
            return { model: index, tone };
        });
        this.instances.replace(index, { ...spec(leafy), phases });
    }
}
