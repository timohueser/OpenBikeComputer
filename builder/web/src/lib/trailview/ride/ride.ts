/** The physics of a ride along a route: how fast the watts move the rider, what the trainer pushes back, and where the eye is. */
import type { Bike } from '../../library/records';
import { cumulative, type Coordinate } from '../../planner/geo';
import { worldPixel } from '../../planner/layers/mercator';
import { profileHeightAt, type ProfileSample } from '../../planner/profile-data';
import type { Surface } from '../../planner/routing';
import { UNITS } from '../frame/space';

const G = 9.81, RAD = Math.PI / 180, DEGREE_M = 111_195;
/** Below this speed the push of the legs is that at this speed: watts over a speed of zero have no limit. A higher one
 * holds a rider with little power on a steep climb for ever. */
const PUSH_M_S = 0.3;
/** 70 km/h. */
const MAX_M_S = 19.5;
const STEP_S = 0.02;
/** What the turning wheels add to the mass that the legs speed up, in kg. */
const WHEELS_KG = 1.5;

/** The rolling resistance of the tyres on asphalt, and the drag area of the rider with the bike and its bags in m². The
 * mountain bike's area is measured (Bertucci 2013); the others are common values. */
const BIKES: Record<Bike, { crr: number; cda: number }> = {
    road: { crr: 0.004, cda: 0.32 }, gravel: { crr: 0.0055, cda: 0.35 }, touring: { crr: 0.006, cda: 0.42 },
    mtb: { crr: 0.0085, cda: 0.36 }, hiking: { crr: 0.006, cda: 0.42 },
};
/** What the ground adds to the rolling resistance. Fine and coarse gravel are measured against asphalt (Procedia
 * Engineering 147, 2016, p. 526), and Rough brings a mountain bike to the 0.022 measured off the road. Dirt is an estimate between them. */
const GROUND: Record<Surface, number> = { Paved: 0, Compacted: 0.0025, Gravel: 0.006, Dirt: 0.008, Rough: 0.0135, Unknown: 0.001 };
/** The side force of a bend that a rider takes, in m/s², and how hard the rider brakes for it. */
const LEAN = { firm: 3.5, loose: 2.2 }, BRAKE = 2.5;
const SLOWEST_BEND_M_S = 3.5;

/** The distance between the points of the ridden line, and how many on each side smooth a point. */
const SPACING_M = 2, SMOOTH = 4;
/** The eye looks at the point of the line this far ahead, which turns it into a bend early, as a rider does. */
const LOOK_M = 14;
/** The grade is that of the profile over this distance on each side, and the bend that of the line. */
const GRADE_M = 40, BEND_M = 6;

/** The road under the wheels: its grade in percent, its rolling resistance, and half of the air's density times the drag area, in kg/m. */
export interface Road { grade: number; crr: number; air: number }

/** The density of the air in kg/m³ at an altitude in metres: the standard atmosphere. */
export const airDensity = (altitude: number) => 1.225 * (1 - 2.2558e-5 * altitude) ** 4.2559;

/** The force of the road against the rider, as a grade in percent. Negative where the road pushes. */
const load = ({ grade, crr, air }: Road, speed: number, mass: number) => grade + 100 * (crr + air * speed * speed / (mass * G));

/** The speed in m/s after `dt` seconds at `watts` at the wheel, with `mass` in kg of rider, bike and bags. */
export function ride(speed: number, watts: number, road: Road, mass: number, dt: number): number {
    const slope = Math.atan(road.grade / 100), pull = mass * G * (Math.sin(slope) + road.crr * Math.cos(slope));
    for (let left = dt; left > 0; left -= STEP_S) {
        const push = watts / Math.max(speed, PUSH_M_S);
        speed += (push - pull - road.air * speed * speed) / (mass + WHEELS_KG) * Math.min(STEP_S, left);
        // A rider who stops pedalling on a climb stands: nobody rolls back.
        speed = Math.max(0, Math.min(MAX_M_S, speed));
    }
    return speed;
}

/** The speed that `watts` hold on `road`, in m/s. */
export function steadySpeed(watts: number, road: Road, mass: number): number {
    let low = PUSH_M_S, high = MAX_M_S;
    for (let i = 0; i < 20; i++) {
        const v = (low + high) / 2;
        if (load(road, v, mass) / 100 * mass * G * v < watts) low = v; else high = v;
    }
    return low;
}

/** The virtual gears, from 1. EVEN_GEAR leaves the gear of the bike as it is; each step changes the push on the pedals by GEAR_STEP. */
export const GEARS = 20, EVEN_GEAR = 12;
const GEAR_STEP = 1.12;
/** The steepest grade in percent that the trainer shows: that of the D100. */
export const MAX_GRADE = 6;
/** The rolling resistance and the air that the trainer adds to the grade by itself (`simulation` sends them). */
export const TRAINER_ROAD: Road = { grade: 0, crr: 0.005, air: 0.2 };

/**
 * The grade in percent that makes the trainer push back as the road does in a virtual gear. The force at the pedals
 * grows with the gear, so all of the road's load does; a road that pushes the rider has no load to shift.
 */
export function gearedGrade(road: Road, gear: number, speed: number, mass: number): number {
    const felt = load(road, speed, mass);
    return (felt > 0 ? felt * GEAR_STEP ** (gear - EVEN_GEAR) : felt) - load(TRAINER_ROAD, speed, mass);
}

/**
 * The gear after a press of `by`. Above the trainer's steepest grade several gears feel the same: a press for an easier
 * gear goes on to the first one that the rider feels.
 */
export function shiftGear(gear: number, by: number, road: Road, speed: number, mass: number): number {
    let next = gear + by;
    if (by < 0) while (next > 1 && gearedGrade(road, next, speed, mass) >= MAX_GRADE) next--;
    return Math.max(1, Math.min(GEARS, next));
}

/** A route as the eye rides it: evenly spaced points, with the corners of the drawn line rounded, and beside them the rider's side of the road. */
export class RideLine {
    /** Metres. */
    readonly length: number;
    private readonly points: Coordinate[] = [];
    private readonly surfaces: Surface[] = [];
    /** The speed in m/s that a rider lets the bike reach at each point: slow into a bend, and to a stop at the end. */
    private readonly limits: Float32Array;
    /** The way from each point to the rider's side of the road, in degrees, and the height of the road there: zero and NaN until `keepTo` says it, and where no road is. */
    private readonly side: Float32Array;
    private readonly heights: Float32Array;
    /** The samples of the profile that have a height. */
    private readonly known: readonly ProfileSample[];

    /** `surfaces` has the surface of each edge of `line`. */
    constructor(line: Coordinate[], private readonly profile: readonly ProfileSample[], surfaces?: readonly (Surface | null)[], private readonly bike: Bike = 'touring') {
        const along = cumulative(line);
        this.length = (along.at(-1) ?? 0) * 1000;
        this.known = profile.filter(({ height }) => height !== null);
        const count = Math.max(1, Math.ceil(this.length / SPACING_M)), even: Coordinate[] = [];
        for (let i = 0, edge = 1; i <= count; i++) {
            const km = i / count * this.length / 1000;
            while (edge < line.length - 1 && along[edge] < km) edge++;
            const from = line[edge - 1], to = line[edge], t = Math.max(0, Math.min(1, (km - along[edge - 1]) / (along[edge] - along[edge - 1] || 1)));
            even.push([from[0] + t * (to[0] - from[0]), from[1] + t * (to[1] - from[1])]);
            this.surfaces.push(surfaces?.[edge - 1] ?? 'Unknown');
        }
        this.points = even.map((_, i) => {
            // Fewer points near the ends, so that the line keeps its ends.
            const reach = Math.min(SMOOTH, i, even.length - 1 - i);
            let lon = 0, lat = 0, sum = 0;
            for (let j = -reach; j <= reach; j++) {
                const weight = reach + 1 - Math.abs(j);
                lon += weight * even[i + j][0];
                lat += weight * even[i + j][1];
                sum += weight;
            }
            return [lon / sum, lat / sum];
        });
        this.side = new Float32Array(2 * count + 2);
        this.heights = new Float32Array(count + 1).fill(NaN);
        this.limits = new Float32Array(count + 1);
        for (let i = count - 1; i >= 0; i--) {
            const turn = Math.abs(this.bend(i * this.step)), lean = this.surfaces[i] === 'Paved' || this.surfaces[i] === 'Unknown' ? LEAN.firm : LEAN.loose;
            const bend = turn ? Math.max(SLOWEST_BEND_M_S, Math.sqrt(lean / turn)) : MAX_M_S;
            this.limits[i] = Math.min(MAX_M_S, bend, Math.sqrt(this.limits[i + 1] ** 2 + 2 * BRAKE * this.step));
        }
    }

    private get step(): number {
        return this.length / (this.points.length - 1) || 1;
    }

    /** The number of the point nearest to a place. */
    index(metres: number): number {
        return Math.max(0, Math.min(this.points.length - 1, Math.round(metres / this.step)));
    }

    at(metres: number): Coordinate {
        const [i, t] = this.before(metres), a = this.points[i], b = this.points[i + 1];
        return [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
    }

    /** The point before a place, and the share of the way from it to the next one. */
    private before(metres: number): [i: number, t: number] {
        const x = Math.max(0, Math.min(1, metres / this.length)) * (this.points.length - 1), i = Math.min(Math.floor(x), this.points.length - 2);
        return [i, x - i];
    }

    /** Where the rider is on the road at a place of the line. */
    lane(metres: number): Coordinate {
        const [lon, lat] = this.at(metres), { side } = this, [i, t] = this.before(metres);
        return [lon + side[2 * i] * (1 - t) + side[2 * i + 2] * t, lat + side[2 * i + 1] * (1 - t) + side[2 * i + 3] * t];
    }

    /** The height above sea level of the road under the rider: undefined where no road is known. */
    ground(metres: number): number | undefined {
        const [i, t] = this.before(metres), height = this.heights[i] * (1 - t) + this.heights[i + 1] * t;
        return Number.isNaN(height) ? undefined : height;
    }

    /** Takes what `Roads.lane` found from point `from` on. What is known stays: the road must not move under the rider. */
    keepTo(from: number, lane: Float32Array): void {
        for (let k = 0; k < lane.length / 3; k++) {
            const i = from + k;
            if (!Number.isNaN(this.heights[i])) continue;
            this.side[2 * i] = lane[3 * k] / DEGREE_M / Math.cos(this.points[i][1] * RAD);
            this.side[2 * i + 1] = lane[3 * k + 1] / DEGREE_M;
            this.heights[i] = lane[3 * k + 2];
        }
    }

    /** The points of the line in world units. */
    world(): Float64Array {
        const out = new Float64Array(2 * this.points.length);
        this.points.forEach((at, i) => out.set(worldPixel(at, UNITS), 2 * i));
        return out;
    }

    /** The points of the rider's way between two places. */
    slice(from: number, to: number): Coordinate[] {
        const { step } = this, points = Array.from({ length: Math.max(0, this.index(to) - this.index(from) - 1) }, (_, k) => this.lane((this.index(from) + 1 + k) * step));
        return [this.lane(from), ...points, this.lane(to)];
    }

    /** The direction of the rider's way in degrees clockwise from north. */
    heading(metres: number, look = LOOK_M): number {
        const from = Math.min(metres, this.length - 1), a = this.lane(from), b = this.lane(from + look);
        return Math.atan2((b[0] - a[0]) * Math.cos(a[1] * RAD), b[1] - a[1]) / RAD;
    }

    /** How much the line turns at a point, in radians per metre: positive to the right. */
    bend(metres: number): number {
        const before = this.heading(Math.max(0, metres - BEND_M), BEND_M), after = this.heading(metres, BEND_M);
        return (((after - before + 540) % 360 + 360) % 360 - 180) * RAD / BEND_M;
    }

    /** Metres above the sea; undefined where the profile has no height. */
    height(metres: number): number | undefined {
        return profileHeightAt(Math.max(0, Math.min(1, metres / this.length)), this.profile) ?? undefined;
    }

    /** The height that a drawing shows: over a gap of the profile it goes straight from the height before to the one after. */
    shownHeight(metres: number): number {
        return profileHeightAt(Math.max(0, Math.min(1, metres / this.length)), this.known) ?? 0;
    }

    /** Percent; 0 where the profile has no height. */
    grade(metres: number): number {
        const from = Math.max(0, metres - GRADE_M), to = Math.min(this.length, metres + GRADE_M), a = this.height(from), b = this.height(to);
        return a === undefined || b === undefined || to <= from ? 0 : (b - a) / (to - from) * 100;
    }

    surface(metres: number): Surface {
        return this.surfaces[this.index(metres)];
    }

    road(metres: number): Road {
        const { crr, cda } = BIKES[this.bike];
        return { grade: this.grade(metres), crr: crr + GROUND[this.surface(metres)], air: airDensity(this.height(metres) ?? 0) * cda / 2 };
    }

    limit(metres: number): number {
        return this.limits[this.index(metres)];
    }
}
