import { describe, expect, it } from 'vitest';
import { gradeBand, gradeColumns, profileGrades } from './grade-data';
import cases from './grade-cases.json';

describe('terrain grade display', () => {
    it('gives each piece of the shared cases the steepness class of the map', () => {
        for (const { case: name, distance_m, height_m, slope } of cases) {
            const total = distance_m.at(-1)!;
            const samples = distance_m.map((distance, i) => ({ progress: distance / total, height: height_m[i] }));
            const classes = profileGrades(samples, total / 1000).map(gradeBand).map(band => band === 11 ? null : Math.abs(band - 5));
            expect(classes, name).toEqual(slope);
        }
    });
    it('uses distance, preserves direction and handles uneven sample spacing', () => {
        const samples = [0, .01, .025, .1, .4, .9, 1].map(progress => ({ progress, height: progress * 100 }));
        for (const grade of profileGrades(samples, 1)) expect(grade).toBeCloseTo(10);
        for (const grade of profileGrades(samples.map(sample => ({ ...sample, height: 100 - sample.height })), 1)) expect(grade).toBeCloseTo(-10);
    });
    it('smooths short sample changes without bridging missing terrain', () => {
        const ripple = Array.from({ length: 21 }, (_, i) => ({ progress: i / 20, height: i === 10 ? 1 : 0 }));
        expect(Math.max(...profileGrades(ripple, .2).map(grade => Math.abs(grade!)))).toBeLessThanOrEqual(1);
        const gaps = [{ progress: 0, height: 0 }, { progress: .1, height: 10 }, { progress: .2, height: null }, { progress: .3, height: 400 }, { progress: .5, height: 420 }];
        const grades = profileGrades(gaps, 1);
        expect(grades[0]).toBeCloseTo(10);
        expect(grades.slice(1, 3)).toEqual([null, null]);
        expect(grades[3]).toBeCloseTo(10);
    });
    it('keeps short fragments and zero-length edges unknown, with explicit grade labels', () => {
        expect(profileGrades([{ progress: 0, height: 0 }, { progress: 1, height: 5 }], .01)).toEqual([null]);
        expect(profileGrades([{ progress: 0, height: 0 }, { progress: 0, height: 0 }, { progress: 1, height: 10 }], .1)).toEqual([null, 10]);
        expect(profileGrades([], 0)).toEqual([]);
        expect([-50, -20, -15, -10, -6, -3, 0, 3, 6, 10, 15, 20, 50, null].map(gradeBand)).toEqual([0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 10, 11]);
        for (const grade of [2.94, 2.96, 6, 9.99999, 15, 19.96, 50]) expect(gradeBand(-grade) + gradeBand(grade)).toBe(10);
        expect(gradeBand(9.999999)).toBe(gradeBand(10));
    });
    it('gives each column of a stretch the band with the most length in it, and none where no heights reach it', () => {
        const samples = [0, .35, .45, .7, .8, 1].map((progress, i) => ({ progress, height: i === 4 ? null : progress * 100 }));
        const grades = [8, 2, 12, null, -4];
        expect(gradeColumns(samples, grades, 0, 1, 5)).toEqual([7, 7, 8, 8, -1]);
        expect(gradeColumns(samples, grades, .5, 1, 2)).toEqual([8, -1]);
    });
});
