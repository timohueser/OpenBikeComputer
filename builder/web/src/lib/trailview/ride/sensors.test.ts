import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Trainer, type Link, type Reading } from './sensors';

const FTMS = 0x1826, BIKE_DATA = 0x2ad2, CONTROL_POINT = 0x2ad9, SET_SIMULATION = 0x11;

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

/** A trainer that can drop its connection, and drop again inside the next tries. */
function trainer() {
    const device = Object.assign(new EventTarget(), { name: 'VANRYSEL-HT', drops: 0, connects: 0, grades: [] as number[], bike: new Characteristic() });
    const control = () => new Characteristic(bytes => { if (bytes[0] === SET_SIMULATION) device.grades.push(new DataView(bytes.buffer).getInt16(3, true) / 100); });
    const lose = () => { gatt.connected = false; device.dispatchEvent(new Event('gattserverdisconnected')); };
    const gatt = {
        connected: false,
        async connect() { device.connects++; gatt.connected = true; return gatt; },
        disconnect() { gatt.connected = false; },
        async getPrimaryService(id: number) {
            if (device.drops-- > 0) { lose(); throw new Error('GATT Server is disconnected.'); }
            if (id !== FTMS) throw new Error('no such service');
            device.bike = new Characteristic();
            return { getCharacteristic: async (which: number) => ({ [BIKE_DATA]: device.bike, [CONTROL_POINT]: control() })[which] };
        },
    };
    return Object.assign(device, { gatt, lose });
}

async function connect(device: ReturnType<typeof trainer>) {
    vi.stubGlobal('navigator', { bluetooth: { requestDevice: async () => device } });
    const links: Link[] = [], readings: Reading[] = [];
    const sensor = await Trainer.connect(reading => readings.push(reading), link => links.push(link)).catch(() => undefined);
    return { sensor, links, readings };
}

describe('a trainer that drops its connection', () => {
    beforeEach(() => void vi.useFakeTimers());
    afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });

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
