import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Trainer, type Link, type Reading } from './sensors';

const FTMS = 0x1826, BIKE_DATA = 0x2ad2, CONTROL_POINT = 0x2ad9, REQUEST_CONTROL = 0x00, START = 0x07, SET_SIMULATION = 0x11;
const SUCCESS = 1, NOT_PERMITTED = 5;

class Characteristic extends EventTarget {
    value?: DataView;
    constructor(private readonly written: (bytes: Uint8Array) => void = () => {}) { super(); }
    async startNotifications() {}
    async writeValueWithResponse(bytes: Uint8Array) { this.written(bytes); }
    send(...bytes: number[]) {
        this.value = new DataView(new Uint8Array(bytes).buffer);
        this.dispatchEvent(new Event('characteristicvaluechanged'));
    }
}

/** A trainer that can drop its connection, and drop again inside the next tries. It answers each command with `result`, if it
 * has one, after `lateMs`; `log` has the commands before the grade and the answers to them. */
function trainer() {
    const device = Object.assign(new EventTarget(), {
        name: 'VANRYSEL-HT', drops: 0, connects: 0, log: [] as string[], grades: [] as number[], bike: new Characteristic(),
        result: (_: number): number | undefined => SUCCESS, lateMs: 0,
    });
    const control = () => {
        const point: Characteristic = new Characteristic(bytes => {
            if (!gatt.connected) throw new Error('GATT Server is disconnected.');
            const [command] = bytes, result = device.result(command), grade = command === SET_SIMULATION;
            if (grade) device.grades.push(new DataView(bytes.buffer).getInt16(3, true) / 100);
            else device.log.push(`asked ${command}`);
            if (result !== undefined) setTimeout(() => {
                if (!grade) device.log.push(`answered ${command}`);
                point.send(0x80, command, result);
            }, device.lateMs);
        });
        return point;
    };
    const lose = () => { gatt.connected = false; device.dispatchEvent(new Event('gattserverdisconnected')); };
    const gatt = {
        connected: false,
        async connect() { device.connects++; gatt.connected = true; return gatt; },
        disconnect() { if (gatt.connected) lose(); },
        async getPrimaryService(id: number) {
            if (device.drops-- > 0) { lose(); throw new Error('GATT Server is disconnected.'); }
            if (id !== FTMS) throw new Error('no such service');
            device.bike = new Characteristic();
            return { getCharacteristic: async (which: number) => ({ [BIKE_DATA]: device.bike, [CONTROL_POINT]: control() })[which] };
        },
    };
    return Object.assign(device, { gatt, lose });
}

/** Connects, with `waitMs` for a trainer that is slow to answer. */
async function connect(device: ReturnType<typeof trainer>, waitMs = 10) {
    vi.stubGlobal('navigator', { bluetooth: { requestDevice: async () => device } });
    const links: Link[] = [], readings: Reading[] = [];
    const sensor = Trainer.connect(reading => readings.push(reading), link => links.push(link)).catch(() => undefined);
    await vi.advanceTimersByTimeAsync(waitMs);
    return { sensor: await sensor, links, readings };
}

beforeEach(() => void vi.useFakeTimers());
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); vi.restoreAllMocks(); });

describe('the control of a trainer', () => {
    it('is asked for first, and the next command waits for the answer', async () => {
        const device = trainer();
        device.lateMs = 500;
        const { sensor, links } = await connect(device, 1100);
        expect(device.log).toEqual(['asked 0', 'answered 0', 'asked 7', 'answered 7']);
        expect([sensor!.controls, links]).toEqual([true, ['connected']]);
        sensor!.close();
    });

    it('is taken as given when the trainer never answers, or refuses only to start', async () => {
        const silent = trainer(), ready = trainer();
        silent.result = () => undefined;
        ready.result = command => command === START ? 2 : SUCCESS;
        vi.spyOn(console, 'warn').mockImplementation(() => {});
        for (const device of [silent, ready]) {
            const { sensor } = await connect(device, 5000);
            sensor!.setGrade(3, true);
            expect([sensor!.controls, device.grades.at(-1)]).toEqual([true, 3]);
            sensor!.close();
        }
    });

    it('is no connection when the trainer refuses it, and is asked for again after a drop', async () => {
        const device = trainer();
        vi.spyOn(console, 'warn').mockImplementation(() => {});
        device.result = () => NOT_PERMITTED;
        expect(await connect(device)).toMatchObject({ sensor: undefined, links: [] });
        expect([device.gatt.connected, device.log]).toEqual([false, ['asked 0', 'answered 0']]);

        device.result = () => SUCCESS;
        const { sensor, links, readings } = await connect(device);
        device.result = () => NOT_PERMITTED;
        device.lose();
        await vi.advanceTimersByTimeAsync(5000);
        expect([links, sensor!.controls]).toEqual([['connected', 'reconnecting'], false]);
        device.result = () => SUCCESS;
        await vi.advanceTimersByTimeAsync(5000);
        expect([links.at(-1), sensor!.controls]).toEqual(['connected', true]);
        device.bike.send(0x40, 0, 0, 0, 200, 0);
        expect(readings).toEqual([{ watts: 200 }]);
        sensor!.close();
    });

    it('is lost with a refusal that comes after the wait for it, before the connection is complete and after', async () => {
        const device = trainer();
        vi.spyOn(console, 'warn').mockImplementation(() => {});
        device.result = command => command === REQUEST_CONTROL ? NOT_PERMITTED : SUCCESS;
        device.lateMs = 2600;
        expect(await connect(device, 5000)).toMatchObject({ sensor: undefined, links: [] });
        expect([device.gatt.connected, device.log]).toEqual([false, ['asked 0', 'asked 7', 'answered 0', 'answered 7']]);

        device.lateMs = 5000;
        const { sensor, links } = await connect(device, 4500);
        sensor!.setGrade(3, true);
        expect([links, sensor!.controls, device.grades.at(-1)]).toEqual([['connected'], true, 3]);
        await vi.advanceTimersByTimeAsync(1000);
        sensor!.setGrade(6, true);
        expect([links, sensor!.controls, device.grades.at(-1)]).toEqual([['connected', 'reconnecting'], false, 3]);
        sensor!.close();
    });

    it('is not kept by a connection that drops while the trainer is asked', async () => {
        const device = trainer(), { sensor, links } = await connect(device);
        device.result = () => undefined;
        device.lose();
        await vi.advanceTimersByTimeAsync(2500);
        // The try waits for the answer to its second command.
        expect(device.log.slice(-2)).toEqual(['asked 0', 'asked 7']);
        device.lose();
        await vi.advanceTimersByTimeAsync(2000);
        expect([links, sensor!.controls]).toEqual([['connected', 'reconnecting'], false]);
        device.result = () => SUCCESS;
        await vi.advanceTimersByTimeAsync(5000);
        expect(links.at(-1)).toBe('connected');
        sensor!.close();
    });

    it('sends a grade again that the trainer refused', async () => {
        const device = trainer(), { sensor } = await connect(device), sent = () => device.grades.splice(0);
        vi.spyOn(console, 'warn').mockImplementation(() => {});
        await vi.advanceTimersByTimeAsync(1000);
        sent();
        device.result = () => NOT_PERMITTED;
        sensor!.setGrade(3, true);
        await vi.advanceTimersByTimeAsync(2000);
        expect(sent()).toEqual([3, 3, 3]);
        device.result = () => SUCCESS;
        await vi.advanceTimersByTimeAsync(3000);
        expect(sent()).toEqual([3]);
        sensor!.close();
    });
});

describe('a trainer that drops its connection', () => {
    it('connects again by itself, sends the grade again and is read once, also when it drops inside a try', async () => {
        const device = trainer(), { sensor, links, readings } = await connect(device);
        sensor!.setGrade(4);
        await vi.advanceTimersByTimeAsync(1000);
        // Two tries, which each look for two services.
        device.drops = 4;
        device.lose();
        expect(sensor!.controls).toBe(false);
        await vi.advanceTimersByTimeAsync(10_000);
        expect(links).toEqual(['connected', 'reconnecting', 'connected']);
        expect([device.connects, device.grades]).toEqual([4, [4, 4]]);
        device.bike.send(0x40, 0, 0, 0, 200, 0);
        expect(readings).toEqual([{ watts: 200 }]);
        sensor!.close();
    });

    it('is let go when it comes back only after the rider has left', async () => {
        const device = trainer(), { sensor, links } = await connect(device), { gatt } = device, back = gatt.connect;
        gatt.connect = () => new Promise(resolve => setTimeout(() => resolve(back()), 1000));
        device.lose();
        await vi.advanceTimersByTimeAsync(500);
        sensor!.close();
        await vi.advanceTimersByTimeAsync(10_000);
        expect([device.connects, gatt.connected, links]).toEqual([2, false, ['connected', 'reconnecting']]);
    });

    it('is no connection when the first one fails, and is given up after a minute', async () => {
        const never = trainer();
        never.drops = 1;
        expect(await connect(never)).toMatchObject({ sensor: undefined, links: [] });
        await vi.advanceTimersByTimeAsync(10_000);
        expect(never.connects).toBe(1);

        const gone = trainer(), { links } = await connect(gone);
        gone.drops = 1000;
        gone.lose();
        await vi.advanceTimersByTimeAsync(90_000);
        expect(links).toEqual(['connected', 'reconnecting', 'lost']);
    });
});
