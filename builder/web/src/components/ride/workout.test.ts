import { describe, expect, it } from 'vitest';
import { against, clockText, downhill, endsEarly, roundResult, roundsText, sameWorkout, spanText, wholeText } from './workout';
import { WORKOUTS } from '../../lib/trailview/ride/intervals';

describe('the words of a workout', () => {
    it('says a time and a distance shortly', () => {
        expect(spanText({ in: 's', much: 240 })).toBe('4\u00a0min');
        expect(spanText({ in: 's', much: 90 })).toBe('1:30\u00a0min');
        expect(spanText({ in: 's', much: 45 })).toBe('45\u00a0s');
        expect(spanText({ in: 's', much: 0 })).toBe('0\u00a0min');
        expect(spanText({ in: 'm', much: 1000 })).toBe('1\u00a0km');
        expect(wholeText(2100)).toBe('35\u00a0min');
        expect(wholeText(3900)).toBe('1h 5m');
        expect(clockText(185.4)).toBe('3:05');
        expect(clockText(3760)).toBe('1:02:40');
    });

    it('knows a common session from a changed one', () => {
        expect(sameWorkout(WORKOUTS[0], { ...WORKOUTS[0] })).toBe(true);
        expect(sameWorkout(WORKOUTS[0], { ...WORKOUTS[0], share: 110 })).toBe(false);
    });

    it('names the hard stretches that fall steeply', () => {
        const grade = (metres: number) => metres < 1000 ? 4 : metres < 2000 ? -6 : -1;
        expect(downhill([{ from: 0, to: 900 }, { from: 1200, to: 1900 }, { from: 1800, to: 2600 }, { from: 2100, to: 3000 }], grade)).toEqual([2]);
        expect(downhill([{ from: 1500, to: 2400 }], grade)).toEqual([1]);
        expect(roundsText([3])).toBe('Round 3');
        expect(roundsText([3, 4])).toBe('Rounds 3 and 4');
        expect(roundsText([2, 3, 4])).toBe('Rounds 2, 3 and 4');
    });

    it('says where a short route ends', () => {
        const two = [{ from: 100, to: 400 }, { from: 600, to: 900 }];
        expect(endsEarly(two, 2, 900, 5000)).toBeUndefined();
        expect(endsEarly(two, 3, 1000, 1000)).toEqual({ round: 3, inside: false });
        expect(endsEarly([two[0], { from: 600, to: 1000 }], 3, 1000, 1000)).toEqual({ round: 2, inside: true });
    });

    it('takes 5 % around the target as on it', () => {
        expect([against(235, 248), against(236, 248), against(260, 248), against(261, 248)]).toEqual(['under', 'on', 'on', 'over']);
    });

    it('is honest about a round that was left early', () => {
        expect(roundResult({ seconds: 240, metres: 1500, joules: 60_000 }, { in: 's', much: 240 })).toEqual({ watts: 250, cut: false });
        expect(roundResult({ seconds: 80, metres: 400, joules: 16_000 }, { in: 'm', much: 1000 })).toEqual({ watts: 200, cut: true });
    });
});
