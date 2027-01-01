import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const { initSync, made } = vi.hoisted(() => ({ initSync: vi.fn(), made: [] as number[] }));
vi.mock('../structures/pkg/obc_trailview_parts_bridge', () => ({ initSync }));
vi.mock('./stamp-worker', () => {
    self.onmessage = ({ data }) => void made.push(data.id);
    return {};
});

const post = vi.fn();
const send = (id: number) => self.onmessage!({ data: { id } } as MessageEvent);

beforeEach(() => {
    vi.useFakeTimers();
    vi.resetModules();
    made.length = 0;
    vi.stubGlobal('self', { postMessage: post });
});
afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
});

it('holds the jobs in their order through lost connections, also one within the body, until the bridge is up', async () => {
    const torn = { ok: true, arrayBuffer: () => Promise.reject(new TypeError('network error')) };
    let answers = 0;
    vi.stubGlobal('fetch', async () => {
        if (++answers < 7) throw new TypeError('Failed to fetch');
        return answers === 7 ? torn : new Response(new Uint8Array([1]));
    });
    await import('./stamp-worker-page');
    send(1);
    send(2);
    await vi.advanceTimersByTimeAsync(60_000);
    expect([made, initSync.mock.calls.length]).toEqual([[], 0]);
    await vi.advanceTimersByTimeAsync(200_000);
    send(3);
    await vi.advanceTimersByTimeAsync(0);
    expect([made, initSync.mock.calls.length, post.mock.calls.length]).toEqual([[1, 2, 3], 1, 0]);
});

it('answers each job with an error once the server refuses the bridge for good', async () => {
    vi.stubGlobal('fetch', async () => new Response(null, { status: 404 }));
    await import('./stamp-worker-page');
    send(1);
    send(2);
    await vi.advanceTimersByTimeAsync(0);
    expect(made).toEqual([]);
    expect(post.mock.calls.map(([message]) => [message.id, /404/.test(message.error)])).toEqual([[1, true], [2, true]]);
});
