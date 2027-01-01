import { describe, expect, it } from 'vitest';
import { metresPerUnit } from '../frame/frame';
import { STREET_M, type Street } from './roads';
import { pointOn, seek, Traffic, type Car, type Kind, type Rider } from './traffic';

const Y = 3.8e8, X = 5.6e8, UNIT = metresPerUnit(Y), KINDS: Kind[] = [{ length: 4.2, width: 1.8, axle: 1.3, share: 1 }];
/** A straight street to the east (`way` 1) or to the west, `metres` long, whose middle passes (X, Y). */
function street(way: 1 | -1, { half = 3.25, kmh = 60, metres = 4000 } = {}): Street {
    const n = metres / STREET_M + 1, all = (value: number) => new Float32Array(n).fill(value);
    return { xy: Float64Array.from({ length: 2 * n }, (_, i) => i % 2 ? Y : X + way * ((i >> 1) * STREET_M - metres / 2) / UNIT), z: all(500), bank: all(0), half: all(half), limit: all(kmh / 3.6), busy: 1 };
}
/** A rider to the east, 1.2 m from the right edge or the left one, `metres` past the middle of the street. */
const riderAt = (metres: number, speed: number, left = false): Rider => ({ x: X + metres / UNIT, y: Y + (left ? -2.05 : 2.05) / UNIT, speed, way: [1, 0], view: [1, 0] });
/** Numbers from 0 to 1, always the same ones. */
function numbers(seed = 7): () => number {
    return () => (seed = (seed * 16807) % 2147483647) / 2147483647;
}
const carOn = (on: Street, at: number, speed: number): Car => {
    const aside = on.half[0] / 2, [x, y] = pointOn(on, at, aside);
    return { street: on, kind: 0, paint: 0, pace: 1, at, aside, speed, drift: 0, passing: false, met: false, x, y };
};
/** Metres from the rider to a car: to the front of the rider, and to the rider's left. */
const from = (rider: Rider, { x, y }: Car) => ({ ahead: (x - rider.x) * UNIT, left: (rider.y - y) * UNIT });

describe('a street', () => {
    it('gives a point beside its middle, and finds it again', () => {
        const east = street(1), [x, y] = pointOn(east, 1234, 1.5);
        expect((y - Y) * UNIT).toBeCloseTo(1.5);
        expect(seek(east, 0, Infinity, x, y)).toEqual({ at: expect.closeTo(1234, 2), side: expect.closeTo(1.5, 3) });
        expect(seek(street(-1), 0, Infinity, x, y)!.side).toBeCloseTo(-1.5);
        expect(seek(east, 0, Infinity, x, y + 20 / UNIT)).toBeUndefined();
    });
});

describe('Traffic', () => {
    const alone = (cars: Car[]) => Object.assign(new Traffic(KINDS, false, () => 1), { cars });

    it('passes the rider with room, and goes back to its side', () => {
        const traffic = alone([carOn(street(1), 1850, 60 / 3.6)]), [car] = traffic.cars, seen: number[] = [];
        for (let t = 0, metres = 0; t < 40; t += 1 / 30) {
            const rider = riderAt(metres += 6 / 30, 6), { ahead, left } = from(rider, car);
            traffic.step(1 / 30, rider);
            if (Math.abs(ahead) < 3) seen.push(left - 0.9 - 0.4);
        }
        expect(seen.length).toBeGreaterThan(5);
        expect(Math.min(...seen)).toBeGreaterThan(1.3);
        expect(car.aside).toBeCloseTo(3.25 / 2, 1);
        expect(car.speed).toBeCloseTo(60 / 3.6, 0);
    });

    it('passes a rider and the one ahead of them in one go', () => {
        const traffic = alone([carOn(street(1), 1850, 60 / 3.6)]), [car] = traffic.cars, FRONT = 8;
        let beside = 0;
        for (let t = 0, metres = 0; t < 40; t += 1 / 30) {
            const rider = { ...riderAt(metres += 6 / 30, 6), front: FRONT }, { ahead, left } = from(rider, car);
            traffic.step(1 / 30, rider);
            if (ahead < -3 || ahead > FRONT + 3) continue;
            beside++;
            expect(left - 0.9 - 0.4).toBeGreaterThan(1.3);
        }
        expect(beside).toBeGreaterThan(15);
        expect(car.aside).toBeCloseTo(3.25 / 2, 1);
    });

    it('waits behind the rider while a car comes toward it', () => {
        const east = carOn(street(1), 1900, 60 / 3.6), traffic = alone([east, carOn(street(-1), 1800, 60 / 3.6), carOn(street(-1), 1650, 60 / 3.6)]), others = traffic.cars.slice(1);
        let waited = false, nearest = Infinity;
        for (let t = 0, metres = 0; t < 60; t += 1 / 30) {
            const rider = riderAt(metres += 6 / 30, 6);
            traffic.step(1 / 30, rider);
            if (from(rider, east).ahead < 0 && east.speed < 7) waited = true;
            for (const other of others) if (traffic.cars.includes(other) && Math.abs(other.x - east.x) * UNIT < 4.2) nearest = Math.min(nearest, Math.abs(other.y - east.y) * UNIT - 1.8);
        }
        expect(waited).toBe(true);
        expect(nearest).toBeGreaterThan(0.5);
        expect(from(riderAt(360, 6), east).ahead).toBeGreaterThan(20);
    });

    it('never holds up a fast rider', () => {
        const traffic = alone([carOn(street(1, { kmh: 25 }), 2035, 25 / 3.6)]), [car] = traffic.cars;
        for (let t = 0, metres = 0; t < 30; t += 1 / 30) {
            const rider = riderAt(metres += 14 / 30, 14);
            traffic.step(1 / 30, rider);
            expect(from(rider, car).ahead).toBeGreaterThan(5);
        }
    });

    it('keeps a few cars about the rider, which come where the rider does not look, and drive on the left where that is the rule', () => {
        for (const left of [false, true]) {
            const traffic = new Traffic(KINDS, left, numbers()), streets = [street(1), street(-1)];
            traffic.onStreets(streets, riderAt(0, 0, left));
            expect(traffic.cars.length).toBeGreaterThan(3);
            let known = new Set(traffic.cars), came = 0, met = 0;
            const side = new Map<Car, number>();
            for (let t = 0, metres = 0; t < 120; t += 1 / 30) {
                const rider = riderAt(metres += 7 / 30, 7, left);
                traffic.step(1 / 30, rider);
                for (const car of traffic.cars) {
                    const { ahead } = from(rider, car);
                    if (!known.has(car)) {
                        came++;
                        expect(ahead > 640 || ahead < -120).toBe(true);
                    }
                    if (side.get(car)! > 0 !== ahead > 0 && side.has(car)) met++;
                    side.set(car, ahead);
                    if (!car.passing && Math.abs(car.drift) < 0.01) expect(Math.sign(car.aside)).toBe(left ? -1 : 1);
                }
                known = new Set(traffic.cars);
                expect(traffic.cars.length).toBeLessThanOrEqual(12);
            }
            expect(came).toBeGreaterThan(5);
            // In two minutes.
            expect(met).toBeGreaterThan(5);
            expect(met).toBeLessThan(25);
        }
    });
});
