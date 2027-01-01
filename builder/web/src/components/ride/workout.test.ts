import { describe, expect, it } from 'vitest';
import type { Training } from '../../lib/trailview/ride/session.svelte';
import { IDS, planOf, type Plan, type WorkoutId } from '../../lib/trailview/ride/workouts';
import { against, bars, clockText, downhill, isCut, moment, overrun, result, ROWS, roundsText, spanText, wholeText, WORDS } from './workout';

const plan = (id: WorkoutId, minutes: 30 | 45 | 60 = 45) => planOf({ id, minutes, own: {} }, 250);
/** A rider who is `done` seconds in a part. */
const at = (plan: Plan, part: number, done: number, rest: Partial<Training> = {}): Training => ({ plan, part, done, left: plan.parts[part].seconds - done, over: false, on: true, rounds: [], ...rest });
const round = (number: number, watts: number, seconds = 480) => ({ number, effort: 'hard' as const, seconds, joules: watts * seconds, target: 265, asked: 480 });

describe('the words of a workout', () => {
    it('says a time shortly', () => {
        expect([240, 90, 45].map(spanText)).toEqual(['4\u00a0min', '1:30\u00a0min', '45\u00a0s']);
        expect([wholeText(2100), wholeText(3900), clockText(185.4), clockText(3760)]).toEqual(['35\u00a0min', '1h 5m', '3:05', '1:02:40']);
    });

    it('has each workout once in the menu, and says what it asks for with its own numbers', () => {
        expect(ROWS.flatMap(({ ids }) => ids).sort()).toEqual([...IDS].sort());
        const says = (id: WorkoutId, own = {}) => WORDS[id].recipe(planOf({ id, minutes: 45, own: { [id]: own } }, 250)).replaceAll('\u00a0', ' ');
        expect(says('eights')).toBe('3 × 8 min at 265 W, 4 min easy between.');
        expect(says('short')).toBe('10 × 20 s flat out, 2:40 min easy between.');
        expect(says('pyramid')).toBe('1 to 4 min and back down, at 265 to 315 W, 2 min easy between.');
        expect(says('spark', { rounds: 1 })).toBe('Ride at 175 W. Sprint for 30 s, once.');
        expect(says('thirty', { rounds: 1 })).toBe('30 s at 295 W, 15 s easy, 13 times. Once.');
        expect(says('waves')).toBe('3 × 9 min: 2 min at 230 W, 1 min at 270 W, and again.');
    });

    it('tells how long a workout takes that the rider made longer than the time', () => {
        for (const id of IDS.filter(id => !plan(id).test)) for (const minutes of [30, 45, 60] as const) expect(overrun(plan(id, minutes), minutes)).toBeUndefined();
        expect(overrun(planOf({ id: 'eights', minutes: 30, own: { eights: { rounds: 3, seconds: 600 } } }, 250), 30)).toBe(2640);
    });

    it('draws the parts as bars that fill their box', () => {
        const drawn = bars(plan('eights'), 100, 20);
        expect(drawn.map(({ effort }) => effort)).toEqual(['rest', 'hard']);
        expect(drawn[1].path.match(/M/g)).toHaveLength(3);
        expect(drawn[0].path.startsWith('M0.0 20v')).toBe(true);
    });

    it('names the rounds that fall steeply', () => {
        const grade = (metres: number) => metres < 1000 ? 4 : metres < 2000 ? -6 : -1, part = (round: number, from: number, to: number) => ({ round, from, to });
        expect(downhill([part(1, 0, 900), part(2, 1200, 1900), part(3, 1800, 2600), part(4, 2100, 3000)], grade)).toEqual([2]);
        // Two parts of one round are one round, and an easy part between two is none.
        expect(downhill([part(1, 500, 1500), part(1, 1500, 2000), part(0, 1000, 2000)], grade)).toEqual([1]);
        expect([[3], [3, 4], [2, 3, 4]].map(roundsText)).toEqual(['Round 3', 'Rounds 3 and 4', 'Rounds 2, 3 and 4']);
    });

    it('takes 5 % around the target as on it, and a round that was left early as cut', () => {
        expect([against(235, 248), against(236, 248), against(260, 248), against(261, 248)]).toEqual(['under', 'on', 'on', 'over']);
        expect([isCut(round(1, 260)), isCut(round(1, 260, 300))]).toEqual([false, true]);
    });
});

describe('moment', () => {
    it('goes from the easy part over the count and the start to the round and its end', () => {
        const eights = plan('eights'), show = (part: number, done: number, watts = 265, rest: Partial<Training> = {}) => moment(at(eights, part, done, rest), watts);
        expect(show(0, 100)).toMatchObject({ kind: 'rest', label: 'Roll easy', watts: undefined, round: 0 });
        expect(show(0, 416)).toMatchObject({ kind: 'ready', label: 'Get ready', watts: 265, round: 1, share: 0 });
        expect(show(1, 1)).toMatchObject({ kind: 'work', label: 'Go', effort: 'hard' });
        expect(show(1, 240)).toMatchObject({ kind: 'work', label: 'Hold it', share: 0.5 });
        expect(show(2, 2, 200, { rounds: [round(1, 262)] })).toMatchObject({ kind: 'done', label: 'Round 1 done. You held', watts: 262, round: 1, share: 1 });
        // Round 2 was skipped before it began: the watts of round 1 are not its own.
        expect(show(4, 2, 200, { rounds: [round(1, 262)] })).toMatchObject({ kind: 'rest', watts: undefined });
        expect(show(2, 10, 120)).toMatchObject({ kind: 'rest', round: 1, share: 1 });
        expect(show(4, 237)).toMatchObject({ kind: 'ready', label: 'Last one. Get ready', round: 3 });
    });

    it('says how many watts are missing in steps of five, and how far the wheel is in a sprint', () => {
        const eights = plan('eights'), label = (watts: number) => moment(at(eights, 1, 100, { on: false }), watts).label;
        expect([label(240), label(243), label(290), label(262)]).toEqual(['25 W more', '20 W more', '25 W less', '5 W more']);
        expect(moment(at(plan('short'), 1, 8, { on: false, gap: 11.3 }), 300).label).toBe('11 m to the wheel');
        expect(moment(at(plan('light'), 0, 100), 120)).toMatchObject({ kind: 'work', label: 'Nice and easy', limit: true });
    });

    it('counts down to a sprint out of a light ride, and through the short breaks of a round', () => {
        expect(moment(at(plan('spark'), 0, 477), 170)).toMatchObject({ kind: 'ready', effort: 'out' });
        const thirty = plan('thirty'), all = 570;
        expect(moment(at(thirty, 2, 12), 150)).toMatchObject({ kind: 'ready', label: 'Get ready', round: 1, share: 42 / all });
        expect(moment(at(thirty, 2, 1), 150)).toMatchObject({ kind: 'rest', round: 1, share: 31 / all });
    });
});

describe('result', () => {
    it('tells how the rounds and the wheel went', () => {
        const eights = plan('eights'), rounds = [round(1, 262), round(2, 260), round(3, 240, 200)];
        expect(result(at(eights, 5, 200, { rounds, tally: { work: 1160, kept: 1000, sprints: 0, back: 0 } }))).toEqual({ title: '2 of 3 rounds done', text: 'You stayed on the wheel for 17 of 19 minutes.' });
        expect(result(at(plan('short'), 1, 0, { tally: { work: 200, kept: 100, sprints: 10, back: 7 } })).text).toBe('You got back to the wheel in 7 of 10 sprints.');
        expect(result(at(eights, 6, 0, { rounds: [1, 2, 3].map(number => round(number, 260)) })).title).toBe('All 3 rounds done');
    });

    it('offers the threshold that a test measured, and tells no old one that the rider never gave', () => {
        const ramp = at(plan('ramp'), 12, 0, { threshold: 262 });
        expect(result(ramp, 250)).toMatchObject({ used: 262, text: 'That puts your threshold at 262\u00a0W. It was 250\u00a0W.' });
        expect(result(ramp).text).toBe('That puts your threshold at 262\u00a0W.');
        expect(result({ ...ramp, threshold: undefined })).toMatchObject({ used: undefined, text: 'Too short to tell your threshold.' });
    });
});
