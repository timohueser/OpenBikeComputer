import { describe, expect, it } from 'vitest';
import type { Coordinate } from '../../planner/geo';
import { airDensity, EVEN_GEAR, gearedGrade, GEARS, MAX_GRADE, ride, RideLine, shiftGear, steadySpeed, TRAINER_ROAD, type Road } from './ride';
import { readBikeData, readHeartRate, simulation } from './sensors';

const road = (grade: number, change: Partial<Road> = {}): Road => ({ grade, crr: 0.005, air: 0.2, ...change });
const settled = (watts: number, on: Road) => ride(5, watts, on, 85, 600) * 3.6;

describe('ride', () => {
    it('reaches the speed of a real rider', () => {
        expect(settled(200, road(0))).toBeGreaterThan(30);
        expect(settled(200, road(0))).toBeLessThan(35);
        expect(settled(200, road(8))).toBeGreaterThan(9);
        expect(settled(200, road(8))).toBeLessThan(11);
        expect(settled(0, road(5))).toBe(0);
        expect(settled(0, road(-5))).toBeGreaterThan(35);
        expect(steadySpeed(200, road(3), 85) * 3.6).toBeCloseTo(settled(200, road(3)), 1);
    });

    it('takes a rider with little power up a steep climb, also from a stop', () => {
        expect(ride(0, 90, road(10), 100, 60) * 3.6).toBeCloseTo(3.16, 1);
        expect(ride(0, 90, road(18), 100, 60) * 3.6).toBeGreaterThan(1.7);
        expect(ride(0, 5, road(10), 100, 60)).toBe(0);
    });

    it('is slower on loose ground and faster in thin air', () => {
        const edge: Coordinate[] = [[8, 47], [8, 47.01]], flat = (height: number) => [{ progress: 0, height }, { progress: 1, height }];
        const on = (surface: 'Paved' | 'Gravel' | 'Rough', height = 0) => settled(150, new RideLine(edge, flat(height), [surface], 'gravel').road(300));
        expect(on('Gravel')).toBeLessThan(on('Paved') - 1);
        expect(on('Rough')).toBeLessThan(on('Gravel') - 1);
        expect(on('Paved', 2000)).toBeGreaterThan(on('Paved') + 1);
        expect(airDensity(0)).toBeCloseTo(1.225);
        expect(airDensity(2000)).toBeCloseTo(1.007, 2);
    });

    it('shifts the load of the road', () => {
        // The trainer adds its own rolling and air: on that road the even gear is the grade itself.
        expect(gearedGrade({ ...TRAINER_ROAD, grade: 6 }, EVEN_GEAR, 4, 85)).toBeCloseTo(6);
        expect(gearedGrade(road(0, { crr: 0.011 }), EVEN_GEAR, 4, 85)).toBeCloseTo(0.6);
        expect(gearedGrade(road(12), 1, 2, 85)).toBeLessThan(4);
        expect(gearedGrade(road(0), GEARS, 9, 85)).toBeGreaterThan(2);
        expect(gearedGrade(road(-8), 1, 5, 85)).toBeCloseTo(-8);
    });

    it('makes each press for an easier gear felt', () => {
        const steep = road(10), next = shiftGear(EVEN_GEAR, -1, steep, 3, 85);
        expect(gearedGrade(steep, EVEN_GEAR - 1, 3, 85)).toBeGreaterThan(MAX_GRADE);
        expect(gearedGrade(steep, next, 3, 85)).toBeLessThan(MAX_GRADE);
        expect(shiftGear(EVEN_GEAR, -1, road(2), 6, 85)).toBe(EVEN_GEAR - 1);
        expect(shiftGear(1, -1, steep, 3, 85)).toBe(1);
        expect(shiftGear(GEARS, 1, road(0), 3, 85)).toBe(GEARS);
    });

    it('follows the line, its heading and its grade', () => {
        const line = new RideLine([[8, 47], [8, 47.01], [8.01, 47.01]], [{ progress: 0, height: 100 }, { progress: 1, height: 100 + 0.05 * 1870 }]);
        expect(line.length).toBeCloseTo(1870, -1);
        expect(line.at(0)).toEqual([8, 47]);
        expect(line.heading(200)).toBeCloseTo(0);
        expect(line.heading(1500)).toBeCloseTo(90);
        expect(line.heading(line.length)).toBeCloseTo(90);
        expect(line.grade(900)).toBeCloseTo(5, 1);
        expect(line.surface(900)).toBe('Unknown');
    });

    it('has no height in a gap of the profile, and draws a straight line over it', () => {
        const gap = new RideLine([[8, 47], [8, 47.01]], [{ progress: 0, height: null }, { progress: 0.2, height: 800 }, { progress: 0.4, height: null }, { progress: 0.6, height: 900 }]), at = (share: number) => share * gap.length;
        expect([0, 0.3, 0.5].map(share => gap.height(at(share)))).toEqual([undefined, undefined, undefined]);
        expect([0, 0.2, 0.3, 0.5, 1].map(share => Math.round(gap.shownHeight(at(share))))).toEqual([800, 800, 825, 875, 900]);
        expect(new RideLine([[8, 47], [8, 47.01]], []).shownHeight(100)).toBe(0);
    });

    it('brakes before a sharp bend and stops at the end', () => {
        const line = new RideLine([[8, 47], [8, 47.005], [8.007, 47.005]], [{ progress: 0, height: 0 }, { progress: 1, height: 0 }]), corner = 556;
        expect(line.limit(200)).toBeGreaterThan(19);
        expect(line.limit(corner)).toBeLessThan(7);
        expect(line.limit(corner - 20)).toBeLessThan(line.limit(corner - 60));
        expect(line.limit(line.length)).toBe(0);
    });
});

describe('sensors', () => {
    it('reads the power and the cadence behind the optional fields', () => {
        // Speed, cadence, distance, resistance and power.
        const data = new DataView(new Uint8Array([0b01110100, 0, 0xc4, 0x09, 180, 0, 1, 2, 3, 5, 0, 0xfa, 0]).buffer);
        expect(readBikeData(data)).toEqual({ cadence: 90, watts: 250 });
    });

    it('reads a heart rate of one byte or of two', () => {
        expect(readHeartRate(new DataView(new Uint8Array([0x16, 142, 1]).buffer))).toBe(142);
        expect(readHeartRate(new DataView(new Uint8Array([0x01, 142, 0]).buffer))).toBe(142);
    });

    it('sends the grade in hundredths of a percent, up to the limit of the trainer', () => {
        expect([...simulation(2.5)]).toEqual([0x11, 0, 0, 250, 0, 50, 20]);
        expect([...simulation(12)].slice(3, 5)).toEqual([600 & 255, 600 >> 8]);
        expect([...simulation(-1)].slice(3, 5)).toEqual([0x9c, 0xff]);
    });
});
