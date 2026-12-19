import { describe, expect, it, onTestFinished, vi } from 'vitest';
import { EMPTY_MESHES, encodeNode } from './node-bytes';
import { Structures } from '../structures/structures';
import { Stamps, type BakedNodes } from './stamps';
import { stampRank } from './terrain';
import type { Node } from './lod';
import type { Request } from './stamp-worker';
import { BUDGETS, MiB } from '../budget';

const WORKER = { ...EMPTY_MESHES, anchors: new ArrayBuffer(4) };
const name = ({ level, x, y }: Node) => `${level}/${x}/${y}`;

/**
 * Stamp workers whose structure meshes hold a 4-byte `anchors` (so they are a worker's). `jobs` are the jobs in the
 * order in which the workers got them, which is the order in which a worker takes them; `posts` name the worker of each,
 * by the order of the workers' start, and whether the body of its tile came with it. `answer` answers the first `count`
 * jobs that wait, `answerJob` the job named `job`. Without `held` each job answers at once.
 */
function fakeWorker(held = false, floors: Float64Array | null = null) {
    const jobs: string[] = [], posts: { worker: number; job: string; body: boolean }[] = [], waiting: { job: string; answer: () => void }[] = [];
    let started = 0;
    Object.assign(globalThis, {
        Worker: class {
            private readonly index = started++;
            onmessage?: (event: { data: unknown }) => void;
            postMessage({ id, what, node, body }: { id: number; what: Request; node: Node; body?: ArrayBuffer }) {
                const job = `${what} ${name(node)}`;
                jobs.push(job);
                posts.push({ worker: this.index, job, body: body !== undefined });
                const stamps = { data: null, heights: false, mask: false, water: null, meshes: null, floors, portals: null };
                const answer = () => this.onmessage?.({ data: { id, result: what === 'meshes' ? WORKER : stamps } });
                if (held) waiting.push({ job, answer });
                else queueMicrotask(answer);
            }
            terminate() {}
        },
    });
    return {
        jobs,
        posts,
        answer: (count = waiting.length) => waiting.splice(0, count).forEach(({ answer }) => answer()),
        answerJob: (job: string) => {
            const at = waiting.findIndex(held => held.job === job);
            if (at < 0) throw new Error(`no job ${job} waits`);
            waiting.splice(at, 1)[0].answer();
        },
    };
}

const settle = () => new Promise(resolve => setTimeout(resolve, 0));

/** The features of `node` through Stamps with the stamp layer `baked`, once nothing is on its way. */
async function load(node: Node, baked: BakedNodes) {
    const { jobs } = fakeWorker();
    const stamps = new Stamps(async () => new ArrayBuffer(8), () => {}, new AbortController().signal, baked);
    expect(stamps.get(node)).toBeUndefined();
    stamps.send(() => 0);
    for (let i = 0; i < 20 && (stamps.loading || !stamps.known(node)); i++) await settle();
    return { features: stamps.known(node), jobs };
}

const L12 = { level: 12, x: 2143, y: 1443 }, L15 = { level: 15, x: 17153, y: 11551 };
const mask = (bits: number) => new Uint8Array(new Uint16Array([bits]).buffer);
const corrupt = new Uint8Array([3, 0, 0, 0, 1]);

describe('stamps from the stamp layer', () => {
    it.each(['packed', 'missing'])('gives the camera its floor before a late mesh (%s) without releasing the node', async source => {
        const x = L15.x * 2 ** 15, y = L15.y * 2 ** 15;
        const { jobs } = fakeWorker(false, new Float64Array([x, y, x + 100, y, 106, 106, 2]));
        let release!: () => void;
        const held = new Promise<void>(resolve => { release = resolve; });
        const changed = vi.fn();
        const stamps = new Stamps(async () => new ArrayBuffer(8), changed, new AbortController().signal, async z => {
            if (z === 13) return mask(1 << 13);
            await held;
            return source === 'packed' ? encodeNode(EMPTY_MESHES) : undefined;
        });
        const structures = new Structures(stamps);
        stamps.get(L15);
        stamps.send(() => 0);
        await settle();
        expect(changed).toHaveBeenCalled();
        expect(stamps.get(L15)).toBeUndefined();
        expect(structures.floor(x, y, 99)).toBe(106);
        expect(structures.floor(x + 5, y, 105, 107, 100)).toBe(106);
        expect(structures.floor(x + 5, y, 99, 101, 100)).toBeUndefined();
        release();
        await vi.waitFor(() => expect(stamps.loading).toBe(false));
        expect(structures.floor(x, y, 99)).toBe(106);
        expect(stamps.known(L15)?.meshes).toEqual(source === 'packed' ? EMPTY_MESHES : WORKER);
        expect(jobs).toEqual(source === 'packed' ? [`stamps ${name(L15)}`] : [`stamps ${name(L15)}`, `meshes ${name(L15)}`]);
    });

    it('come from the worker where a node does not decode', async () => {
        const coarse = await load(L12, async () => corrupt);
        expect(coarse.jobs).toEqual([`stamps ${name(L12)}`]);
        // The mask holds the node (bit 1 + 4 × 3), but its bytes are corrupt: the worker's structure job makes the meshes.
        const owner = await load(L15, async z => (z === 13 ? mask(1 << 13) : corrupt));
        expect(owner.jobs).toEqual([`stamps ${name(L15)}`, `meshes ${name(L15)}`]);
        expect(owner.features?.meshes).toBe(WORKER);
    });

    it('give an owner node that the mask does not hold no meshes, without a request', async () => {
        const asked: number[] = [];
        const owner = await load(L15, async z => (asked.push(z), z === 13 ? mask(1 << 2) : corrupt));
        expect(asked).toEqual([13]);
        expect(owner.jobs).toEqual([`stamps ${name(L15)}`]);
        expect(owner.features?.meshes).toEqual(EMPTY_MESHES);
    });
});

describe('the stamp requests', () => {
    it('go out as answers come, the last frame\'s wishes by rank, without another frame', async () => {
        fakeWorker();
        const stamps = new Stamps(async () => new ArrayBuffer(8), () => {}, new AbortController().signal);
        // More wishes than requests in flight.
        const nodes = Array.from({ length: 12 }, (_, i) => ({ level: L15.level, x: L15.x + i, y: L15.y }));
        for (const node of nodes) stamps.get(node);
        stamps.send(node => node.x);
        for (let i = 0; i < 40 && (stamps.loading || nodes.some(node => !stamps.known(node))); i++) await settle();
        expect(nodes.filter(node => !stamps.known(node)?.meshes)).toEqual([]);
    });
});

describe('a node whose tile failed', () => {
    it('waits as one without features, then is asked for again where a frame only reads it', async () => {
        const { jobs } = fakeWorker();
        let failing = true, later = 0;
        const now = Date.now.bind(Date);
        vi.spyOn(Date, 'now').mockImplementation(() => now() + later);
        onTestFinished(() => void vi.restoreAllMocks());
        const tiles = async () => {
            if (failing) throw new Error('A tile failed.');
            return new ArrayBuffer(8);
        };
        const stamps = new Stamps(tiles, () => {}, new AbortController().signal);
        stamps.get(L15);
        stamps.send(() => 0);
        for (let i = 0; i < 20 && stamps.loading; i++) await settle();
        expect(stamps.known(L15)?.data).toBeNull();
        expect(jobs).toEqual([]);
        // Every wait ends; a drawn page only reads the node.
        failing = false;
        later = 120_000;
        expect(stamps.known(L15)).toBeUndefined();
        stamps.send(() => 0);
        for (let i = 0; i < 20 && (stamps.loading || !stamps.known(L15)); i++) await settle();
        expect(jobs).toEqual([`stamps ${name(L15)}`, `meshes ${name(L15)}`]);
    });
});

describe('the stamped-node cache', () => {
    it('keeps the nodes of a still view past its cap, and evicts them once the view reads others', async () => {
        const { jobs } = fakeWorker();
        // Room for three nodes of no bytes but their entry's 64; each view reads five.
        const budget = { ...BUDGETS.phone, caps: { ...BUDGETS.phone.caps, nodes: (3 * 64) / MiB } };
        const stamps = new Stamps(async () => new ArrayBuffer(8), () => {}, new AbortController().signal, undefined, undefined, budget);
        const row = (y: number) => Array.from({ length: 5 }, (_, i) => ({ level: L12.level, x: L12.x + i, y }));
        const nodes = row(L12.y), others = row(L12.y + 1);
        // `after` is read after the frame's `send`, before its arrivals, as the probe reads the water under the eye.
        const frame = async (view: Node[], after?: Node) => {
            const known = view.filter(node => stamps.get(node)).length;
            stamps.send(() => 0);
            if (after) stamps.known(after);
            await settle();
            return known;
        };
        for (let i = 0; i < 6; i++) await frame(nodes);
        expect([await frame(nodes), await frame(nodes)]).toEqual([nodes.length, nodes.length]);
        expect(jobs).toEqual(nodes.map(node => `stamps ${name(node)}`));
        // A turn to the others and back: the others' arrivals evict the first five but the one read after the send.
        await frame(others, nodes[0]);
        for (let i = 0; i < 5; i++) await frame(others);
        for (let i = 0; i < 6; i++) await frame(nodes);
        expect(jobs).toEqual([...nodes, ...others, ...nodes.slice(1)].map(node => `stamps ${name(node)}`));
    });
});

describe('the stamp workers', () => {
    it('build independent tiles together, with only one mesh job per worker ahead of new wishes', async () => {
        const { jobs, answer, answerJob } = fakeWorker(true);
        const stamps = new Stamps(async () => new ArrayBuffer(8), () => {}, new AbortController().signal);
        const [a, b, east] = [0, 1, 4].map(dx => ({ ...L15, x: L15.x + dx }));
        for (const node of [b, a, east]) stamps.get(node);
        stamps.send((node, meshes) => meshes ? node.x : 0);
        await settle();
        answer();
        await settle();
        const mesh = (node: Node) => `meshes ${name(node)}`;
        expect(jobs.slice(3).sort()).toEqual([mesh(a), mesh(east)].sort());
        answerJob(mesh(a));
        await settle();
        expect(jobs.slice(5)).toEqual([mesh(b)]);
        answer();
        await settle();
        expect(stamps.loading).toBe(false);
    });

    it('take each job on the worker of its tile, each with `loads.stamps` on their way at most', async () => {
        const { posts, answerJob } = fakeWorker(true);
        const budget = { ...BUDGETS.desktop, stampWorkers: 3, loads: { ...BUDGETS.desktop.loads, stamps: 2 } };
        const stamps = new Stamps(async () => new ArrayBuffer(8), () => {}, new AbortController().signal, undefined, undefined, budget);
        // Level-14 nodes of three zoom-13 feature tiles that share edges: A, B east of it, C south of it.
        const at = (dx: number, dy: number, i = 0) => ({ level: 14, x: 8576 + 2 * dx + (i & 1), y: 5774 + 2 * dy + (i >> 1) });
        const a = [0, 1, 2].map(i => at(0, 0, i)), b = at(1, 0), c = at(0, 1), job = (node: Node) => `stamps ${name(node)}`;
        const nodes = [...a, b, c];
        for (const node of nodes) stamps.get(node);
        stamps.send(node => nodes.indexOf(node));
        await settle();
        // The third node of A waits for its worker; B and C pass it, each on a worker of its own.
        expect(posts.map(post => post.job)).toEqual([a[0], a[1], b, c].map(job));
        const worker = Object.fromEntries(posts.map(post => [post.job, post.worker]));
        expect(worker[job(a[1])]).toBe(worker[job(a[0])]);
        expect(new Set([a[0], b, c].map(node => worker[job(node)])).size).toBe(3);
        answerJob(job(a[0]));
        await settle();
        expect(posts.slice(4)).toEqual([{ worker: worker[job(a[0])], job: job(a[2]), body: false }]);
    });
});

describe('the structure meshes of an owner node', () => {
    const owners = [0, 1, 2].map(i => ({ level: 15, x: L15.x + i, y: L15.y })), near = (i: number) => ({ level: 18, x: 8 * L15.x + i, y: 8 * L15.y });
    /** Stamps on one worker that holds its answers, so the jobs of every tile wait in one order, after a frame that wishes for `nodes` with `rank`. */
    const frame = async (nodes: Node[], rank: (node: Node) => number) => {
        const worker = fakeWorker(true), stamps = new Stamps(async () => new ArrayBuffer(8), () => {}, new AbortController().signal, undefined, undefined, { ...BUDGETS.desktop, stampWorkers: 1 });
        const wish = async (more: Node[], order: (node: Node) => number) => {
            for (const node of more) stamps.get(node);
            stamps.send(order);
            await settle();
        };
        const answer = async (count?: number) => {
            worker.answer(count);
            await settle();
        };
        const answerJob = async (job: string) => {
            worker.answerJob(job);
            await settle();
        };
        await wish(nodes, rank);
        return { stamps, jobs: worker.jobs, wish, answer, answerJob };
    };

    it('go one at a time after the wishes about the eye and before the farther ones, and pass no wish of a lower rank on its way', async () => {
        // In the terrain's rank: the owner nodes hold the eye, so their stamps are first, and their structure jobs come
        // after every first wish. Twelve far wishes follow, more than go out at once; then nine wishes about the eye.
        const far = Array.from({ length: 12 }, (_, i) => near(i)), eye = Array.from({ length: 9 }, (_, i) => near(20 + i)), about = new Set(eye.map(name));
        const stampsOf = (nodes: Node[]) => nodes.map(node => `stamps ${name(node)}`), meshesOf = (node: Node) => `meshes ${name(node)}`;
        const rank = (owner: (node: Node) => number) => (node: Node, meshes?: boolean) =>
            node.level === 15 ? stampRank(true, owner(node), meshes) : stampRank(about.has(name(node)), about.has(name(node)) ? 5 : 10, meshes);
        const { stamps, jobs, wish, answer } = await frame([...owners, ...far], rank(node => node.x - L15.x));
        expect(jobs).toEqual(stampsOf([...owners, ...far.slice(0, 5)]));
        // The owner nodes' stamps came: the structure job of the first goes before the far wishes that it outranks.
        await answer(3);
        expect(jobs.slice(8)).toEqual([meshesOf(owners[0]), ...stampsOf(far.slice(5, 8))]);
        // The camera moves: the wishes about the eye come, and the last owner node ranks first. No other structure job
        // goes while one is on its way, nor while a wish about the eye waits or is on its way.
        await wish(eye, rank(node => L15.x + 2 - node.x));
        expect(jobs.length).toBe(12);
        await answer();
        expect(stamps.known(owners[0])?.meshes).toBe(WORKER);
        expect(jobs.slice(12)).toEqual(stampsOf(eye.slice(0, 8)));
        await answer(1);
        expect(jobs.slice(20)).toEqual(stampsOf(eye.slice(8)));
        await answer();
        expect(jobs.slice(21)).toEqual([meshesOf(owners[2])]);
        await answer();
        expect(jobs.slice(22)).toEqual([meshesOf(owners[1])]);
        await answer();
        expect(stamps.loading).toBe(false);
        expect(owners.map(node => stamps.known(node)?.meshes)).toEqual([WORKER, WORKER, WORKER]);
    });

    it('wait for a wish about the eye that waits for a free request', async () => {
        // Two owner nodes hold the eye. Their stamps and the requests of eight far wishes fill the worker.
        const far = Array.from({ length: 8 }, (_, i) => near(i)), eye = near(20);
        const rank = (node: Node, meshes?: boolean) =>
            node.level === 15 ? stampRank(true, node.x - L15.x, meshes) : stampRank(node.x === eye.x, node.x === eye.x ? 5 : 10, meshes);
        const { jobs, wish, answer, answerJob } = await frame([...owners.slice(0, 2), ...far], rank);
        await answer(2);
        expect(jobs.length).toBe(11);
        expect(jobs).toContain(`meshes ${name(owners[0])}`);
        // A frame wishes for a node about the eye while every request is far. When the first job answers, the second
        // waits for that wish, not only for the requests on their way.
        await wish([eye], rank);
        await answerJob(`meshes ${name(owners[0])}`);
        expect(jobs.length).toBe(11);
        await answer(1);
        expect(jobs.slice(11)).toEqual([`stamps ${name(eye)}`]);
        await answer();
        expect(jobs.slice(12)).toEqual([`meshes ${name(owners[1])}`]);
    });
});
