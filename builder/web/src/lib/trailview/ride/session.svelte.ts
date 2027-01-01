/** A ride on the trainer along a route: the watts move the eye, the road's grade goes to the trainer, and each second is kept. */
import { initCore } from '../../core/bridge';
import { writeFitRide, type FitSample } from '../../core/fit';
import { rideKeyAt } from '../../library/import';
import type { RideRecord } from '../../library/records';
import { rideSummary } from '../../library/summary';
import { cumulative } from '../../planner/geo';
import { worldPixel } from '../../planner/layers/mercator';
import type { Surface } from '../../planner/routing';
import { climbs } from '../../planner/search/segments';
import { settings } from '../../settings/settings.svelte';
import type { TrailView } from '../engine';
import { WALK_EYE } from '../frame/camera';
import { UNITS } from '../frame/space';
import type { View } from '../view';
import { CARS } from '../models/cars';
import { Company } from './company';
import { Ghost } from './ghost';
import { indoor, keepPicture, routeKey, stopped } from './indoor';
import { Intervals, type Round, type Stretch } from './intervals';
import { Leader } from './leader';
import type { RidePlan } from './plan';
import { EVEN_GEAR, gearedGrade, ride, RideLine, shiftGear, type Road } from './ride';
import { drivesLeft, RoadsAhead } from './roads-ahead';
import { HeartRate, Trainer, type Link } from './sensors';
import { Traffic, type Rider } from './traffic';
import { isLimit, planOf, readChoice, type Choice, type Effort, type Plan } from './workouts';

/** What the ride asks of the rider: nothing, a workout, or to keep up with the last ride here. */
export type Mode = 'free' | 'workout' | 'again';
/** The figures of the panel. `metres` is the place on the route, `lead` how far the last ride is ahead. */
export interface Now {
    watts: number; cadence?: number; bpm?: number; speed: number; grade: number; surface: Surface;
    metres: number; seconds: number; distance: number; climbed: number; lead?: number;
    mean: { watts: number; cadence?: number; bpm?: number };
}
/** Where the rider is in the workout, in seconds of the part `part`; what each round was; how the rider kept to the one ahead; and what a test measured. */
export interface Training { plan: Plan; part: number; done: number; left: number; over: boolean; on: boolean; rounds: readonly Round[]; gap?: number; tally?: Readonly<Leader['tally']>; threshold?: number }
/** What comes next on the road: the top of the climb that the rider is on, the next climb, or the end of the route. */
export interface Ahead { kind: 'top' | 'climb' | 'end'; metres: number; up: number }

const MASS = 'obc-ride-mass', WORKOUT = 'obc-ride-workout';
/** The time constants in seconds: the turn of the head, the return of a look to the side, and the shown watts. */
const TURN_S = 0.35, LOOK_BACK_S = 4, SHOW_S = 1;
/** A look to the side stays this long after the last drag. */
const LOOK_MS = 60_000;
/** The eye looks a little down on the road, in degrees. */
const DOWN = 4;
/** A sensor that says nothing for this long measures nothing: a rider who does not pedal, a watch that is off. */
const SILENT_MS = 3000, HEART_SILENT_MS = 10_000;
/** The panel changes twice a second: a figure that flickers cannot be read from the saddle, and each change costs power. */
const SHOW_MS = 500;
const KEEP_MS = 60_000;
/** The end of a ride waits this long for its picture. */
const PICTURE_MS = 3000;
/** A shorter ride is not kept, in seconds. */
const SHORTEST_S = 20;
/** The automatic gears keep the cadence between these, and shift when it is outside for SHIFT_S. */
const SLOW_RPM = 72, FAST_RPM = 96, SHIFT_S = 2;
/** The length of a rider with the bike, from the rear wheel. */
const LEADER_M = 1.8;
/** A place farther away than this loads a new view, in metres. */
const FAR_M = 150;
/**
 * A ride draws for an hour or more, often on a battery, and the rider sits far from the screen: half the frames of the
 * planner's view and fewer pixels are enough. A computer that misses the share MISSED of the frames twice in a row takes
 * the next size, and after the last one fewer frames. A display at 50 Hz draws 25 a second and misses none.
 */
const RATE = 30, SIZES = [2.3e6, 1.5e6, 1e6, 0.7e6], LAST_RATE = 20, MISSED = 0.2, WATCH_MS = 4000;
/** The ring of the last ride on the road, and a part of a workout by its effort: `--zone-1` to `--zone-5` of tokens.css, in the light of the day. */
const GHOST = '#ffffff', PAINT: Record<Effort, string> = { rest: '#b8b5a6', easy: '#6790b4', steady: '#6a9c62', hard: '#bd8b0e', out: '#bf4a34' };
/** On the way, the parts of this many metres ahead are laid out every LAY_MS, and the first two of them are painted, from a little behind the rider. */
const LAID_M = 4000, LAY_MS = 2000, PAINTED = 2, BACK_M = 20;
/** The paint is made again when an end is off by this many metres, or by this share of the way to it, and when it reaches so far back. */
const OFF_M = 4, OFF = 0.08, TRAIL_M = 120;

const FIRST: Choice = { id: 'eights', minutes: 45, leader: true, own: {} };

const turn = (to: number, from: number) => ((to - from + 540) % 360 + 360) % 360 - 180;
/** The time of the frame, which is even where the time of the call is not. */
const clock = () => Number(document.timeline.currentTime);

export class RideSession {
    readonly route: RideLine;
    now = $state.raw<Now>({ watts: 0, speed: 0, grade: 0, surface: 'Unknown', metres: 0, seconds: 0, distance: 0, climbed: 0, mean: { watts: 0 } });
    state = $state<'ready' | 'riding' | 'standing' | 'ended'>('ready');
    gear = $state(EVEN_GEAR);
    /** The gears shift by themselves. */
    auto = $state(false);
    mode = $state<Mode>('free');
    choice = $state.raw(readChoice(localStorage.getItem(WORKOUT)) ?? FIRST);
    /** The parts of the workout on the road that are no rest: before the ride all of them, then the next ones. `whole` is where and when the workout ends, as it looks before the ride. */
    stretches = $state.raw<Stretch[]>([]);
    whole = $state.raw<{ end: number; seconds: number }>();
    training = $state.raw<Training>();
    /** The sensors that are on their way. */
    readonly connecting = $state({ trainer: false, heart: false });
    trainer = $state.raw<Trainer>();
    trainerLink = $state<Link>();
    heart = $state.raw<HeartRate>();
    heartLink = $state<Link>();
    /** The watts of a ride with no trainer, or null. */
    pretend = $state<number | null>(null);
    mass = $state(Number(localStorage.getItem(MASS)) || 85);
    /** The ride that has ended, once it is stored, or why it is not. */
    kept = $state.raw<RideRecord | 'short' | 'failed'>();
    /** Where on the route the ride begins, in metres. */
    from = $state(0);

    private readonly key: string;
    private readonly roads?: RoadsAhead;
    private readonly traffic?: Traffic;
    private readonly company = new Company();
    private readonly climbs: { from: number; to: number }[];
    private readonly before: { rate: number; pixels: number; onView?: (view: View) => void };
    private metres = 0;
    private speed = 0;
    private ghost?: Ghost;
    private intervals?: Intervals;
    private leader?: Leader;
    private painted: { key: string; from: number; ends: readonly number[] } = { key: '', from: 0, ends: [] };
    private samples: FitSample[] = [];
    private seconds = 0;
    private climbed = 0;
    private watts = 0;
    /** The sums of the mean figures: watts, turns and beats each times their seconds, and the seconds that had them. */
    private readonly sums = { joules: 0, turns: 0, turned: 0, beats: 0, beaten: 0 };
    /** Seconds that the cadence is too high, or below 0 too low. */
    private strain = 0;
    private shifted = false;
    private reading = { watts: 0, cadence: undefined as number | undefined, at: -Infinity };
    /** The heart rate, and 0 once the sensor has said nothing for HEART_SILENT_MS. */
    private beat = 0;
    private silence?: ReturnType<typeof setTimeout>;
    /** Each frame that the engine draws moves the ride on, and the ride asks for the next one. */
    private running = false;
    private held = false;
    private stepped = 0;
    private shownAt = -Infinity;
    private laidAt = -Infinity;
    private keptAt = performance.now();
    private heading = 0;
    private pitch = 0;
    /** What the rider looks to the side: the engine's own drag moves the view between two frames. */
    private look = { side: 0, tilt: 0, at: -Infinity };
    private set?: View;
    private watch = { frames: 0, since: 0, size: 0, slow: false };
    private lock?: WakeLockSentinel;
    /** A ride that has ended can go on; one that is destroyed takes nothing that comes late. */
    private destroyed = false;

    /** Runs with each frame of the ride, for what has to move with the picture: `watts` are the shown ones. */
    onFrame?: (training: Training, watts: number) => void;

    /** `onFar` runs when the rider goes to a place that has to load first. */
    constructor(private readonly engine: TrailView, readonly plan: RidePlan, private readonly onFar: () => void) {
        this.route = new RideLine(plan.line, plan.profile, plan.surfaces, plan.bike);
        this.key = routeKey(plan.line, this.route.length);
        const along = cumulative(plan.line).map(km => km * 1000);
        this.climbs = climbs(along, plan.profile.map(({ height }) => height && Math.round(height))).map(({ from, to }) => ({ from: along[from], to: along[to] }));
        this.before = { rate: engine.pacer.rate, pixels: engine.outputPixels, onView: engine.onView };
        engine.pacer.rate = Math.min(RATE, engine.pacer.rate);
        engine.outputPixels = Math.min(SIZES[0], engine.outputPixels);
        engine.onView = view => {
            this.before.onView?.(view);
            this.drawn();
        };
        // The frames follow one another anyway, so the water may run. At 0 it stands still.
        engine.waterClock = 1;
        if (engine.features) {
            this.traffic = new Traffic(CARS, drivesLeft(plan.line[0]));
            engine.setGuest(this.company);
            this.roads = new RoadsAhead(engine.features, this.route, streets => {
                this.traffic?.onStreets(streets, this.rider());
                this.paint(true);
                if (this.running) return;
                this.drive(0);
                this.turnEye(clock(), 0);
            });
        }
        engine.showPins([...plan.pins ?? []]);
        this.place(this.left ?? 0);
        this.wakeScreen();
        document.addEventListener('visibilitychange', this.wakeScreen);
    }

    /** The rider is on the way, or rests on it. */
    get on(): boolean {
        return this.state === 'riding' || this.state === 'standing';
    }

    /** Where the last ride on this route stopped on the way. */
    get left(): number | undefined {
        return stopped(this.plan.earlier[0], this.route.length);
    }

    /** The last ride that is long enough to ride against. */
    get last(): RideRecord | undefined {
        return this.plan.earlier.find(({ indoor }) => indoor!.to > indoor!.from + FAR_M);
    }

    /** The last ride that went on from where this one begins. */
    get rival(): RideRecord | undefined {
        return this.plan.earlier.find(({ indoor }) => indoor!.from <= this.from + 1 && indoor!.to > this.from + FAR_M);
    }

    /** A rider can ride ahead: the engine knows the road. */
    get leads(): boolean {
        return !!this.traffic;
    }

    /** The workout that the rider has chosen, or is on. */
    get workout(): Plan {
        return this.training?.plan ?? planOf(this.choice, settings.ftp?.value);
    }

    get ahead(): Ahead {
        const { route, now: { metres } } = this, next = this.climbs.find(climb => climb.to > metres);
        const rise = (from: number, to: number) => Math.max(0, route.shownHeight(to) - route.shownHeight(from));
        if (!next) return { kind: 'end', metres: route.length - metres, up: 0 };
        return next.from <= metres ? { kind: 'top', metres: next.to - metres, up: rise(metres, next.to) } : { kind: 'climb', metres: next.from - metres, up: rise(next.from, next.to) };
    }

    /** Puts the rider on the route before the ride begins. */
    place(metres: number): void {
        const { engine: { view }, route } = this;
        this.metres = this.from = Math.max(0, Math.min(route.length - 1, metres));
        const [lon, lat] = route.at(this.metres);
        this.roads?.follow(this.metres);
        this.heading = route.heading(this.metres);
        this.pitch = this.slope() - DOWN;
        this.set = undefined;
        this.look = { side: 0, tilt: 0, at: -Infinity };
        this.show();
        this.choose(this.mode);
        this.turnEye(0, 0);
        this.traffic?.restart(this.rider());
        this.drive(0);
        if (Math.hypot((lon - view.lon) * Math.cos(lat * Math.PI / 180), lat - view.lat) * 111_195 > FAR_M) this.onFar();
    }

    choose(mode: Mode): void {
        this.mode = mode;
        // Against a ride that did not come by here, the rider begins where that ride began.
        if (mode === 'again' && !this.rival && this.last) return this.place(this.last.indoor!.from);
        const { engine, rival } = this;
        const plan = mode === 'workout' ? planOf(this.choice, settings.ftp?.value) : undefined;
        this.intervals = plan && (settings.ftp || plan.test) ? new Intervals(plan, this.from) : undefined;
        this.leader = this.traffic && this.intervals && this.choice.leader ? new Leader() : undefined;
        this.lay();
        this.paint();
        this.drive(0);
        engine.showMarker(null);
        this.ghost = undefined;
        if (mode === 'again' && rival) void Ghost.of(rival).then(ghost => {
            if (this.mode !== 'again' || rival !== this.rival || !ghost?.covers(this.from)) return;
            this.ghost = ghost;
            this.show();
        });
    }

    /** Before the ride, takes another workout, or changes this one. */
    train(change: Partial<Choice>): void {
        this.choice = { ...this.choice, ...change };
        localStorage.setItem(WORKOUT, JSON.stringify(this.choice));
        this.choose('workout');
    }

    /** Ends the round or the easy part that the rider is in. */
    skip(): void {
        this.intervals?.skip(this.metres);
        this.guide();
    }

    private trained(): Training | undefined {
        const { intervals, leader } = this;
        if (!intervals) return undefined;
        const { plan, part, done, left, over, on, rounds } = intervals;
        return { plan, part, done, left, over, on, rounds, gap: leader?.gap, tally: leader?.tally };
    }

    /** Finds where the parts of the workout lie on the road for a rider who goes on from here. */
    private lay(): void {
        const { intervals, route, metres, speed, mass, state } = this;
        this.training = this.trained();
        if (!intervals) return void ([this.stretches, this.whole] = [[], undefined]);
        const { stretches, end, seconds } = intervals.ahead(route, metres, speed, mass, state === 'ready' ? Infinity : LAID_M);
        this.stretches = stretches;
        if (state === 'ready') this.whole = { end, seconds };
    }

    /** Lays out the next parts again as the ride goes on. */
    private guide(): void {
        if (!this.intervals || !this.on) return;
        this.laidAt = clock();
        this.lay();
        this.paint();
    }

    /** The parts are painted on the rider's side of the road. An easy ride has nothing to paint. `again`: the road moved. */
    private paint(again = false): void {
        const { engine, route, metres, painted, intervals } = this, next = this.stretches.filter(({ effort }) => !intervals || !isLimit(intervals.plan, { effort })).slice(0, PAINTED);
        const key = next.map(({ part, effort }) => `${part} ${effort}`).join(), ends = next.flatMap(({ from, to }) => [Math.max(from, metres), to]);
        const off = ends.some((at, i) => at > metres && Math.abs(at - painted.ends[i]) > Math.max(OFF_M, OFF * (at - metres)));
        if (!again && key === painted.key && !off && !(next.length && metres - painted.from > TRAIL_M)) return;
        const from = metres - BACK_M, lines = next.map(stretch => ({ line: route.slice(Math.min(Math.max(stretch.from, from), stretch.to), stretch.to), colour: PAINT[stretch.effort] }));
        this.painted = { key, from, ends };
        engine.showRoutes(lines.map(({ line, colour }) => ({ line, colours: line.slice(1).map(() => colour) })));
    }

    weigh(mass: number): void {
        this.mass = Math.max(40, Math.min(200, mass || 85));
        localStorage.setItem(MASS, String(this.mass));
        this.choose(this.mode);
    }

    /** Needs a click: the browser opens its picker. One try at a time for each sensor: two can pick the same device, and the
     * one that closes ends the connection of the other. */
    async connect(sensor: 'trainer' | 'heart'): Promise<void> {
        if (this.connecting[sensor]) return;
        this.connecting[sensor] = true;
        try {
            await (sensor === 'trainer' ? this.connectTrainer() : this.connectHeart());
        } finally {
            this.connecting[sensor] = false;
        }
    }

    private async connectTrainer(): Promise<void> {
        this.trainer?.close();
        const trainer = await Trainer.connect(({ watts, cadence }) => {
            if (this.destroyed) return;
            this.reading = { watts: Math.max(0, watts ?? this.reading.watts), cadence: cadence ?? this.reading.cadence, at: performance.now() };
            if (this.reading.watts > 0) this.wake();
        }, link => { if (!this.destroyed) this.trainerLink = link; });
        if (this.destroyed) return trainer?.close();
        this.trainer = trainer;
        if (trainer) this.pretend = null;
    }

    private async connectHeart(): Promise<void> {
        this.heart?.close();
        const heart = await HeartRate.connect(bpm => this.feel(bpm), link => { if (!this.destroyed) this.heartLink = link; });
        if (this.destroyed) return heart?.close();
        this.heart = heart;
    }

    /** Takes a heartbeat. Without a frame, as while the rider stands, the panel shows it here, and its end too. */
    private feel(bpm: number): void {
        clearTimeout(this.silence);
        if (this.destroyed) return;
        this.beat = bpm;
        if (bpm) this.silence = setTimeout(() => this.feel(0), HEART_SILENT_MS);
        if (!this.running) this.show();
    }

    /** Rides with this power and no trainer. */
    pretendWatts(watts: number): void {
        this.pretend = Math.max(0, Math.min(600, watts));
        this.wake();
    }

    shift(by: number): void {
        this.gear = shiftGear(this.gear, by, this.road(), this.speed, this.mass);
        this.strain = 0;
        this.shifted = true;
        this.push();
    }

    /** While the view loads, nobody rides. */
    hold(on: boolean): void {
        this.held = on;
        if (on) this.running = false;
        else if (this.pretend || this.pedalling && this.reading.watts > 0) this.wake();
    }

    /** Ends the ride and keeps it. The sensors stay until `destroy`. */
    async end(): Promise<void> {
        this.state = 'ended';
        this.running = false;
        this.speed = this.watts = 0;
        this.trainer?.setGrade(0, true);
        this.lay();
        if (this.training) this.training = { ...this.training, threshold: this.intervals?.threshold };
        this.show();
        const kept = await this.keep().catch((error: unknown) => {
            console.error('Ride:', error);
            return 'failed' as const;
        }) ?? 'short';
        // The pages that show the ride next need its picture. A view that draws nothing, as in a hidden tab, gives none.
        if (typeof kept === 'object') await Promise.race([this.photograph(kept).catch(() => {}), new Promise(resolve => setTimeout(resolve, PICTURE_MS))]);
        this.kept = kept;
    }

    /** The view at the end of a ride is its picture. */
    private async photograph(ride: RideRecord): Promise<void> {
        const place = this.route.at(this.metres), { colour } = await this.engine.capture();
        await keepPicture(ride, colour, place);
    }

    /** Rides on after an end. */
    goOn(): void {
        this.state = 'standing';
        this.kept = undefined;
        if (this.pretend) this.wake();
    }

    destroy(): void {
        const { engine, before } = this;
        if (this.state !== 'ended') this.keep().catch(() => {});
        this.state = 'ended';
        this.running = false;
        this.destroyed = true;
        clearTimeout(this.silence);
        document.removeEventListener('visibilitychange', this.wakeScreen);
        void this.lock?.release();
        this.trainer?.close();
        this.heart?.close();
        this.roads?.close();
        engine.setGuest(undefined);
        engine.waterClock = 0;
        engine.road = undefined;
        engine.showMarker(null);
        engine.onView = before.onView;
        engine.pacer.rate = before.rate;
        engine.outputPixels = before.pixels;
    }

    private get pedalling(): boolean {
        return performance.now() - this.reading.at < SILENT_MS;
    }

    private road(): Road {
        return this.route.road(this.metres);
    }

    /** Degrees. */
    private slope(): number {
        return Math.atan(this.route.grade(this.metres) / 100) * 180 / Math.PI;
    }

    private wake(): void {
        if (this.running || this.held || this.state === 'ended') return;
        this.running = true;
        this.stepped = clock();
        this.watch = { ...this.watch, frames: 0, since: this.stepped };
        this.turnEye(this.stepped, 0);
    }

    private rider(): Rider {
        const { engine, metres, route, speed } = this, [x, y] = worldPixel(route.lane(metres), UNITS), way = (degrees: number): [number, number] => [Math.sin(degrees * Math.PI / 180), Math.cos(degrees * Math.PI / 180)];
        return { x, y, speed, front: this.leader && this.leader.gap + LEADER_M, way: way(route.heading(metres)), view: way(engine.view.heading) };
    }

    /** Moves the cars and the rider ahead on by `dt` seconds. */
    private drive(dt: number): void {
        const { company, intervals, leader, metres, route, speed, mass, traffic, watts } = this;
        if (!traffic) return;
        const rider = this.rider();
        if (dt) traffic.step(dt, rider);
        if (dt && leader && intervals) leader.step(dt, intervals, { speed, watts, road: this.road(), mass, limit: route.limit(metres) || 1 });
        company.place(traffic.cars, rider.x, rider.y, leader, route, metres);
    }

    private push(): void {
        this.trainer?.setGrade(gearedGrade(this.road(), this.gear, this.speed, this.mass), this.shifted);
        this.shifted = false;
    }

    /** The engine has drawn a frame. A rider who stands costs nothing: the next watts wake the ride. */
    private drawn(): void {
        if (this.running) this.step(clock());
        else if (this.state !== 'ended') this.stay();
    }

    private step(now: number): void {
        const dt = Math.min(0.1, Math.max(0, (now - this.stepped) / 1000)), { pedalling, route } = this, height = route.height(this.metres);
        this.stepped = now;
        const watts = this.trainer ? (pedalling ? this.reading.watts : 0) : this.pretend ?? 0, cadence = this.trainer && pedalling ? this.reading.cadence : undefined;
        const done = this.metres >= route.length - 1;
        this.push();
        this.speed = done ? 0 : Math.min(ride(this.speed, watts, this.road(), this.mass, dt), route.limit(this.metres) || 1);
        this.metres = Math.min(this.metres + this.speed * dt, route.length - 1);
        this.watts += (watts - this.watts) * (1 - Math.exp(-dt / SHOW_S));
        const moves = this.speed > 0.3;
        if (moves) {
            const { sums, beat } = this, after = route.height(this.metres);
            this.state = 'riding';
            this.seconds += dt;
            if (height !== undefined && after !== undefined) this.climbed += Math.max(0, after - height);
            sums.joules += watts * dt;
            this.intervals?.step(dt, watts, this.metres);
            this.intervals?.judge(this.watts);
            if (cadence) [sums.turns, sums.turned] = [sums.turns + cadence * dt, sums.turned + dt];
            if (beat) [sums.beats, sums.beaten] = [sums.beats + beat * dt, sums.beaten + dt];
            this.record(watts, cadence);
        } else if (this.state === 'riding') {
            this.state = 'standing';
            this.intervals?.stop(this.metres);
        }
        if (this.auto && cadence) this.balance(cadence, dt);
        this.engine.waterClock += dt;
        this.drive(dt);
        const turning = this.turnEye(now, dt);
        this.count(now);
        if (now - this.shownAt >= SHOW_MS) {
            this.show();
            this.training = this.trained();
        }
        if (now - this.laidAt >= LAY_MS) this.guide();
        if (this.onFrame && this.intervals) this.onFrame(this.trained()!, this.watts);
        if (now - this.keptAt > KEEP_MS && this.samples.length) {
            this.keptAt = now;
            this.keep().catch(() => {});
        }
        // The end of the route ends the ride, also of a rider who still pedals.
        if (done && this.seconds) return void this.end();
        if (moves || watts > 0 || turning || this.watts > 1) return;
        this.running = false;
        this.watts = this.speed = 0;
        this.show();
    }

    /** Sets the next view on the road. False when the eye has come to rest. */
    private turnEye(now: number, dt: number): boolean {
        const { engine, look, route } = this;
        this.take(now);
        const back = this.speed > 0.5 && now - look.at > LOOK_MS ? Math.exp(-dt / LOOK_BACK_S) : 1, ease = 1 - Math.exp(-dt / TURN_S);
        look.side *= back;
        look.tilt *= back;
        const across = turn(route.heading(this.metres), this.heading), up = this.slope() - DOWN - this.pitch;
        this.heading += across * ease;
        this.pitch += up * ease;
        this.roads?.follow(this.metres);
        const [lon, lat] = route.lane(this.metres);
        engine.road = route.ground(this.metres);
        engine.view = { ...engine.view, lon, lat, heading: this.heading + look.side, pitch: Math.max(-89, Math.min(89, this.pitch + look.tilt)), mode: 'walk', height: WALK_EYE };
        this.set = engine.view;
        if (this.ghost) engine.showMarker(route.lane(this.ghost.at(this.from, this.seconds)), GHOST);
        return Math.abs(across) + Math.abs(up) > 0.02;
    }

    /** Takes the drag of the rider since the last view that the ride set. */
    private take(now: number): void {
        const { engine: { view }, set, look } = this;
        // Two fingers fly the eye and tip the view with it: that is no look to the side.
        if (!set || view.mode === 'fly') return;
        const across = turn(view.heading, set.heading), up = view.pitch - set.pitch;
        // Less than this is the roundoff of the view.
        if (Math.abs(across) + Math.abs(up) < 1e-3) return;
        look.side += across;
        look.tilt += up;
        look.at = now;
    }

    /** A rider who stands may look around, and stays on the road. */
    private stay(): void {
        const { engine, set } = this, { view } = engine, { heading, pitch } = set && view.mode === 'fly' ? set : view;
        this.take(clock());
        this.set = view;
        if (!set || Math.abs(view.lon - set.lon) + Math.abs(view.lat - set.lat) < 1e-7 && view.mode === 'walk' && view.height === set.height) return;
        engine.view = { ...view, lon: set.lon, lat: set.lat, heading, pitch, mode: 'walk', height: set.height };
        this.set = engine.view;
    }

    private balance(cadence: number, dt: number): void {
        const off = cadence < SLOW_RPM ? -1 : cadence > FAST_RPM ? 1 : 0;
        this.strain = this.strain * off > 0 ? this.strain + off * dt : off * dt;
        if (Math.abs(this.strain) > SHIFT_S) this.shift(off);
    }

    /** Takes a smaller picture when the computer misses frames. A hidden page draws none, which says nothing. */
    private count(now: number): void {
        const { watch, engine } = this;
        watch.frames++;
        if (now - watch.since < WATCH_MS) return;
        const rate = watch.frames / (now - watch.since) * 1000, slow = !document.hidden && rate > 3 && rate < engine.pacer.rate * (1 - MISSED);
        const again = slow && watch.slow, smaller = again && watch.size + 1 < SIZES.length;
        this.watch = { frames: 0, since: now, size: watch.size + (smaller ? 1 : 0), slow: slow && !smaller };
        if (again && !smaller) engine.pacer.rate = Math.min(engine.pacer.rate, LAST_RATE);
        if (smaller) engine.outputPixels = Math.min(engine.outputPixels, SIZES[this.watch.size]);
    }

    /** Shows the figures. A heartbeat does so too while the rider stands, so it must ask the engine for no frame. */
    private show(): void {
        const at = performance.now(), { route, metres, seconds, sums, pedalling } = this;
        this.shownAt = at;
        this.now = {
            watts: Math.round(this.watts), cadence: this.trainer ? Math.round((pedalling ? this.reading.cadence : 0) ?? 0) : undefined,
            bpm: this.beat || undefined, speed: this.speed, grade: route.grade(metres), surface: route.surface(metres),
            metres, seconds, distance: metres - this.from, climbed: this.climbed, lead: this.ghost && this.ghost.at(this.from, seconds) - metres,
            mean: { watts: seconds ? sums.joules / seconds : 0, cadence: sums.turned ? sums.turns / sums.turned : undefined, bpm: sums.beaten ? sums.beats / sums.beaten : undefined },
        };
    }

    /** Takes a point for each second of the shown clock: `Ghost` goes by their number. */
    private record(watts: number, cadence: number | undefined): void {
        if (this.samples.length > this.seconds) return;
        const last = this.samples.at(-1)?.timeS ?? 0, timeS = Math.max(last + 1, Math.floor(Date.now() / 1000)), [lon, lat] = this.route.at(this.metres), elevationM = this.route.height(this.metres);
        this.samples.push({
            // A gap in the time of day is a pause: the rider rested, or a tab in the background drew nothing. Two seconds are
            // none yet, since the two clocks do not tick together.
            timeS, lat: Math.round(lat * 1e6), lon: Math.round(lon * 1e6), segmentStart: timeS > last + 2, speedMps: this.speed, powerW: Math.round(watts),
            ...elevationM !== undefined && { elevationM }, ...cadence !== undefined && { cadenceRpm: Math.round(cadence) }, ...!!this.beat && { hrBpm: this.beat },
        });
    }

    /** Stores the ride as it is so far. Undefined when it is too short. */
    private async keep(): Promise<RideRecord | undefined> {
        const samples = [...this.samples], { bike, name } = this.plan, to = this.metres;
        if (this.seconds < SHORTEST_S || samples.length < 2) return undefined;
        await initCore();
        const start = samples[0].timeS, record: RideRecord = {
            key: rideKeyAt(start), name, source: 'file', format: 'fit', summary: rideSummary(samples, bike),
            maxHr: settings.maxHr?.value ?? null, ftp: settings.ftp?.value ?? null, indoor: { route: this.key, from: this.from, to },
        };
        await indoor.keepRide(record, new Blob([writeFitRide({ sport: 'indoor', samples }) as Uint8Array<ArrayBuffer>]));
        return record;
    }

    /** Nobody touches the computer on a ride, so the display would sleep. */
    private readonly wakeScreen = (): void => {
        if (document.visibilityState === 'visible') navigator.wakeLock?.request('screen').then(next => {
            if (this.destroyed) return next.release();
            this.lock = next;
        }).catch(() => {});
    };
}
