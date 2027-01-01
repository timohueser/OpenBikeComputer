// @vitest-environment happy-dom
import 'fake-indexeddb/auto';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Coordinate } from '../../planner/geo';
import type { TrailView } from '../engine';
import type { View } from '../view';
import { updateSettings } from '../../settings/settings.svelte';
import { writeFitRide } from '../../core/fit';
import type { RideRecord } from '../../library/records';
import { indoor, ridesOn } from './indoor';
import type { RidePlan } from './plan';
import { Ghost } from './ghost';
import { HeartRate, Trainer } from './sensors';
import type { RideLine } from './ride';
import type { Street } from './roads';
import { RideSession } from './session.svelte';

vi.mock('../../core/bridge', () => ({ initCore: async () => {} }));
vi.mock('../../core/fit', () => ({ writeFitRide: vi.fn(() => new Uint8Array(1)) }));
/** The roads that a test hands out in place of the worker. */
let roads: { line: RideLine; found: (streets: Street[]) => void };
vi.mock('./roads-ahead', () => ({
    drivesLeft: () => false,
    RoadsAhead: class {
        constructor(_: unknown, line: RideLine, found: (streets: Street[]) => void) { roads = { line, found }; }
        follow() {}
        close() {}
    },
}));

const START_MS = Date.UTC(2026, 11, 23, 18);
let time = 0;

/** An engine that draws a frame only when somebody sets a view, as the real one does. */
class Engine {
    asked = false;
    outputPixels = 4.1e6;
    onView?: (view: View) => void;
    readonly pacer = { rate: 60 };
    readonly showRoutes = vi.fn();
    readonly showPins = vi.fn();
    readonly showMarker = vi.fn();
    readonly setGuest = vi.fn();
    waterClock = 0;
    road?: number;
    features?: unknown;
    private pose = { lat: 47, lon: 8, heading: 0, pitch: 0, mode: 'walk', height: 1.6 } as View;
    get view() { return this.pose; }
    set view(next: View) { [this.pose, this.asked] = [next, true]; }

    /** Draws for `seconds` while somebody asks for frames, and gives their number. */
    draw(seconds: number, frameMs = 1000 / 30): number {
        const end = time + seconds * 1000;
        let frames = 0;
        for (; time < end && this.asked; frames++) {
            this.asked = false;
            time += frameMs;
            this.onView?.(this.pose);
        }
        return frames;
    }
}

/** Two kilometres to the north, flat. */
const line: Coordinate[] = [[8, 47], [8, 47.018]];
const flat = [{ progress: 0, height: 500 }, { progress: 1, height: 500 }];

function start(name = 'North', features?: unknown, earlier: RideRecord[] = [], profile: RidePlan['profile'] = flat) {
    const engine = Object.assign(new Engine(), { features }), far = vi.fn();
    const session = new RideSession(engine as unknown as TrailView, { name, bike: 'road', line, profile, surfaces: ['Paved'], climb: () => 0, earlier }, far);
    return { engine, session, far };
}

beforeEach(() => {
    time = 1000;
    vi.spyOn(performance, 'now').mockImplementation(() => time);
    vi.spyOn(Date, 'now').mockImplementation(() => START_MS + time);
    vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {} });
    Object.defineProperty(document, 'timeline', { configurable: true, value: { get currentTime() { return time; } } });
});
afterEach(() => void vi.restoreAllMocks());

describe('a ride on the trainer', () => {
    it('moves on with each drawn frame, and asks for none while the rider stands', () => {
        const { engine, session } = start();
        engine.draw(5);
        expect([session.state, engine.asked]).toEqual(['ready', false]);
        session.pretendWatts(200);
        engine.draw(60);
        expect(session.state).toBe('riding');
        expect(session.now.speed * 3.6).toBeGreaterThan(28);
        expect(engine.view.lat).toBeGreaterThan(47.003);
        session.pretendWatts(0);
        engine.draw(300);
        expect([session.state, engine.asked, session.now.speed, session.now.watts]).toEqual(['standing', false, 0, 0]);
    });

    it('draws less than the view of the planner, and gives the view back as it was', () => {
        const { engine, session } = start();
        expect([engine.pacer.rate, engine.outputPixels]).toEqual([30, 2.3e6]);
        session.destroy();
        expect([engine.pacer.rate, engine.outputPixels, engine.onView]).toEqual([60, 4.1e6, undefined]);
    });

    it('waits while the view loads', () => {
        const { engine, session } = start();
        session.pretendWatts(200);
        engine.draw(10);
        session.hold(true);
        engine.draw(1);
        const { lat } = engine.view;
        engine.view = { ...engine.view };
        engine.draw(10);
        expect([engine.asked, engine.view.lat]).toEqual([false, lat]);
        session.hold(false);
        engine.draw(1);
        expect(engine.view.lat).toBeGreaterThan(lat);
        session.destroy();
    });

    it('stands on the road, not on the ground under it, and moves the water and the cars only as long as it draws', () => {
        const { engine, session } = start('Road', () => {}), cars = engine.setGuest.mock.lastCall![0];
        expect(engine.road).toBeUndefined();
        roads.line.keepTo(0, Float32Array.from({ length: 3000 }, (_, i) => [1.6, 0, 503][i % 3]));
        roads.found([]);
        expect(engine.road).toBeCloseTo(503);
        expect((engine.view.lon - 8) * 111_195 * Math.cos(47 * Math.PI / 180)).toBeCloseTo(1.6, 1);
        const place = vi.spyOn(cars, 'place'), still = engine.waterClock;
        engine.draw(10);
        expect([engine.waterClock, place.mock.calls.length]).toEqual([still, 0]);
        session.pretendWatts(150);
        const frames = engine.draw(10);
        expect(engine.waterClock - still).toBeCloseTo(10, 0);
        expect(place).toHaveBeenCalledTimes(frames);
        session.destroy();
        expect([engine.waterClock, engine.road, engine.setGuest.mock.lastCall![0]]).toEqual([0, undefined, undefined]);
    });

    it('takes a smaller picture on a computer that misses frames for a while, but not after one slow moment', () => {
        const { engine, session } = start();
        session.pretendWatts(150);
        engine.draw(5, 1000 / 20);
        engine.draw(5);
        expect(engine.outputPixels).toBe(2.3e6);
        engine.draw(13, 1000 / 20);
        expect(engine.outputPixels).toBe(1.5e6);
        session.destroy();
    });

    it('keeps a look to the side for a minute, then looks ahead again', () => {
        const { engine, session } = start();
        session.pretendWatts(150);
        engine.draw(5);
        engine.view = { ...engine.view, heading: engine.view.heading + 90 };
        engine.draw(50);
        expect(engine.view.heading).toBeCloseTo(90, 0);
        engine.draw(40);
        expect(engine.view.heading).toBeLessThan(2);
        session.destroy();
    });

    it('stays on the road when a rider who stands looks around', () => {
        const { engine } = start(), { lat } = engine.view;
        engine.draw(1);
        engine.view = { ...engine.view, lat: lat + 0.001, heading: 40 };
        engine.draw(1);
        expect(engine.view).toMatchObject({ lat, heading: 40, mode: 'walk' });
    });

    it('stays on the road, and looks where it looked, when two fingers fly the eye', () => {
        const { engine, session } = start();
        engine.draw(1);
        const { lat, pitch, height } = engine.view, fly = () => { engine.view = { ...engine.view, lat: engine.view.lat - 0.001, pitch: -80, mode: 'fly', height: 90 }; };
        fly();
        engine.draw(1);
        expect(engine.view).toMatchObject({ lat, pitch, height, mode: 'walk' });
        session.pretendWatts(150);
        engine.draw(5);
        const there = engine.view.lat;
        fly();
        engine.draw(0.1);
        expect(engine.view).toMatchObject({ height, mode: 'walk' });
        expect(engine.view.lat).toBeGreaterThanOrEqual(there);
        expect(engine.view.pitch).toBeCloseTo(pitch);
        session.destroy();
    });

    it('trains by the clock: the paint ends where the rider is when the time is up, and each round has its watts', async () => {
        updateSettings({ ftp: { value: 200, at: 1, device: false } });
        const { engine, session } = start('Train'), painted = () => engine.showRoutes.mock.lastCall![0] as { line: Coordinate[]; colours: string[] }[];
        session.train({ id: 'short', minutes: 30, own: { short: { rounds: 2, seconds: 60, rest: 30, share: 1.1 } } });
        session.pretendWatts(220);
        engine.draw(1);
        session.skip();
        expect(session.stretches.map(({ round, effort }) => [round, effort])).toEqual([[1, 'out'], [2, 'out']]);
        engine.draw(58);
        expect([session.training!.part, session.training!.rounds[0].target, session.training!.on]).toEqual([1, 220, true]);
        const end = painted()[0].line.at(-1)!, { left } = session.training!;
        expect(left).toBeLessThan(5);
        expect((end[1] - engine.view.lat) * 111_195).toBeCloseTo(session.now.speed * left, -1);
        engine.draw(6);
        expect(session.training!.part).toBe(2);
        const [{ joules, seconds }] = session.training!.rounds;
        expect(joules / seconds).toBeGreaterThan(210);
        session.skip();
        expect([session.training!.part, painted().length]).toEqual([3, 1]);
        await session.end();
        expect(session.training!.rounds).toHaveLength(1);
        updateSettings({ ftp: null });
    });

    it('paints the road again only when the parts on it have moved, and nothing for an easy ride', () => {
        updateSettings({ ftp: { value: 200, at: 1, device: false } });
        const { engine, session } = start('Paint');
        session.train({ id: 'eights', minutes: 30, own: {} });
        session.skip();
        session.pretendWatts(210);
        engine.draw(20);
        const { length } = engine.showRoutes.mock.calls;
        engine.draw(20);
        expect(engine.showRoutes.mock.calls.length - length).toBeLessThan(6);
        session.train({ id: 'light' });
        expect(engine.showRoutes.mock.lastCall![0]).toEqual([]);
        session.destroy();
        updateSettings({ ftp: null });
    });

    it('paints a workout in its own colour where another one had the same parts', () => {
        // So few watts that the first round begins on the short road.
        updateSettings({ ftp: { value: 50, at: 1, device: false } });
        const { engine, session } = start('Colour'), colours = () => (engine.showRoutes.mock.lastCall![0] as { colours: string[] }[]).map(({ colours }) => colours[0]);
        session.train({ id: 'eights', minutes: 45, own: { blocks: { seconds: 480, share: 1.05 } } });
        const [hard] = colours();
        session.train({ id: 'blocks' });
        expect(colours()[0]).not.toBe(hard);
        session.destroy();
        updateSettings({ ftp: null });
    });

    it('needs a threshold power for a workout, but not for a test, and gives each drawn frame to the display', async () => {
        const { engine, session } = start('Test'), frames = vi.fn();
        session.onFrame = frames;
        session.train({ id: 'eights' });
        expect([session.training, session.whole]).toEqual([undefined, undefined]);
        session.train({ id: 'ramp' });
        expect(session.training!.plan.test).toBe(true);
        session.pretendWatts(150);
        expect(frames).toHaveBeenCalledTimes(engine.draw(2));
        // A rider who stands has ended the ramp.
        session.skip();
        engine.draw(40);
        session.pretendWatts(0);
        engine.draw(200);
        expect([session.state, session.training!.part]).toEqual(['standing', session.training!.plan.parts.length - 1]);
        session.destroy();
    });

    it('has a rider ahead only where the engine knows the road, and only when the rider wants one', () => {
        updateSettings({ ftp: { value: 200, at: 1, device: false } });
        const lone = start('Alone'), { session } = start('Led', () => {});
        for (const one of [lone.session, session]) one.train({ id: 'eights', leader: true });
        expect([lone.session.leads, lone.session.training!.gap, session.leads]).toEqual([false, undefined, true]);
        expect(session.training!.gap).toBeCloseTo(3.6);
        session.train({ leader: false });
        expect(session.training!.gap).toBeUndefined();
        [lone.session, session].forEach(one => one.destroy());
        updateSettings({ ftp: null });
    });

    it('shows the heart of a rider who stands in a workout, and paints nothing for it', async () => {
        updateSettings({ ftp: { value: 200, at: 1, device: false } });
        const { engine, session } = start('Heart'), sensor = vi.spyOn(HeartRate, 'connect').mockResolvedValue(undefined);
        session.choose('workout');
        session.pretendWatts(150);
        engine.draw(20);
        session.pretendWatts(0);
        engine.draw(300);
        await session.connect('heart');
        const paints = engine.showRoutes.mock.calls.length;
        sensor.mock.lastCall![0](123);
        expect([session.state, session.now.bpm, engine.showRoutes.mock.calls.length]).toEqual(['standing', 123, paints]);
        session.skip();
        expect([session.training!.part, engine.showRoutes.mock.calls.length]).toEqual([1, paints + 1]);
        session.destroy();
        updateSettings({ ftp: null });
    });

    it('shows no heart rate any more when the sensor falls silent while the rider stands', async () => {
        vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
        const { engine, session } = start('Silent'), sensor = vi.spyOn(HeartRate, 'connect').mockResolvedValue(undefined);
        await session.connect('heart');
        sensor.mock.lastCall![0](88);
        vi.advanceTimersByTime(7000);
        sensor.mock.lastCall![0](90);
        vi.advanceTimersByTime(7000);
        expect(session.now.bpm).toBe(90);
        engine.asked = false;
        vi.advanceTimersByTime(7000);
        expect([session.now.bpm, engine.asked]).toEqual([undefined, false]);
        session.destroy();
        vi.useRealTimers();
    });

    it('gives back a sensor and the screen lock that come after the rider has left, and hears nothing from them', async () => {
        const late = <T>() => { let come: (value: T) => void; return { promise: new Promise<T>(resolve => come = resolve), come: (value: T) => come(value) }; };
        const trainer = late<Trainer>(), heart = late<HeartRate>(), lock = late<{ release: () => void }>(), end = vi.fn();
        const trainers = vi.spyOn(Trainer, 'connect').mockReturnValue(trainer.promise), hearts = vi.spyOn(HeartRate, 'connect').mockReturnValue(heart.promise);
        Object.defineProperty(navigator, 'wakeLock', { configurable: true, value: { request: () => lock.promise } });
        const { engine, session } = start('Late'), connected = [session.connect('trainer'), session.connect('heart')];
        session.destroy();
        engine.asked = false;
        const [read, trainerLink] = trainers.mock.lastCall!, [beat, heartLink] = hearts.mock.lastCall!;
        read({ watts: 200, cadence: 90 });
        beat(120);
        [trainerLink, heartLink].forEach(link => link('connected'));
        expect([session.trainerLink, session.heartLink, session.now.bpm, engine.asked]).toEqual([undefined, undefined, undefined, false]);
        trainer.come({ close: () => end('trainer') } as unknown as Trainer);
        heart.come({ close: () => end('heart') } as unknown as HeartRate);
        lock.come({ release: () => end('lock') });
        await Promise.all(connected);
        expect(end.mock.calls.flat().sort()).toEqual(['heart', 'lock', 'trainer']);
        expect([session.trainer, session.heart]).toEqual([undefined, undefined]);
        Reflect.deleteProperty(navigator, 'wakeLock');
    });

    it('connects a sensor once when it is asked twice, and lets the next try begin after a failure', async () => {
        let come: (trainer: Trainer) => void = () => {};
        const { session } = start('Twice'), close = vi.fn(), hearts = vi.spyOn(HeartRate, 'connect').mockResolvedValue(undefined);
        const trainers = vi.spyOn(Trainer, 'connect').mockReturnValue(new Promise(resolve => come = resolve)), tries = [session.connect('trainer'), session.connect('trainer')];
        // A trainer that is on its way holds up no other sensor.
        await session.connect('heart');
        expect([trainers.mock.calls.length, hearts.mock.calls.length, session.connecting]).toEqual([1, 1, { trainer: true, heart: false }]);
        come({ close } as unknown as Trainer);
        await Promise.all(tries);
        trainers.mockRejectedValue(new Error('no answer'));
        await expect(session.connect('trainer')).rejects.toThrow('no answer');
        expect([close.mock.calls.length, session.connecting.trainer]).toEqual([1, false]);
        session.destroy();
    });

    it('climbs nothing over a part of the route with no heights', () => {
        const height = (progress: number, height: number | null) => ({ progress, height });
        const { engine, session } = start('Gap', undefined, [], [height(0, 1500), height(0.1, 1500), height(0.15, null), height(0.2, null), height(0.25, 1510), height(1, 1510)]);
        session.pretendWatts(200);
        engine.draw(120);
        expect(session.now.metres).toBeGreaterThan(700);
        expect(session.now.climbed).toBe(0);
        session.destroy();
    });

    it('rides against the ride that went on from the chosen start, whichever file is read first', async () => {
        const ride = (key: string, from: number, to: number) => ({ key, indoor: { route: '', from, to }, summary: { start: 0 } }) as unknown as RideRecord;
        const ghosts = new Map<string, (ghost: Ghost) => void>();
        vi.spyOn(Ghost, 'of').mockImplementation(({ key }) => new Promise(resolve => ghosts.set(key, resolve)));
        const { session } = start('Rivals', undefined, [ride('new', 1000, 1800), ride('old', 0, 1900)]), ghost = (at: number) => ({ covers: () => true, at: () => at }) as unknown as Ghost;
        session.place(0);
        session.choose('again');
        session.place(1200);
        expect([...ghosts.keys(), session.rival!.key]).toEqual(['old', 'new', 'new']);
        ghosts.get('new')!(ghost(1250));
        ghosts.get('old')!(ghost(1900));
        await Promise.resolve().then(() => {});
        expect(session.now.lead).toBe(50);
        session.destroy();
    });

    it('is kept apart from the real rides, with the stretch that it rode, and the next ride can go on from there', async () => {
        const { engine, session } = start();
        session.pretendWatts(200);
        engine.draw(60);
        await session.end();
        const [ride] = await indoor.rides(), rode = session.now.metres;
        expect(session.kept).toMatchObject({ key: ride.key });
        expect(ride).toMatchObject({ name: 'North', indoor: { from: 0, to: rode }, summary: { bike: 'road' } });
        const next = start('North', undefined, await ridesOn(ride.indoor!.route));
        expect([next.session.left, next.session.from]).toEqual([rode, rode]);
        expect(next.engine.view.lat).toBeCloseTo(engine.view.lat, 5);
        next.far.mockClear();
        next.session.place(0);
        expect(next.far).toHaveBeenCalled();
        next.session.choose('again');
        expect([next.session.from, next.session.rival?.key]).toEqual([0, ride.key]);
    });

    it('has a pause in its file where the tab drew nothing and where the rider stood', async () => {
        const { engine, session } = start('Pauses');
        session.pretendWatts(200);
        engine.draw(30);
        time += 60_000;
        engine.draw(30);
        session.pretendWatts(0);
        engine.draw(300);
        time += 60_000;
        session.pretendWatts(200);
        engine.draw(30);
        await session.end();
        const { samples } = vi.mocked(writeFitRide).mock.lastCall![0], starts = samples.filter(({ segmentStart }) => segmentStart).map(({ timeS }) => timeS - samples[0].timeS);
        expect(starts).toHaveLength(3);
        expect(starts.slice(0, 2)).toEqual([0, 90]);
    });

    it('ends at the end of the route, though the rider still pedals', async () => {
        const { engine, session } = start('Finish');
        session.pretendWatts(200);
        engine.draw(400);
        expect([session.state, engine.asked]).toEqual(['ended', false]);
        expect(session.now.metres).toBeGreaterThan(session.route.length - 2);
        await vi.waitFor(() => expect(session.kept).toMatchObject({ name: 'Finish' }));
    });

    it('is not kept when it was only a try', async () => {
        const { engine, session } = start('Try');
        session.pretendWatts(200);
        engine.draw(10);
        await session.end();
        expect(session.kept).toBe('short');
        expect((await indoor.rides()).filter(({ name }) => name === 'Try')).toEqual([]);
    });
});
