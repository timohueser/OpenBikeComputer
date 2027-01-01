/**
 * A few cars on the streets about the rider. They keep to their side and to the speed of the road, wait behind the rider
 * until there is room to pass, and never hold the rider up. The ride steps them with its own clock, so they stand still
 * when the rider does.
 */
import { metresPerUnit } from '../frame/frame';
import { STREET_M, type Street } from './roads';

/** What the traffic takes of a car's model, in metres: `axle` is the way from its middle to each axle. `share`: how often it comes. */
export interface Kind { length: number; width: number; axle: number; share: number }
/** The rider: a place in world units, metres a second, the metres to the front of a rider ahead of them, and the directions that they ride and look in, as east and north. */
export interface Rider { x: number; y: number; speed: number; front?: number; way: [number, number]; view: [number, number] }

export interface Car {
    readonly street: Street;
    /** An index of the kinds, and a number from 0 to 1 that picks the paint. */
    readonly kind: number;
    readonly paint: number;
    /** The driver's speed as a share of the road's. */
    readonly pace: number;
    /** Metres along the street, metres to the right of its middle, and metres a second along and to the right. */
    at: number;
    aside: number;
    speed: number;
    drift: number;
    /** Whether it is on its way past the rider, and whether the two have met. */
    passing: boolean;
    met: boolean;
    /** Its middle in world units. */
    x: number;
    y: number;
}

/** The cars on their way to the rider where the road is as busy as a main road, and the most of all. */
const CARS = 4, MOST = 12;
/** Cars live up to this far from the rider in metres. They come from FAR_M on, or from BACK_M on behind the rider's view, and end PAST_M behind the rider. */
const REACH_M = 1200, FAR_M = 650, BACK_M = 130, BACK_FAR_M = 350, PAST_M = 250;
/** The first cars stand at least this far from the rider, and two cars have this much between them when one comes. */
const FIRST_M = 150, APART_M = 70;
/** A car comes at most this often, in seconds. */
const NEXT_S = 0.8;
/** The intelligent driver model: the pull and the braking in m/s², and the gap to a car ahead in metres and in seconds. */
const PULL = 1.8, BRAKE = 2.5, GAP_M = 3, GAP_S = 1.3, HARDEST = 7;
/** The room to the rider's side of a car that passes, half a rider's width and length, and the gap of one that waits, in metres. */
const PASS_M = 1.5, RIDER_HALF_M = 0.4, RIDER_LONG_M = 0.9, WAIT_M = 5;
/** A car moves over from this many seconds behind the rider, at most this fast in m/s, and passes at least this much faster than the rider. */
const OVER_S = 4, OVER_MS = 1.3, FASTER = 1.5;
/** An oncoming car stays this far from a car that passes. */
const FREE_M = 25;
/** A car this near ahead of the rider drives faster than the rider, wherever the road is slow. */
const LEAD_M = 40;
/** Another car or the rider is on a street where they are this near to its middle, in metres. */
const NEAR_M = 9;

/** Where a point lies on a street between `from` and `to` metres along it: metres along it, and to the right of its middle. */
export function seek({ xy }: Street, from: number, to: number, x: number, y: number): { at: number; side: number } | undefined {
    const unit = metresPerUnit(y), n = xy.length / 2, end = Math.min(n - 1, Math.ceil(to / STREET_M));
    let best = -1, least = (NEAR_M / unit) ** 2;
    for (let i = Math.max(0, Math.floor(from / STREET_M)); i <= end; i++) {
        const dx = xy[2 * i] - x, dy = xy[2 * i + 1] - y, d = dx * dx + dy * dy;
        if (d < least) [least, best] = [d, i];
    }
    if (best < 0) return undefined;
    const [ex, ey] = direction(xy, best), dx = x - xy[2 * best], dy = y - xy[2 * best + 1];
    return { at: best * STREET_M + (dx * ex + dy * ey) * unit, side: (dy * ex - dx * ey) * unit };
}

/** The unit direction of a street at its point `i`, with y south. */
function direction(xy: Float64Array, i: number): [number, number] {
    const a = Math.max(0, i - 1), b = Math.min(xy.length / 2 - 1, i + 1), dx = xy[2 * b] - xy[2 * a], dy = xy[2 * b + 1] - xy[2 * a + 1], long = Math.hypot(dx, dy) || 1;
    return [dx / long, dy / long];
}

/** The point `aside` metres to the right of the middle of a street, `at` metres along it: world units and metres above sea level. */
export function pointOn({ xy, z, bank }: Street, at: number, aside: number): [x: number, y: number, z: number] {
    const last = z.length - 1, k = Math.max(0, Math.min(last, at / STREET_M)), i = Math.min(last - 1, Math.floor(k)), t = k - i, mix = (a: number, b: number) => a + t * (b - a);
    const [ax, ay] = direction(xy, i), [bx, by] = direction(xy, i + 1), y = mix(xy[2 * i + 1], xy[2 * i + 3]), off = aside / metresPerUnit(y);
    return [mix(xy[2 * i], xy[2 * i + 2]) - mix(ay, by) * off, y + mix(ax, bx) * off, mix(z[i], z[i + 1]) + mix(bank[i], bank[i + 1]) * aside];
}

const valueAt = (values: Float32Array, at: number) => values[Math.max(0, Math.min(values.length - 1, Math.round(at / STREET_M)))];

export class Traffic {
    cars: Car[] = [];
    private streets: readonly Street[] = [];
    private since = 0;
    /** Before the first step cars may come where the rider sees them. */
    private fresh = true;

    /** `left`: the cars keep to the left. `random` gives numbers from 0 to 1. */
    constructor(private readonly kinds: readonly Kind[], private readonly left: boolean, private readonly random: () => number = Math.random) {}

    /** The streets about the rider from now on. The cars on the ones before go on. */
    onStreets(streets: readonly Street[], rider: Rider): void {
        this.streets = streets;
        if (this.fresh) for (let tries = 0; tries < 60 && this.wanted; tries++) this.come(rider, true);
    }

    /** Begins again about a rider at another place. */
    restart(rider: Rider): void {
        this.cars = [];
        this.fresh = true;
        this.onStreets(this.streets, rider);
    }

    step(dt: number, rider: Rider): void {
        const unit = metresPerUnit(rider.y);
        this.fresh = false;
        for (const car of this.cars) this.drive(car, dt, rider);
        this.cars = this.cars.filter(({ street, at, x, y, speed }) => {
            const east = (x - rider.x) * unit, north = (rider.y - y) * unit, far = Math.hypot(east, north), [dx, dy] = direction(street.xy, Math.min(street.z.length - 1, Math.round(at / STREET_M)));
            const ahead = east * rider.way[0] + north * rider.way[1], leaves = speed * (dx * rider.way[0] - dy * rider.way[1]) < rider.speed;
            return at < (street.z.length - 2) * STREET_M && far < REACH_M * 1.1 && !(ahead < 0 && far > PAST_M && leaves);
        });
        this.since += dt;
        if (this.since > NEXT_S && this.wanted) {
            this.since = 0;
            this.come(rider, false);
        }
    }

    private get wanted(): boolean {
        return this.cars.length < MOST && this.cars.filter(({ met }) => !met).length < Math.round(CARS * Math.max(0, ...this.streets.map(({ busy }) => busy)));
    }

    /** Tries one place for a new car, where the rider does not see it come. */
    private come(rider: Rider, first: boolean): void {
        const { random, streets, kinds, left } = this, street = streets[Math.floor(random() * streets.length)];
        if (!street || random() > street.busy) return;
        const at = (0.02 + 0.9 * random()) * street.z.length * STREET_M, half = valueAt(street.half, at), aside = (left ? -half : half) / 2, [x, y] = pointOn(street, at, aside);
        const unit = metresPerUnit(rider.y), east = (x - rider.x) * unit, north = (rider.y - y) * unit, far = Math.hypot(east, north);
        const seen = (east * rider.view[0] + north * rider.view[1]) / (far || 1) > 0.3, here = seek(street, 0, Infinity, rider.x, rider.y);
        if (far > REACH_M || (first ? far < FIRST_M : seen ? far < FAR_M : far < BACK_M || far > BACK_FAR_M)) return;
        // A car that goes away from the rider is only a dot in the distance: most come toward them.
        const met = !here || here.at < at;
        if (met && random() > 0.25) return;
        if (this.cars.some(car => Math.hypot(car.x - x, car.y - y) * unit < APART_M)) return;
        let pick = random() * kinds.reduce((sum, { share }) => sum + share, 0), kind = 0;
        while (kind < kinds.length - 1 && (pick -= kinds[kind].share) > 0) kind++;
        const pace = 0.88 + 0.2 * random();
        this.cars.push({ street, kind, paint: random(), pace, at, aside, speed: valueAt(street.limit, at) * pace, drift: 0, passing: false, met, x, y });
    }

    private drive(car: Car, dt: number, rider: Rider): void {
        const { street } = car, { length, width } = this.kinds[car.kind], hand = this.left ? -1 : 1, half = valueAt(street.half, car.at);
        // Toward the car's own side of the road is positive from here on.
        const place = hand * car.aside, at = seek(street, car.at - LEAD_M, car.at + 200, rider.x, rider.y);
        /** What the driver has ahead: the gap to it in metres and its speed. */
        const blocks: [gap: number, speed: number][] = [];
        let aim = half / 2, want = valueAt(street.limit, car.at) * car.pace, least = 0;
        if (at) {
            const [dx, dy] = direction(street.xy, Math.min(street.z.length - 1, Math.max(0, Math.round(at.at / STREET_M)))), same = dx * rider.way[0] - dy * rider.way[1] > 0.3;
            // The cars pass two riders as one.
            const front = rider.front ?? 0, gap = at.at - car.at - length / 2 - RIDER_LONG_M, past = car.at - at.at > length / 2 + RIDER_LONG_M + front + 3, side = hand * at.side, ahead = Math.min(...[0, 20, 40].map(m => valueAt(street.limit, at.at + m))) * car.pace;
            car.met ||= at.at < car.at;
            if (past) car.passing = false;
            else if (same) {
                car.passing ||= gap < Math.max(10, OVER_S * (want - rider.speed)) && ahead > rider.speed + FASTER && this.free(car, gap + front + length + 15, Math.max(FASTER, ahead - rider.speed), ahead);
                if (car.passing) {
                    aim = Math.max(width / 2 + 0.15 - half, Math.min(aim, side - RIDER_HALF_M - PASS_M - width / 2));
                    least = rider.speed + FASTER;
                }
                // Behind the rider until it has moved over.
                if (gap > -length && place + width / 2 > side - RIDER_HALF_M - 0.6) blocks.push([gap - WAIT_M, rider.speed]);
            } else if (gap > 0 && Math.abs(side - place) < width / 2 + RIDER_HALF_M + 0.3) blocks.push([gap - front - WAIT_M, 0]);
            // Ahead of the rider, on the rider's way.
            if (same && (past || gap < -length && !car.passing)) least = 1.15 * rider.speed + 1;
        }
        for (const other of this.cars) {
            if (other === car) continue;
            const found = seek(street, car.at, car.at + 160, other.x, other.y), size = this.kinds[other.kind];
            if (found && Math.abs(hand * found.side - place) <= (width + size.width) / 2 + 0.2) blocks.push([found.at - car.at - (length + size.length) / 2, other.speed * this.along(car, other)]);
        }
        want = Math.max(want, least);
        const pull = Math.min(this.pull(car.speed, want, Infinity, 0), ...blocks.map(([gap, speed]) => this.pull(car.speed, want, gap, speed)));
        car.speed = Math.max(0, car.speed + Math.max(-HARDEST, pull) * dt);
        // Out of the rider's way sooner than a calm driver would be.
        if (pull > -PULL) car.speed = Math.max(car.speed, Math.min(least, car.speed + 2 * PULL * dt));
        const over = Math.max(-1, Math.min(1, aim - place)) * OVER_MS * Math.min(1, car.speed / 4);
        car.drift += (hand * over - car.drift) * (1 - Math.exp(-dt / 0.35));
        car.aside += car.drift * dt;
        car.at += car.speed * dt;
        [car.x, car.y] = pointOn(street, car.at, car.aside);
    }

    /** The cosine between the ways of two cars. */
    private along(a: Car, b: Car): number {
        const [ax, ay] = direction(a.street.xy, Math.round(a.at / STREET_M)), [bx, by] = direction(b.street.xy, Math.round(b.at / STREET_M));
        return ax * bx + ay * by;
    }

    /** The pull of a driver at `speed` who wants `want`, `gap` metres behind something at speed `lead`. */
    private pull(speed: number, want: number, gap: number, lead: number): number {
        const need = GAP_M + Math.max(0, speed * GAP_S + speed * (speed - lead) / (2 * Math.sqrt(PULL * BRAKE)));
        return PULL * (1 - (speed / Math.max(want, 0.1)) ** 4 - (gap === Infinity ? 0 : (need / Math.max(gap, 0.3)) ** 2));
    }

    /** Whether no car comes toward `car` while it goes `more` metres farther than the rider, `faster` than them, at `speed`. */
    private free(car: Car, more: number, faster: number, speed: number): boolean {
        const seconds = more / faster;
        return !this.cars.some(other => {
            if (other === car || this.along(car, other) > 0) return false;
            const found = seek(car.street, car.at, car.at + 500, other.x, other.y);
            return found && found.at - car.at - (speed + other.speed) * seconds < FREE_M;
        });
    }
}
