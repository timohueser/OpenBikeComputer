/** The sensors of a ride over Web Bluetooth: a smart trainer with FTMS (Fitness Machine Service) or a power meter, and a heart rate sensor. */
import { MAX_GRADE, TRAINER_ROAD } from './ride';

export interface Reading { watts?: number; cadence?: number }
export type Link = 'connected' | 'reconnecting' | 'lost';

const FTMS = 0x1826, BIKE_DATA = 0x2ad2, CONTROL_POINT = 0x2ad9;
const CYCLING_POWER = 0x1818, POWER_MEASUREMENT = 0x2a63;
const HEART_RATE = 0x180d, HEART_RATE_MEASUREMENT = 0x2a37;
const REQUEST_CONTROL = 0x00, START = 0x07, SET_SIMULATION = 0x11, SUCCESS = 1;
/** A power meter at the pedals reads what the chain still loses on its way to the wheel. A trainer measures behind the chain. */
const CHAIN = 0.97;
const GRADE_EVERY_MS = 1000;
const RETRY_MS = 1500, RETRIES = 40;
/** A trainer that has not answered a command by then does not answer it at all. */
const ANSWER_MS = 2000;

// TypeScript's DOM library has no Web Bluetooth.
interface Characteristic extends EventTarget {
    value?: DataView;
    startNotifications(): Promise<unknown>;
    writeValueWithResponse(value: BufferSource): Promise<void>;
}
interface Service { getCharacteristic(id: number): Promise<Characteristic> }
interface Server { connected: boolean; connect(): Promise<Server>; disconnect(): void; getPrimaryService(id: number): Promise<Service> }
interface Device extends EventTarget { name?: string; gatt: Server }
interface Bluetooth { requestDevice(options: object): Promise<Device> }
const bluetooth = () => (navigator as Navigator & { bluetooth?: Bluetooth }).bluetooth;

export const hasBluetooth = () => !!bluetooth();

/** Indoor Bike Data: a flags word, then the fields that it names, in this order. Bit 0 clear means that the speed is there. */
export function readBikeData(data: DataView): Reading {
    const flags = data.getUint16(0, true), has = (bit: number) => !!(flags & 1 << bit), reading: Reading = {};
    let at = 2;
    if (!has(0)) at += 2;
    if (has(1)) at += 2;
    if (has(2)) { reading.cadence = data.getUint16(at, true) / 2; at += 2; }
    if (has(3)) at += 2;
    if (has(4)) at += 3;
    if (has(5)) at += 2;
    if (has(6)) reading.watts = data.getInt16(at, true);
    return reading;
}

/** Heart Rate Measurement: bit 0 of the flags says that the beats per minute take two bytes. */
export const readHeartRate = (data: DataView): number => data.getUint8(0) & 1 ? data.getUint16(1, true) : data.getUint8(1);

/** Set Indoor Bike Simulation Parameters: no wind, and the grade in hundredths of a percent. A machine may refuse a grade
 * out of its range, which would leave the last one set. */
export function simulation(grade: number): Uint8Array<ArrayBuffer> {
    const data = new DataView(new ArrayBuffer(7));
    data.setUint8(0, SET_SIMULATION);
    data.setInt16(3, Math.round(Math.max(-MAX_GRADE, Math.min(MAX_GRADE, grade)) * 100), true);
    data.setUint8(5, Math.round(TRAINER_ROAD.crr * 1e4));
    data.setUint8(6, Math.round(TRAINER_ROAD.air * 100));
    return new Uint8Array(data.buffer);
}

/** Opens the device picker of the browser, so it needs a click. Undefined when the rider closes the picker. */
async function pick(options: object): Promise<Device | undefined> {
    try {
        return await bluetooth()!.requestDevice(options);
    } catch (error) {
        if (error instanceof DOMException && error.name === 'NotFoundError') return undefined;
        throw error;
    }
}

/** A sensor that connects again after a drop, until it is closed. */
abstract class Sensor {
    protected closed = false;
    private retrying = false;

    protected constructor(protected readonly device: Device, private readonly onLink: (link: Link) => void) {}

    get name(): string | undefined {
        return this.device.name;
    }

    close(): void {
        this.closed = true;
        this.device.removeEventListener('gattserverdisconnected', this.dropped);
        this.device.gatt.disconnect();
    }

    /** The first connection: it closes the sensor when it fails. Only a drop after it is worth another try. */
    protected async start(): Promise<this> {
        try {
            await this.connect();
        } catch (error) {
            this.close();
            throw error;
        }
        this.device.addEventListener('gattserverdisconnected', this.dropped);
        return this;
    }

    /** Subscribes to what the sensor sends. */
    protected abstract open(server: Server): Promise<void>;
    protected drop(): void {}

    protected async listen(characteristic: Characteristic, read: (data: DataView) => void): Promise<void> {
        characteristic.addEventListener('characteristicvaluechanged', () => { if (characteristic.value) read(characteristic.value); });
        await characteristic.startNotifications();
    }

    private async connect(): Promise<void> {
        const { gatt } = this.device;
        try {
            await this.open(await gatt.connect());
            // `open` can wait for an answer, which a dropped connection never gives. A try that is on its way when the sensor
            // is closed connects all the same.
            if (!gatt.connected || this.closed) throw new Error('The connection dropped.');
        } catch (error) {
            // On a connection that is still up, the next try would listen a second time.
            gatt.disconnect();
            this.drop();
            throw error;
        }
        this.onLink('connected');
    }

    // D100 owners report that it drops the connection after some minutes, so a drop is no end of the ride.
    private readonly dropped = async () => {
        this.drop();
        // A drop inside a try fails that try.
        if (this.retrying) return;
        this.retrying = true;
        this.onLink('reconnecting');
        let linked = false;
        for (let i = 0; i < RETRIES && !linked && !this.closed; i++) {
            linked = await this.connect().then(() => true, () => false);
            if (!linked) await new Promise(resolve => setTimeout(resolve, RETRY_MS));
        }
        this.retrying = false;
        if (!linked && !this.closed) this.onLink('lost');
    };
}

export class HeartRate extends Sensor {
    /** The names are those of watches that send their heart rate but may not say so before a connection. */
    static async connect(onBeat: (bpm: number) => void, onLink: (link: Link) => void): Promise<HeartRate | undefined> {
        const names = ['Garmin', 'Forerunner', 'fenix', 'epix', 'Venu', 'vivoactive', 'Instinct', 'Enduro'];
        const device = await pick({ filters: [{ services: [HEART_RATE] }, ...names.map(namePrefix => ({ namePrefix }))], optionalServices: [HEART_RATE] });
        return device && new HeartRate(device, onBeat, onLink).start();
    }

    private constructor(device: Device, private readonly onBeat: (bpm: number) => void, onLink: (link: Link) => void) {
        super(device, onLink);
    }

    protected async open(server: Server): Promise<void> {
        const service = await server.getPrimaryService(HEART_RATE);
        await this.listen(await service.getCharacteristic(HEART_RATE_MEASUREMENT), data => this.onBeat(readHeartRate(data)));
    }
}

export class Trainer extends Sensor {
    private control?: Characteristic;
    private grade = 0;
    private sent?: number;
    private sending = false;
    // Chrome runs one GATT operation at a time per device: the grade goes out on a clock, never on a frame.
    private readonly timer = setInterval(() => void this.sendGrade(), GRADE_EVERY_MS);

    static async connect(onReading: (reading: Reading) => void, onLink: (link: Link) => void): Promise<Trainer | undefined> {
        const device = await pick({
            filters: [{ services: [FTMS] }, { services: [CYCLING_POWER] }, { namePrefix: 'VANRYSEL' }, { namePrefix: 'Van Rysel' }],
            optionalServices: [FTMS, CYCLING_POWER],
        });
        return device && new Trainer(device, onReading, onLink).start();
    }

    private constructor(device: Device, private readonly onReading: (reading: Reading) => void, onLink: (link: Link) => void) {
        super(device, onLink);
    }

    /** Whether the trainer takes the grade; false for a sensor that reports power alone. */
    get controls(): boolean {
        return !!this.control;
    }

    /** The grade goes out on the clock, or at once after a shift, which the rider waits for. */
    setGrade(grade: number, atOnce = false): void {
        this.grade = grade;
        if (atOnce) void this.sendGrade();
    }

    close(): void {
        clearInterval(this.timer);
        super.close();
    }

    protected drop(): void {
        this.control = undefined;
    }

    protected async open(server: Server): Promise<void> {
        const machine = await server.getPrimaryService(FTMS).catch(() => undefined);
        this.sent = undefined;
        if (!machine) {
            const power = await server.getPrimaryService(CYCLING_POWER);
            return this.listen(await power.getCharacteristic(POWER_MEASUREMENT), data => this.onReading({ watts: data.getInt16(2, true) * CHAIN }));
        }
        await this.listen(await machine.getCharacteristic(BIKE_DATA), data => this.onReading(readBikeData(data)));
        const control = await machine.getCharacteristic(CONTROL_POINT).catch(() => undefined);
        if (!control) return;
        const answers = new Map<number, () => void>();
        // The trainer answers each command with an indication, and refuses commands from a client that does not listen.
        await this.listen(control, value => {
            if (value.byteLength < 3) return;
            const command = value.getUint8(1), result = value.getUint8(2);
            if (result !== SUCCESS) {
                console.warn(`The trainer refused command ${command}: result ${result}.`);
                // Another app can hold the control. A refusal ends the connection, however late it comes, and the next try asks again.
                if (command === REQUEST_CONTROL) this.device.gatt.disconnect();
                // The trainer still has the grade before: this one goes out again.
                if (command === SET_SIMULATION) this.sent = undefined;
            }
            answers.get(command)?.();
        });
        /** Waits for the answer of the trainer. One that gives none may do the command all the same. */
        const ask = async (command: number): Promise<void> => {
            const answer = new Promise<void>(resolve => answers.set(command, resolve));
            await control.writeValueWithResponse(new Uint8Array([command]));
            await Promise.race([answer, new Promise<void>(resolve => setTimeout(resolve, ANSWER_MS))]);
        };
        await ask(REQUEST_CONTROL);
        // A trainer that is always ready may refuse this one and still take the grade.
        await ask(START);
        this.control = control;
    }

    private async sendGrade(): Promise<void> {
        const { control, grade } = this;
        if (!control || this.sending || !this.device.gatt.connected || (this.sent !== undefined && Math.abs(grade - this.sent) < 0.1)) return;
        this.sent = grade;
        this.sending = true;
        await control.writeValueWithResponse(simulation(grade)).catch((error: unknown) => {
            this.sent = undefined;
            console.warn('The trainer did not take the grade:', error);
        });
        this.sending = false;
    }
}
