import { afterEach, describe, expect, it, vi } from 'vitest';
import { createHash } from 'node:crypto';
import { BytesVerificationError, fetchVerified, patientFetch } from './download';

/** A fetch that gives the answers in turn, the last for every later call; an Error answer is thrown. */
function answers(...list: (Response | Error)[]) {
    return vi.fn(async () => {
        const answer = list.length > 1 ? list.shift()! : list[0];
        if (answer instanceof Error) throw answer;
        return answer.clone();
    });
}
const refused = (status: number, retryAfter?: string) => new Response(null, { status, headers: retryAfter ? { 'Retry-After': retryAfter } : {} });

describe('patientFetch', () => {
    afterEach(() => {
        vi.restoreAllMocks();
        vi.unstubAllGlobals();
    });

    it('waits as Retry-After says, in seconds or as a date, and else 1, 2, 4 and 8 s, each with up to half again at random', async () => {
        const now = 1_800_000_000_000;
        vi.spyOn(Date, 'now').mockReturnValue(now);
        const waits: number[] = [], sleep = async (ms: number) => void waits.push(ms);
        // "1.5" is neither, so it counts as no header.
        const fetchImpl = answers(refused(429, '3'), refused(503, new Date(now + 5000).toUTCString()), refused(429, '1.5'), new Response('ok'));
        expect(await (await patientFetch('u', {}, { fetchImpl, sleep, random: () => 0 })).text()).toBe('ok');
        expect(waits).toEqual([3000, 5000, 4000]);
        waits.length = 0;
        const network = answers(new TypeError('Failed to fetch'), refused(503), new TypeError('Failed to fetch'), new TypeError('Failed to fetch'), new Response('ok'));
        expect((await patientFetch('u', {}, { fetchImpl: network, sleep, random: () => 0.5 })).ok).toBe(true);
        expect(waits).toEqual([1250, 2500, 5000, 10000]);
    });

    it('gives up after five tries, or at once where Retry-After asks for more than a minute or the browser is offline, with the last answer', async () => {
        const sleep = async () => {};
        const busy = answers(refused(429, '1'));
        expect((await patientFetch('u', {}, { fetchImpl: busy, sleep })).status).toBe(429);
        expect(busy).toHaveBeenCalledTimes(5);
        const long = answers(refused(503, '61'));
        expect((await patientFetch('u', {}, { fetchImpl: long, sleep })).status).toBe(503);
        expect(long).toHaveBeenCalledTimes(1);
        const down = answers(new TypeError('Failed to fetch'));
        await expect(patientFetch('u', {}, { fetchImpl: down, sleep })).rejects.toThrow(TypeError);
        expect(down).toHaveBeenCalledTimes(5);
        vi.stubGlobal('navigator', { onLine: false });
        const offline = answers(new TypeError('Failed to fetch'));
        await expect(patientFetch('u', {}, { fetchImpl: offline, sleep })).rejects.toThrow(TypeError);
        expect(offline).toHaveBeenCalledOnce();
    });

    it('answers any other status at once', async () => {
        for (const status of [200, 204, 404, 500]) {
            const fetchImpl = answers(new Response(null, { status }));
            expect((await patientFetch('u', {}, { fetchImpl, sleep: async () => {} })).status).toBe(status);
            expect(fetchImpl).toHaveBeenCalledTimes(1);
        }
    });

    it('ends a wait when the signal aborts, and never tries an abort again', async () => {
        const controller = new AbortController(), fetchImpl = answers(refused(429, '30'));
        const waiting = patientFetch('u', { signal: controller.signal }, { fetchImpl });
        await vi.waitFor(() => expect(fetchImpl).toHaveBeenCalledOnce());
        controller.abort();
        await expect(waiting).rejects.toThrow(/abort/i);
        expect(fetchImpl).toHaveBeenCalledOnce();
        const aborted = answers(new DOMException('The operation was aborted.', 'AbortError'));
        await expect(patientFetch('u', {}, { fetchImpl: aborted, sleep: async () => {} })).rejects.toThrow('aborted');
        expect(aborted).toHaveBeenCalledOnce();
    });
});

describe('fetchVerified', () => {
    const right = Uint8Array.of(1, 2, 3, 4);
    const pin = { bytes: 4, sha256: createHash('sha256').update(right).digest('hex') };
    const serving = (body: Uint8Array) => answers(new Response(body.slice()));

    it('gives the bytes of the pin and refuses any other size or digest, without trying an impostor again', async () => {
        expect(await fetchVerified('u', pin, { fetchImpl: serving(right), sleep: async () => {} })).toEqual(right);
        for (const [body, fault] of [[Uint8Array.of(1, 2, 3, 5), 'checksum'], [Uint8Array.of(1, 2, 3, 4, 5), 'long'], [Uint8Array.of(1, 2, 3), 'short']] as const) {
            const fetchImpl = serving(body);
            await expect(fetchVerified('u', pin, { fetchImpl, sleep: async () => {} })).rejects.toMatchObject({ name: BytesVerificationError.name, fault });
            expect(fetchImpl).toHaveBeenCalledTimes(fault === 'short' ? 5 : 1);
        }
    });
});
