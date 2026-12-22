import { readFileSync } from 'node:fs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { CELL_LEVEL, MODEL_ROW, Records, type Source } from './model';
import type { FeatureTiles } from './stamps';
import { DeviceCache } from './device-cache';
import { FakeCaches } from '../../../../test-support/fake-caches';
import { BUDGETS, MiB } from '../budget';
import type { PlanRequest } from '../plan/plan-worker';

/** A plan worker that answers `start` and keeps the full and the far builds for the test to answer. */
class FakeWorker {
    static all: FakeWorker[] = [];
    onmessage?: (event: { data: unknown }) => void;
    onerror?: unknown;
    builds: Extract<PlanRequest, { type: 'cell' | 'far' }>[] = [];
    meshes: Extract<PlanRequest, { type: 'mesh' }>[] = [];
    dead = false;

    constructor() {
        FakeWorker.all.push(this);
    }

    postMessage(message: PlanRequest): void {
        if (message.type === 'start') queueMicrotask(() => this.onmessage?.({ data: { type: 'ready' } }));
        else if (message.type === 'cell' || message.type === 'far') this.builds.push(message);
        else if (message.type === 'mesh') this.meshes.push(message);
    }

    /**
     * Answers a full build with a near block of `rows` rows, a rim, the worker's heap and a far block or the crate's
     * refusal of it; a far build with that far block, else one of `rows` rows, or with the refusal.
     */
    answer(build: { id: number; type?: string }, rows: number, rim = new Uint32Array(0), heap = 2 ** 20, far: Uint32Array | { error: string } = new Uint32Array(0)): void {
        if (build.type !== 'far') this.onmessage?.({ data: { id: build.id, ok: true, words: new Uint32Array(rows * MODEL_ROW), rim, far, ms: 1, heap } });
        else if ('error' in far) this.onmessage?.({ data: { id: build.id, ok: false, error: far.error, trapped: false } });
        else this.onmessage?.({ data: { id: build.id, ok: true, far: far.length ? far : new Uint32Array(rows * MODEL_ROW), ms: 1, heap } });
    }

    terminate(): void {
        this.dead = true;
    }
}

const settle = () => new Promise(resolve => setTimeout(resolve, 0));
/** The tests count rows of a 32 MiB texture, 2,047 rows after the table, and four builds: two run and two wait. */
const BUDGET = { ...BUDGETS.desktop, recordsMb: 32, planAsks: 4 };
// Two cells of the fixture's zoom-13 tile 4286/2888.
const A = { level: CELL_LEVEL, x: 4286 * 8, y: 2888 * 8 }, B = { level: CELL_LEVEL, x: 4286 * 8 + 1, y: 2888 * 8 };

describe('the records store', () => {
    afterEach(() => {
        vi.unstubAllGlobals();
        vi.useRealTimers();
    });

    /** A records store with its two workers ready; `features` gives a feature tile's body. */
    async function store(features: FeatureTiles = async () => new ArrayBuffer(4), meshed = () => {}, unmeshed = () => {}, budget = BUDGET) {
        FakeWorker.all = [];
        vi.stubGlobal('Worker', FakeWorker);
        vi.stubGlobal('fetch', async () => new Response(readFileSync(new URL('../plan/pkg/obc_ground_plan_bridge_bg.wasm', import.meta.url))));
        const records = new Records(features, async () => undefined, () => {}, new AbortController().signal, meshed, unmeshed, undefined, budget);
        for (let i = 0; i < 20 && FakeWorker.all.length < 2; i++) await settle();
        await settle();
        /** The builds that the workers hold, taken from them. */
        const posted = () => FakeWorker.all.flatMap(worker => worker.builds.splice(0).map(build => ({ worker, build })));
        return { records, posted };
    }
    const at = (dx: number, dy = 0) => ({ level: CELL_LEVEL, x: B.x + dx, y: B.y + dy });
    const child = (cell: typeof A, level: number) => ({ level, x: cell.x << (level - CELL_LEVEL), y: cell.y << (level - CELL_LEVEL) });
    /** Whether a build is of the cell `node`. */
    const is = ({ cell }: { cell: { x: number; y: number } }, node: typeof A) => cell.x === node.x && cell.y === node.y;

    it('gives the rows to the nearest cells, asks again for a block without rows once it is nearer, and nothing waits once the records failed', async () => {
        const { records, posted } = await store();
        const frame = async (cells: { node: typeof A; distance: number }[]) => {
            records.update(cells);
            await settle();
            return posted();
        };
        // No mesh wants them: they build their far blocks alone. Both have the far reserve; their far blocks of 1200 rows,
        // over the reserve, do not both fit the 2047 rows.
        const [a, b] = await frame([{ node: A, distance: 100 }, { node: B, distance: 200 }]);
        expect([a.build.type, b.build.type, records.waits(B)]).toEqual(['far', 'far', true]);
        a.worker.answer(a.build, 1200);
        b.worker.answer(b.build, 1200);
        expect([records.stats.cells, records.stats.farBuilds, records.stats.farRefused, records.stats.farLarge]).toEqual([1, 2, 1, 2]);
        // B's known size keeps it out of the target: its pages draw without records, and it is not built again.
        expect(await frame([{ node: A, distance: 100 }, { node: B, distance: 200 }])).toEqual([]);
        expect(records.waits(B)).toBe(false);
        // The eye moves on: B comes first, and builds again; A leaves for it.
        const [again] = await frame([{ node: B, distance: 50 }, { node: A, distance: 150 }]);
        expect(again.build.cell).toMatchObject({ x: B.x, y: B.y });
        expect(records.waits(B)).toBe(true);
        records.takeChanged();
        again.worker.answer(again.build, 1200);
        expect(records.takeChanged()).toEqual([A, B]);
        expect([records.stats.cells, records.stats.failed, records.loading]).toEqual([1, 0, false]);
        // Without feature tiles, no page waits, no mesh is to come, so the meshes do not wait, and the store does not count as loading.
        const none = new Records(undefined, async () => undefined, () => {}, new AbortController().signal);
        none.update([{ node: A, distance: 100 }], [{ node: A, distance: 100 }]);
        expect([none.waits(A), none.settled(A), none.meshComing(A), none.loading, none.stats.error]).toEqual([false, true, false, false, 'the release has no feature tiles']);
    });

    it('starts a build only with the reserve free after the nearer blocks, and holds a block that arrives before them', async () => {
        const { records, posted } = await store();
        // Seven cells in a row, 100 m apart, behind a cell whose far block of 1946 rows leaves 101: the far reserve of 20
        // rows fits five times.
        const cells = [0, 1, 2, 3, 4, 5, 6, 7].map(i => ({ node: at(4 * i), distance: 100 * i }));
        records.update(cells.slice(0, 1));
        await settle();
        const [first] = posted();
        first.worker.answer(first.build, 1946);
        const open = new Map<number, ReturnType<typeof posted>[number]>();
        /** A frame; returns the cells whose builds went to a worker in it, as their place in the row. */
        const frame = async () => {
            records.update(cells);
            await settle();
            const sent = posted().map(job => [(job.build.cell.x - B.x) / 4, job] as const);
            sent.forEach(([i, job]) => open.set(i, job));
            return sent.map(([i]) => i).sort();
        };
        const answer = (i: number, rows: number) => open.get(i)!.worker.answer(open.get(i)!.build, rows);
        expect(await frame()).toEqual([1, 2]);
        // With 35 rows of the first, the reserves of the next three leave none for the fifth: it is not asked for.
        answer(1, 35);
        expect(await frame()).toEqual([3]);
        answer(3, 15);
        expect(await frame()).toEqual([4]);
        // The fourth block arrives before the second. It fits only if the second is small: it waits, without rows, and its pages wait.
        answer(4, 45);
        expect([records.stats.cells, records.waits(at(16)), records.waits(at(20)), records.loading]).toEqual([3, true, false, true]);
        answer(2, 2);
        // 2043 rows are known: the fourth has its rows without a second build, and 4 rows are no reserve for the fifth.
        expect(await frame()).toEqual([]);
        expect([records.stats.cells, records.stats.farBuilds, records.stats.farRefused, records.loading]).toEqual([5, 5, 0, false]);
        expect(cells.map(({ node }) => records.source(node).kind)).toEqual(['strokes', 'strokes', 'strokes', 'strokes', 'strokes', 'none', 'none', 'none']);
    });

    it('fills the rows past the reserve one block at a time while the mean block fits, and counts the block that ends the rank', async () => {
        // The eye's cell E, whose mesh wants it, and its eight neighbours, each with a far block of one row; then nine cells
        // in a row, 100 m apart, that build their far blocks alone.
        const E = at(-4), cells = [1, 2, 3, 4, 5, 6, 7, 8, 9].map(i => ({ node: at(4 * i), distance: 100 * i }));
        const one = new Uint32Array(MODEL_ROW);
        /** A load in which E's near block has 1937 rows, the far blocks of the row 14 rows and the seventh `seventh`: the cells built, and the store. */
        const load = async (seventh: number) => {
            const { records, posted } = await store();
            const built: number[] = [];
            for (let frame = 0; frame < 16; frame++) {
                records.update([{ node: E, distance: 0 }, ...cells], [{ node: E, distance: 0 }], false, () => 0, E);
                await settle();
                // The full builds, E's and its neighbours' for their rims, answer at once.
                const sent = posted().filter(({ worker, build }) => {
                    if (build.type === 'far') return true;
                    worker.answer(build, is(build, E) ? 1937 : 1, undefined, undefined, one);
                    return false;
                });
                // Past the reserve, a build starts only when no other is on its way.
                if (sent.some(({ build }) => (build.cell.x - B.x) / 4 > 6)) expect([sent.length, records.stats.building]).toEqual([1, 1]);
                for (const { worker, build } of sent) {
                    const i = (build.cell.x - B.x) / 4;
                    built.push(i);
                    worker.answer(build, i === 7 ? seventh : 14);
                }
                for (const worker of FakeWorker.all) for (const { id } of worker.meshes.splice(0)) worker.onmessage?.({ data: { id, ok: true, mesh: new ArrayBuffer(4), ms: 1 } });
            }
            return { built, records };
        };
        // E's blocks and its neighbours' leave 101 rows. Six far blocks of 14 rows leave 17: no reserve, but the mean far
        // block fits, so the seventh is tried. Its 12 rows leave 5: the mean of 6.6 does not fit, so the eighth is not tried.
        const fits = await load(12);
        expect(fits.built).toEqual([1, 2, 3, 4, 5, 6, 7]);
        expect([fits.records.stats.cells, fits.records.stats.farRefused, fits.records.loading]).toEqual([16, 0, false]);
        // A seventh far block of 19 rows finds none: it is counted, and it ends the rank.
        const ends = await load(19);
        expect(ends.built).toEqual([1, 2, 3, 4, 5, 6, 7]);
        expect([ends.records.stats.cells, ends.records.stats.farRefused, ends.records.stats.farLarge, ends.records.waits(at(32)), ends.records.loading]).toEqual([15, 1, 0, false, false]);
    });

    it('builds the eye\'s cell first, then its neighbours, the nearer first, then the other cells, also when the inputs of the eye\'s cell come last', async () => {
        // The first tile read, of the eye's cell, takes longer than the others.
        let first = true;
        const { records, posted } = await store(async () => {
            const slow = first;
            first = false;
            if (slow) await new Promise(resolve => setTimeout(resolve, 20));
            return new ArrayBuffer(4);
        });
        const eye = at(3, 3), mesh = [{ node: eye, distance: 0 }];
        // The eye stands in the north-east of its cell.
        const near = ({ x, y }: typeof A) => Math.hypot(Math.max(0, eye.x - x) * 300 + Math.max(0, x - eye.x) * 100, Math.max(0, y - eye.y) * 200 + Math.max(0, eye.y - y) * 50);
        const order: number[][] = [], running: ReturnType<typeof posted> = [];
        for (let round = 0; round < 12; round++) {
            records.update([{ node: eye, distance: 0 }, { node: at(6, 3), distance: 250 }], mesh, false, near);
            await new Promise(resolve => setTimeout(resolve, 30));
            const sent = posted();
            order.push(...sent.map(({ build: { cell } }) => [cell.x - eye.x, cell.y - eye.y]));
            running.push(...sent);
            // The build that started first ends first.
            const done = running.shift();
            done?.worker.answer(done.build, 1);
        }
        // A worker stays free for the eye's cell while the nearest neighbour, whose inputs came first, starts.
        expect(order).toEqual([[0, -1], [0, 0], [1, 0], [1, -1], [0, 1], [1, 1], [-1, 0], [-1, -1], [-1, 1], [3, 0]]);
        expect(FakeWorker.all.flatMap(w => w.meshes)).toHaveLength(1);
    });

    it('reads the inputs of the eye\'s cell and its eight neighbours at once on the desktop, and builds the cell that the eye moves to next', async () => {
        let reads = 0;
        const { records, posted } = await store(async () => (reads++, new ArrayBuffer(4)), undefined, undefined, BUDGETS.desktop);
        const stand = (dx: number, dy: number) => {
            const cell = { node: at(dx, dy), distance: 0 };
            records.update([cell], [cell], false, undefined, cell.node);
        };
        stand(3, 3);
        await settle();
        const first = posted();
        expect([first.length, records.stats.building, reads]).toEqual([2, 9, 9]);
        stand(4, 4);
        await settle();
        first[0].worker.answer(first[0].build, 1);
        await settle();
        expect(posted().map(({ build }) => is(build, at(4, 4)))).toEqual([true]);
    });

    it('does not build a cell that left before its build started, gives no rows to one that left while it ran, and builds the cells of a jump in their order', async () => {
        const { records, posted } = await store();
        const far = at(40, 40);
        records.update([{ node: B, distance: 0 }], [{ node: B, distance: 0 }]);
        await settle();
        const old = posted();
        expect([old.length, records.stats.building]).toEqual([2, 4]);
        // The eye jumps: the two builds that wait for a worker leave, and two cells about the new eye wait in their place.
        records.update([{ node: far, distance: 0 }], [{ node: far, distance: 0 }]);
        await settle();
        expect([posted(), records.stats.building, records.waits(B), records.waits(far)]).toEqual([[], 4, false, true]);
        // The old builds arrive: no block takes rows, none counts as refused, and the eye's new cell is the next build.
        const next: number[][] = [];
        for (const { worker, build } of old) {
            worker.answer(build, 1);
            await settle();
            next.push(...posted().map(({ build: { cell } }) => [cell.x - far.x, cell.y - far.y]));
        }
        expect([records.stats.cells, records.stats.builds, records.stats.refused, records.block(B)]).toEqual([0, 2, 0, undefined]);
        expect(next).toHaveLength(2);
        expect(next[0]).toEqual([0, 0]);
        expect(Math.max(...next[1].map(Math.abs))).toBe(1);
    });

    it('asks for a mesh once each of the eight neighbours of the cell has a rim, with all their rims, and once only, as the workers answer', async () => {
        FakeWorker.all = [];
        vi.stubGlobal('Worker', FakeWorker);
        vi.stubGlobal('fetch', async () => new Response(readFileSync(new URL('../plan/pkg/obc_ground_plan_bridge_bg.wasm', import.meta.url))));
        const records = new Records(async () => new ArrayBuffer(4), async () => undefined, () => {}, new AbortController().signal, undefined, undefined, undefined, BUDGET);
        for (let i = 0; i < 20 && FakeWorker.all.length < 2; i++) await settle();
        await settle();
        const mesh = [{ node: B, distance: 0 }], rims = new Map<string, number>();
        let rim = 1;
        // One frame: each answer asks for the next cells, and the last rim for the mesh.
        records.update([{ node: B, distance: 0 }], mesh);
        for (let round = 0; round < 12; round++) {
            await settle();
            // Until the eight neighbours have rims, no mesh is asked for.
            if (rims.size < 9) expect(FakeWorker.all.flatMap(w => w.meshes)).toEqual([]);
            for (const worker of FakeWorker.all) for (const build of worker.builds.splice(0)) {
                rims.set(`${build.cell.x}/${build.cell.y}`, rim);
                worker.answer(build, 1, new Uint32Array([rim++]));
            }
        }
        const asked = FakeWorker.all.flatMap(w => w.meshes);
        expect(rims.size).toBe(9);
        expect(asked.map(m => [m.cell.x, m.cell.y])).toEqual([[B.x, B.y]]);
        expect([...asked[0].rims].sort((a, b) => a - b)).toEqual([...rims.values()].sort((a, b) => a - b));
    });

    it('keeps a full worker while it holds the input of a mesh not asked yet, and draws the pages of a cell whose kept input was lost', async () => {
        FakeWorker.all = [];
        vi.stubGlobal('Worker', FakeWorker);
        vi.stubGlobal('fetch', async () => new Response(readFileSync(new URL('../plan/pkg/obc_ground_plan_bridge_bg.wasm', import.meta.url))));
        const records = new Records(async () => new ArrayBuffer(4), async () => undefined, () => {}, new AbortController().signal, undefined, undefined, undefined, BUDGET);
        for (let i = 0; i < 20 && FakeWorker.all.length < 2; i++) await settle();
        await settle();
        const mesh = [{ node: B, distance: 0 }];
        let rim = 1, builtB = 0;
        // Each build leaves the heap over the plan heap cap, as a town cell can; each live worker answers one build a frame.
        const frames = async (count: number) => {
            for (let frame = 0; frame < count && !FakeWorker.all.some(w => !w.dead && w.meshes.length); frame++) {
                records.update([{ node: B, distance: 0 }], mesh);
                await settle();
                await settle();
                for (const worker of FakeWorker.all.filter(w => !w.dead)) {
                    const build = worker.builds.shift();
                    if (build && build.cell.x === B.x && build.cell.y === B.y) builtB++;
                    if (build) worker.answer(build, 1, new Uint32Array([rim++]), BUDGETS.desktop.caps.planHeap * MiB + 1);
                }
            }
            return FakeWorker.all.find(w => !w.dead && w.meshes.length);
        };
        const holder = (await frames(30))!;
        expect([builtB, holder.meshes.length, records.meshComing(B)]).toEqual([1, 1, true]);
        // The worker lost the input: the pages draw, and the cell builds again for its mesh.
        holder.onmessage?.({ data: { id: holder.meshes.shift()!.id, ok: true, gone: true } });
        expect([records.meshComing(B), records.loading]).toEqual([false, true]);
        const again = (await frames(30))!;
        expect(builtB).toBe(2);
        const restarts = records.stats.restarts;
        again.onmessage?.({ data: { id: again.meshes[0].id, ok: true, mesh: new ArrayBuffer(4), ms: 1 } });
        expect(records.settled(B)).toBe(true);
        // Idle, full, and with no input to keep: the worker ends with its answer.
        expect(records.stats.restarts).toBeGreaterThan(restarts);
    });

    it('names a tile to a worker only once a build of it answered, sends every body after a miss, and every body to a new worker', async () => {
        FakeWorker.all = [];
        vi.stubGlobal('Worker', FakeWorker);
        vi.stubGlobal('fetch', async () => new Response(readFileSync(new URL('../plan/pkg/obc_ground_plan_bridge_bg.wasm', import.meta.url))));
        const records = new Records(async () => new ArrayBuffer(4), async () => undefined, () => {}, new AbortController().signal, undefined, undefined, undefined, BUDGET);
        for (let i = 0; i < 20 && FakeWorker.all.length < 2; i++) await settle();
        await settle();
        // Cells in the middle of tile 4286/2888 read it alone; cells at its east edge read 4287/2888 too.
        const [C, D, E] = [3, 4, 5].map(dx => ({ level: CELL_LEVEL, x: A.x + dx, y: A.y + 3 }));
        const [F, G] = [3, 4].map(dy => ({ level: CELL_LEVEL, x: A.x + 7, y: A.y + dy }));
        const bodies = (build: { tiles: { body?: ArrayBuffer }[] }) => build.tiles.map(({ body }) => !!body);
        const ask = async (...nodes: (typeof A)[]) => {
            records.update(nodes.map(node => ({ node, distance: 0 })));
            await settle();
            return FakeWorker.all.filter(w => !w.dead).flatMap(worker => worker.builds.splice(0).map(build => ({ worker, build })));
        };
        // No worker parsed the tile: each of the two builds carries the body to its worker.
        const [c, d] = await ask(C, D);
        expect([bodies(c.build), bodies(d.build), c.worker === d.worker]).toEqual([[true], [true], false]);
        c.worker.answer(c.build, 1);
        d.worker.answer(d.build, 1);
        const [f] = await ask(C, D, F);
        expect(bodies(f.build)).toEqual([false, true]);
        f.worker.answer(f.build, 1);
        // Only F's worker parsed 4287/2888: it gets G with both tiles by name.
        const [g] = await ask(C, D, F, G);
        expect([g.worker === f.worker, bodies(g.build)]).toEqual([true, [false, false]]);
        // The worker let tile 4287/2888 go: the job comes again with every body, also the held one, so it cannot miss again.
        const worker = g.worker;
        worker.onmessage?.({ data: { id: g.build.id, ok: true, missing: new Uint32Array([4287, 2888]) } });
        await settle();
        const [again] = worker.builds.splice(0);
        expect([again.id, bodies(again)]).toEqual([g.build.id, [true, true]]);
        // A trap ends the worker and fails G's far block, so G builds in full: the worker after it gets every body with
        // its first job.
        worker.onmessage?.({ data: { id: again.id, ok: false, error: 'unreachable', trapped: true } });
        for (let i = 0; i < 5; i++) await settle();
        records.update([C, D, F, G, E].map(node => ({ node, distance: 0 })));
        await settle();
        const [fresh] = FakeWorker.all[2].builds;
        expect([worker.dead, is(fresh, G), fresh.type, bodies(fresh)]).toEqual([true, true, 'cell', [true, true]]);
    });

    it('asks again for a cell whose inputs failed while its pages wait, and ends a lasting outage after one series of tries', async () => {
        let failures = 3;
        const { records, posted } = await store(async () => {
            if (failures-- > 0) throw new TypeError('Failed to fetch');
            return new ArrayBuffer(4);
        });
        vi.useFakeTimers();
        // A cell in the middle of tile 4286/2888 reads it alone: one fetch a try.
        const C = { level: CELL_LEVEL, x: A.x + 3, y: A.y + 3 };
        records.update([{ node: C, distance: 0 }]);
        // Three failures, 1, 3 and 9 s apart: meanwhile the cell is to come.
        await vi.advanceTimersByTimeAsync(12_000);
        expect([posted(), records.waits(C), records.loading]).toEqual([[], true, true]);
        await vi.advanceTimersByTimeAsync(1_000);
        expect(posted().map(({ build }) => build.cell)).toEqual([C]);
        // Eight cells whose inputs never come, more than the asks and the reserve of rows hold at once: a waiting cell holds
        // no ask, and after the first cell fails for good the others fail at once.
        failures = Infinity;
        const cells = [0, 1, 2, 3, 4, 5, 6, 7].map(i => ({ node: { level: CELL_LEVEL, x: A.x + 2 + (i % 4), y: A.y + 4 + (i >> 2) }, distance: 100 * i }));
        records.update(cells);
        await vi.advanceTimersByTimeAsync(12_000);
        expect([records.loading, records.stats.failed]).toEqual([true, 0]);
        await vi.advanceTimersByTimeAsync(1_000);
        expect([records.loading, records.stats.failed, records.waits(cells[7].node)]).toEqual([false, 8, false]);
    });

    it('keeps the far block usable while a full build waits for its exhausted tile to return', async () => {
        let online = true;
        const features: FeatureTiles = async () => {
            if (!online) throw new TypeError('offline');
            return new ArrayBuffer(4);
        };
        features.loaded = () => online;
        const { records, posted } = await store(features);
        const node = at(2, 3), cells = [{ node, distance: 0 }];
        records.update(cells);
        await settle();
        const [{ worker, build }] = posted();
        worker.answer(build, 1);
        const far = records.blocks();
        vi.useFakeTimers();
        online = false;
        records.update(cells, cells);
        await vi.advanceTimersByTimeAsync(13_000);
        expect([records.blocks(), records.loading, records.settled(node), posted()]).toEqual([far, false, true, []]);
        online = true;
        records.update(cells, cells);
        await vi.advanceTimersByTimeAsync(0);
        expect(posted().map(({ build }) => [build.type, build.cell])).toContainEqual(['cell', node]);
    });

    it('reopens only the exhausted cells whose feature tile returned and replaces the mesh missing their rims', async () => {
        const available = new Set([4286]), meshed = vi.fn(), unmeshed = vi.fn();
        const features: FeatureTiles = async (_, x) => {
            if (!available.has(x)) throw new TypeError('offline');
            return new ArrayBuffer(4);
        };
        features.loaded = (z, x, y) => z === 13 && y === 2888 && available.has(x);
        const { records, posted } = await store(features, meshed, unmeshed);
        vi.useFakeTimers();
        // Only the three eastern rims need 4287. A separate far cell needs 4285.
        const eye = at(5, 3), mesh = [{ node: eye, distance: 0 }];
        const update = () => records.update([...mesh, { node: at(-5, 3), distance: 500 }], mesh);
        const drain = async () => {
            const built = [];
            for (let i = 0; i < 12; i++) {
                await vi.advanceTimersByTimeAsync(0);
                for (const { worker, build } of posted()) {
                    built.push(build.cell);
                    worker.answer(build, 1, new Uint32Array([1]));
                }
            }
            return built;
        };
        const answer = (count: number) => {
            const worker = FakeWorker.all.find(w => w.meshes.length)!;
            const { id, rims } = worker.meshes.shift()!;
            expect(rims).toHaveLength(count);
            worker.onmessage?.({ data: { id, ok: true, mesh: new ArrayBuffer(4), ms: 1 } });
        };
        update();
        expect(await drain()).toHaveLength(6);
        await vi.advanceTimersByTimeAsync(13_000);
        answer(6);
        const block = records.block(eye);
        expect([records.loading, records.stats.failed]).toEqual([false, 4]);
        available.add(4288);
        update();
        expect(await drain()).toEqual([]);
        available.add(4287);
        update();
        expect(await drain()).toEqual(expect.arrayContaining([eye, at(6, 2), at(6, 3), at(6, 4)]));
        expect([records.stats.builds, records.stats.failed, records.block(eye)]).toEqual([10, 1, block]);
        expect(unmeshed).not.toHaveBeenCalled();
        answer(9);
        expect(meshed).toHaveBeenCalledTimes(2);
        expect(records.loading).toBe(false);
        records.update([]);
        available.add(4285);
        records.update([]);
        expect(await drain()).toEqual([]);
        expect(unmeshed).toHaveBeenCalledOnce();
    });

    it('places a cell\'s near and far blocks apart: its pages draw the far block as strokes, but those of the finest level, and of a cell whose far block the crate refused, look the near block up', async () => {
        const { records, posted } = await store();
        // A and B are mesh cells about the eye, which build in full; C builds its far block alone.
        const C = at(5), mesh = [{ node: A, distance: 0 }, { node: B, distance: 1 }];
        // A far block of one line with two samples, as faces::records::far lays it out: the head, the lines, the samples.
        const far = new Uint32Array(MODEL_ROW + 5);
        far.set([0x4f424603, 0, 0, 1, 40, 40, 40, 58, 82]);
        far.set([0, 0, 0, 2], 40);
        far.set([0, 0], 58);
        far.set([64, 0], 70);
        for (let frame = 0; frame < 12; frame++) {
            records.update([...mesh, { node: C, distance: 2 }], mesh, false, () => 1, A);
            await settle();
            for (const { worker, build } of posted()) {
                if (is(build, A)) worker.answer(build, 2, undefined, undefined, far);
                else worker.answer(build, 1, undefined, undefined, is(build, B) || is(build, C) ? { error: 'refused' } : new Uint32Array(0));
            }
        }
        const blocks = records.blocks().filter(({ name }) => name === `${CELL_LEVEL}/${A.x}/${A.y}`);
        expect([blocks.map(({ rows }) => rows), records.block(A)]).toEqual([[2, 2], blocks[0].first * MODEL_ROW]);
        // A near block takes the first free rows, a far block the last: the small far blocks leave the near blocks' runs whole.
        expect([blocks[0].first, blocks[1].first + blocks[1].rows]).toEqual([1, records.rows]);
        const kinds = (source: Source) => (source.kind === 'strokes' ? [source.kind, source.far, source.strokes.count] : [source.kind]);
        expect([16, 17, 18].map(level => kinds(records.source(child(A, level))))).toEqual([['strokes', blocks[1].first * MODEL_ROW, 1], ['strokes', blocks[1].first * MODEL_ROW, 1], ['lookup']]);
        expect([16, 17].map(level => records.source(child(B, level)).kind)).toEqual(['lookup', 'lookup']);
        // C's far build failed, so C built in full: its near block takes its far block's place, and its pages look it up.
        expect([records.source(child(C, 17)).kind, records.waits(child(C, 17)), records.source({ level: 15, x: A.x >> 1, y: A.y >> 1 }).kind]).toEqual(['lookup', false, 'none']);
        // A, B, their ten neighbours and C build in full; the refused far blocks of B and C count.
        expect([records.stats.builds, records.stats.farBuilds, records.stats.failed]).toEqual([13, 0, 2]);
    });

    it('ranks the near blocks of the mesh cells about the eye first, then every far block, then the other near blocks', async () => {
        const { records, posted } = await store();
        // The eye's cell E and M, mesh cells, M outside E's 3 × 3 block; F, farther, which no mesh wants; the 16 neighbours of
        // the mesh cells come last. E's near block takes 1900 rows, M's 100, the neighbours' one, and each far block 10: the
        // 146 rows left hold 14 far blocks.
        const E = at(0), M = at(3), F = at(6), id = ({ x, y }: { x: number; y: number }) => `${x}/${y}`;
        const nearRows = new Map([[id(E), 1900], [id(M), 100]]);
        for (let frame = 0; frame < 24; frame++) {
            records.update([{ node: E, distance: 0 }, { node: M, distance: 300 }, { node: F, distance: 600 }], [{ node: E, distance: 0 }, { node: M, distance: 300 }], false, () => 1000, E);
            await settle();
            for (const { worker, build } of posted()) worker.answer(build, nearRows.get(id(build.cell)) ?? 1, undefined, undefined, new Uint32Array(10 * MODEL_ROW));
            for (const worker of FakeWorker.all) for (const { id: mesh } of worker.meshes.splice(0)) worker.onmessage?.({ data: { id: mesh, ok: true, mesh: new ArrayBuffer(4), ms: 1 } });
        }
        // E's near block has its rows, though every far block with it would not fit: five neighbours' find none.
        const ring = [E, M].flatMap(({ x, y }) => [-1, 0, 1].flatMap(dy => [-1, 0, 1].map(dx => ({ level: CELL_LEVEL, x: x + dx, y: y + dy })))).filter(({ x, y }) => !(y === B.y && (x === E.x || x === M.x)));
        expect([records.block(E) !== undefined, ring.filter(node => records.source(node).kind === 'none').length]).toEqual([true, 5]);
        // F's far block has its rows before M's near block: M's pages of the finest level draw strokes, without its mesh.
        expect([records.source(F).kind, records.block(M), records.source(child(M, 18)).kind, records.waits(child(M, 18)), records.settled(M)]).toEqual(['strokes', undefined, 'strokes', false, true]);
    });

    it('builds in full the cells whose near block or rim a mesh wants, before every far build', async () => {
        const { records, posted } = await store();
        // The eye's cell E and M, mesh cells, and F, nearer than M, which no mesh wants.
        const E = at(0), M = at(3), F = at(6), sent: string[] = [];
        for (let frame = 0; frame < 16; frame++) {
            records.update([{ node: E, distance: 0 }, { node: F, distance: 200 }, { node: M, distance: 300 }], [{ node: E, distance: 0 }, { node: M, distance: 300 }], false, () => 1000, E);
            await settle();
            for (const { worker, build } of posted()) {
                sent.push(`${build.type} ${build.cell.x - B.x}/${build.cell.y - B.y}`);
                worker.answer(build, 1);
            }
        }
        // E, its eight neighbours, M and its eight neighbours build in full, the nearer first; F builds its far block last.
        expect([sent.length, sent[0], sent[sent.length - 1], sent.filter(build => build.startsWith('cell')).length]).toEqual([19, 'cell 0/0', 'far 6/0', 18]);
        expect(sent.indexOf('cell 3/0')).toBeGreaterThan(sent.indexOf('cell 1/1'));
    });

    it('holds the pages of levels 16 and 17 for the far block alone, and those of the finest level for the near block where it can get rows', async () => {
        const { records, posted } = await store();
        // A holds the eye, and B, its neighbour, is a mesh cell too; C, which no mesh wants, builds its far block alone.
        const C = at(6), mesh = [{ node: A, distance: 0 }, { node: B, distance: 100 }];
        records.update([...mesh, { node: C, distance: 300 }], mesh, false, () => 200, A);
        await settle();
        expect([B, C].flatMap(cell => [17, 18].map(level => records.waits(child(cell, level))))).toEqual([true, true, true, true]);
        // B's near block of 1800 rows fits only if A's, on its way, is small. Until A's is known no later block takes rows
        // that it may need: B's far block and C's wait too.
        let a: ReturnType<typeof posted>[number] | undefined;
        const frames = async (hold: boolean) => {
            for (let frame = 0; frame < 6; frame++) {
                records.update([...mesh, { node: C, distance: 300 }], mesh, false, () => 200, A);
                await settle();
                for (const job of posted()) {
                    if (hold && is(job.build, A)) a = job;
                    else job.worker.answer(job.build, is(job.build, B) ? 1800 : 1, undefined, undefined, new Uint32Array(MODEL_ROW));
                }
            }
        };
        await frames(true);
        expect([B, C].flatMap(cell => [17, 18].map(level => records.waits(child(cell, level))))).toEqual([true, true, true, true]);
        // A's block is small: B's near block and the far blocks take rows, and C's finest page waits for its far block alone.
        a!.worker.answer(a!.build, 100, undefined, undefined, new Uint32Array(MODEL_ROW));
        await frames(false);
        expect([B, C].flatMap(cell => [17, 18].map(level => records.waits(child(cell, level))))).toEqual([false, false, false, false]);
        expect([17, 18].map(level => records.source(child(B, level)).kind)).toEqual(['strokes', 'lookup']);
        expect([17, 18].map(level => records.source(child(C, level)).kind)).toEqual(['strokes', 'strokes']);
    });

    it('keeps the near rows of a cell that leaves the mesh until a target block needs them', async () => {
        const { records, posted } = await store();
        const C = at(6);
        records.update([{ node: A, distance: 0 }], [{ node: A, distance: 0 }], false, () => 100, A);
        await settle();
        for (const { worker, build } of posted()) worker.answer(build, is(build, A) ? 1500 : 1);
        records.takeChanged();
        // A leaves the mesh: its near block has no entry, but no block of the target needs its rows yet.
        const frame = async () => {
            records.update([{ node: A, distance: 0 }, { node: C, distance: 200 }]);
            await settle();
            return posted();
        };
        let sent = await frame();
        expect([records.block(A) !== undefined, records.source(child(A, 18)).kind, records.takeChanged()]).toEqual([true, 'lookup', []]);
        // C's far block of 1000 rows needs them.
        for (let i = 0; i < 4; i++) {
            for (const { worker, build } of sent) worker.answer(build, is(build, C) ? 1000 : 1);
            sent = await frame();
        }
        expect([records.block(A), records.source(C).kind]).toEqual([undefined, 'strokes']);
    });

    it('frees the job of a miss whose cell left', async () => {
        FakeWorker.all = [];
        vi.stubGlobal('Worker', FakeWorker);
        vi.stubGlobal('fetch', async () => new Response(readFileSync(new URL('../plan/pkg/obc_ground_plan_bridge_bg.wasm', import.meta.url))));
        const records = new Records(async () => new ArrayBuffer(4), async () => undefined, () => {}, new AbortController().signal, undefined, undefined, undefined, BUDGET);
        for (let i = 0; i < 20 && FakeWorker.all.length < 2; i++) await settle();
        await settle();
        const C = { level: CELL_LEVEL, x: A.x + 3, y: A.y + 3 }, worker = FakeWorker.all[0];
        records.update([{ node: C, distance: 0 }]);
        await settle();
        worker.answer(worker.builds.shift()!, 1);
        // The built cell builds again for its mesh, and leaves with a lost device before the worker misses its tile.
        records.update([{ node: C, distance: 0 }], [{ node: C, distance: 0 }]);
        await settle();
        const rebuild = worker.builds.find(({ cell }) => cell.x === C.x && cell.y === C.y)!;
        records.lost();
        records.update([]);
        worker.onmessage?.({ data: { id: rebuild.id, ok: true, missing: new Uint32Array([4286, 2888]) } });
        for (const w of FakeWorker.all) for (const build of w.builds.splice(0)) if (build !== rebuild) w.answer(build, 1);
        for (let i = 0; i < 5; i++) await settle();
        expect(records.stats.building).toBe(0);
    });
});

describe('the device cache of built cells', () => {
    afterEach(() => vi.unstubAllGlobals());
    const WASM = new Uint8Array(readFileSync(new URL('../plan/pkg/obc_ground_plan_bridge_bg.wasm', import.meta.url)));

    /** An engine's records store on `wasm` and cache key `release` + `version`, its block uploads and meshes, with its two workers ready. */
    async function engine(wasm: Uint8Array<ArrayBuffer>, release: string, version = 'plan a') {
        FakeWorker.all = [];
        vi.stubGlobal('Worker', FakeWorker);
        vi.stubGlobal('fetch', async () => new Response(wasm));
        // A page loads the bridge once: a new module graph is a new page.
        vi.resetModules();
        const { Records } = await import('./model');
        const meshes: ArrayBuffer[] = [];
        const records = new Records(async () => new ArrayBuffer(4), async () => undefined, () => {}, new AbortController().signal, mesh => meshes.push(mesh.bytes), () => {}, { release, version }, BUDGET);
        for (let i = 0; i < 20 && FakeWorker.all.length < 2; i++) await settle();
        await settle();
        const blocks = () => {
            const out: number[][] = [];
            const device = { queue: { writeTexture: (at: { origin?: number[] }, words: Uint32Array) => at.origin && out.push([...words]) } };
            records.write(device as unknown as GPUDevice, {} as GPUTexture, [0, 0]);
            return out;
        };
        return { records, meshes, blocks };
    }

    /**
     * Frames about B, with its mesh unless `mesh` is false; the workers answer each build and mesh with bytes of
     * the cell, a build of `rows` rows of B, and a failure for the cell `fails`. Returns the cells built, as `x-y` from B.
     */
    async function load({ records }: Awaited<ReturnType<typeof engine>>, { mesh = true, rows = 1, fails = '', failStoreys = false } = {}) {
        const built: string[] = [];
        const pause = () => new Promise(resolve => setTimeout(resolve, 10));
        for (let frame = 0; frame < 30 && (frame < 8 || records.stats.building); frame++) {
            records.update([{ node: B, distance: 0 }], mesh ? [{ node: B, distance: 0 }] : []);
            await pause();
            for (const worker of FakeWorker.all) {
                for (const { id, cell, type } of worker.builds.splice(0)) {
                    const name = `${cell.x - B.x}/${cell.y - B.y}`;
                    built.push(name);
                    if (name === fails) {
                        worker.onmessage?.({ data: { id, ok: false, error: 'a fetch failed', trapped: false } });
                        continue;
                    }
                    // A far block of the cell's own words and no lines (word 3).
                    const far = Uint32Array.from({ length: 5 }, (_, i) => (i === 3 ? 0 : cell.x * 7 + cell.y * 3 + i));
                    if (type === 'far') {
                        worker.onmessage?.({ data: { id, ok: true, far, ms: 1, heap: 2 ** 20 } });
                        continue;
                    }
                    const words = Uint32Array.from({ length: (name === '0/0' ? rows : 1) * MODEL_ROW + 7 }, (_, i) => cell.x * 31 + cell.y * 17 + i);
                    // No labels, so no mouths.
                    words[2] = 0;
                    worker.onmessage?.({ data: { id, ok: true, words, rim: new Uint32Array([cell.x, cell.y]), far, ms: 1, heap: 2 ** 20 } });
                }
                for (const { id, rims } of worker.meshes.splice(0)) {
                    if (failStoreys) worker.onmessage?.({ data: { id, ok: false, error: 'storeys refused', trapped: false } });
                    else worker.onmessage?.({ data: { id, ok: true, mesh: new Uint32Array([...rims, 0x4f424d03]).buffer, ms: 1 } });
                }
            }
        }
        // The cache writes after each build: wait until its bytes stop changing.
        for (let i = 0, last = -1; i < 100 && records.stats.cacheBytes !== last; i++) {
            last = records.stats.cacheBytes;
            await pause();
        }
        expect(records.settled(B)).toBe(true);
        return built;
    }

    it('gives a cell and its mesh as they were built, and misses with another wasm, input preparation or release', async () => {
        vi.stubGlobal('caches', new FakeCaches());
        const first = await engine(WASM, 'release a');
        expect(await load(first)).toHaveLength(9);
        const again = await engine(WASM, 'release a');
        expect(await load(again)).toEqual([]);
        // Blocks take rows in the order that they arrive.
        const blocks = (side: typeof first) => side.blocks().map(words => words.join()).sort();
        expect(again.records.stats.hits).toBe(9);
        // toStrictEqual compares the bytes of ArrayBuffers; toEqual does not.
        expect(again.meshes).toStrictEqual(first.meshes);
        expect(blocks(again)).toEqual(blocks(first));
        // A custom section changes the wasm's bytes, as a change of the crate or its rule tables does.
        expect(await load(await engine(new Uint8Array([...WASM, 0, 2, 1, 0x78]), 'release a'))).toHaveLength(9);
        expect(await load(await engine(WASM, 'release a', 'plan b'))).toHaveLength(9);
        expect(await load(await engine(WASM, 'release b'))).toHaveLength(9);
        // Without its mesh, B builds its far block alone: from the far part of its full entry, or from a far entry of its own.
        expect(await load(await engine(WASM, 'release b'), { mesh: false })).toEqual([]);
        expect(await load(await engine(WASM, 'release c'), { mesh: false })).toEqual(['0/0']);
        expect(await load(await engine(WASM, 'release c'), { mesh: false })).toEqual([]);
    });

    it('places a cached block without room and builds it no more, and keeps no mesh that lacks a failed neighbour\'s rim, which it counts', async () => {
        vi.stubGlobal('caches', new FakeCaches());
        // A near block of B larger than the texture: it never finds room, so it never has a mesh.
        await load(await engine(WASM, 'release a'), { rows: 2100 });
        expect(await load(await engine(WASM, 'release a'))).not.toContain('0/0');
        vi.stubGlobal('caches', new FakeCaches());
        const partial = await engine(WASM, 'release a');
        expect(await load(partial, { fails: '1/1' })).toContain('1/1');
        expect([partial.meshes.length, partial.records.stats.failed]).toEqual([1, 1]);
        // B's block comes from the cache, its mesh does not: B builds again for its mesh's input.
        expect(await load(await engine(WASM, 'release a'))).toEqual(['0/0', '1/1']);
    });

    it('keeps the fallback after a rejected storey and retries the mesh on the next visit', async () => {
        vi.stubGlobal('caches', new FakeCaches());
        const first = await engine(WASM, 'release a');
        await load(first, { failStoreys: true });
        expect(first.meshes).toHaveLength(0);
        const again = await engine(WASM, 'release a');
        expect(await load(again)).toEqual(['0/0']);
        expect(again.meshes).toHaveLength(1);
    });

    it('drops a corrupt or partial entry, and the least recently used past the cap', async () => {
        vi.stubGlobal('caches', new FakeCaches());
        const cache = (await DeviceCache.open('cells', 'release', 'build', 3000))!;
        const words = Uint32Array.from({ length: 300 }, (_, i) => i);
        for (const x of [1, 2]) await cache.write(`${x}/0/cell`, [words, new Uint32Array([x])]);
        expect((await cache.read('1/0/cell'))?.map(part => [...part])).toEqual([[...words], [1]]);
        await cache.write('3/0/cell', [words, new Uint32Array([3])]);
        // Three entries of a header, a digest and 301 words do not fit 3000 bytes: the second, used least recently, went.
        expect([await cache.read('2/0/cell'), cache.bytes]).toEqual([undefined, 2 * 4 * (4 + 8 + 301)]);
        const [name] = await caches.keys(), entries = (globalThis.caches as unknown as FakeCaches).caches.get(name)!;
        const corrupt = entries.get('https://cache.invalid/1/0/cell')!, partial = entries.get('https://cache.invalid/3/0/cell')!;
        new Uint32Array(corrupt.body)[20] ^= 1;
        partial.body = partial.body.slice(0, 400);
        expect([await cache.read('1/0/cell'), await cache.read('3/0/cell'), entries.size, cache.bytes]).toEqual([undefined, undefined, 0, 0]);
    });
});
