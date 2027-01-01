import { describe, expect, it } from 'vitest';
import { IDS, isTest, LIMITS, planOf, readChoice, thresholdOf, TIMES, type Plan } from './workouts';

const FTP = 250, plan = (id: (typeof IDS)[number], minutes: (typeof TIMES)[number] = 45, own = {}) => planOf({ id, minutes, own: { [id]: own } }, FTP);
const length = ({ parts }: Plan) => parts.reduce((sum, { seconds }) => sum + seconds, 0);

describe('planOf', () => {
    it.each(IDS.filter(id => !isTest(id)))('fills the time of %s, and goes to zero by no step', id => {
        for (const minutes of TIMES) {
            const made = plan(id, minutes);
            expect(Math.abs(length(made) - minutes * 60)).toBeLessThanOrEqual(120);
            expect(made.parts.every(({ seconds, watts }) => seconds > 0 && watts > 0 && watts % 5 === 0)).toBe(true);
            expect(new Set(made.parts.map(({ round }) => round).filter(Boolean)).size).toBe(made.rounds);
        }
    });

    it('has the eights at 105 %, with half their time between them', () => {
        const { parts, rounds } = plan('eights', 45);
        expect(rounds).toBe(3);
        expect(parts.slice(0, 4)).toEqual([
            { seconds: 420, watts: 125, effort: 'rest', round: 0 }, { seconds: 480, watts: 265, effort: 'hard', round: 1 },
            { seconds: 240, watts: 125, effort: 'rest', round: 0 }, { seconds: 480, watts: 265, effort: 'hard', round: 2 },
        ]);
    });

    it('goes up the pyramid and down again', () => {
        expect(plan('pyramid', 45).parts.filter(({ round }) => round).map(({ seconds }) => seconds / 60)).toEqual([1, 2, 3, 4, 3, 2, 1]);
        expect(plan('pyramid', 60).numbers.top).toBe(5);
    });

    it('takes the numbers of the rider, and none beyond the limits', () => {
        const mine = plan('eights', 45, { rounds: 2, seconds: 600, rest: 120, share: 1 });
        expect([mine.rounds, mine.parts[1]]).toEqual([2, { seconds: 600, watts: 250, effort: 'hard', round: 1 }]);
        expect(plan('eights', 45, { rounds: 99, share: 9 }).numbers).toMatchObject({ rounds: LIMITS.rounds[1], share: LIMITS.share[1] });
    });

    it('starts a test without a threshold power', () => {
        const { ftp, parts, test } = planOf({ id: 'ramp', minutes: 45, own: {} }, undefined), steps = parts.filter(({ round }) => round).map(({ watts }) => watts);
        expect([ftp, test, steps[0], steps[1]]).toEqual([200, true, 115, 130]);
        expect(steps.every((watts, i) => !i || watts > steps[i - 1])).toBe(true);
    });
});

it('reads the choice that it kept, and none of another form', () => {
    const choice = { id: 'short', minutes: 30, leader: false, own: { short: { rounds: 4 } } } as const;
    expect(readChoice(JSON.stringify(choice))).toEqual(choice);
    for (const text of [null, '', '{}', '{"warm":{"in":"s","much":600},"rounds":4}', JSON.stringify({ ...choice, id: 'dogs' }), JSON.stringify({ ...choice, minutes: 31 })]) expect(readChoice(text)).toBeUndefined();
    expect(readChoice(JSON.stringify({ ...choice, own: { short: { rounds: 'many', share: 1.5, other: 2 } } }))!.own).toEqual({ short: { share: 1.5 } });
});

it('takes three quarters of the best minute of the ramp, and 95 % of the twenty minutes', () => {
    expect([thresholdOf('ramp', { minute: 340 }), thresholdOf('twenty', { twenty: 270 }), thresholdOf('ramp', {}), thresholdOf('eights', { minute: 300 })]).toEqual([255, 257, undefined, undefined]);
});
