/** The workouts of a ride on the trainer: what each one asks for, fitted to the time that the rider has. */

/** How hard a part is, from rest to all out. Its place in the list is its power zone from 0, which gives its colour. */
export const EFFORTS = ['rest', 'easy', 'steady', 'hard', 'out'] as const;
export type Effort = (typeof EFFORTS)[number];
export const IDS = ['light', 'spark', 'blocks', 'waves', 'eights', 'thirty', 'short', 'long', 'pyramid', 'tired', 'ramp', 'twenty'] as const;
export type WorkoutId = (typeof IDS)[number];
/** The times that a rider can have, in minutes. */
export const TIMES = [30, 45, 60] as const;

/** A part of a workout. The parts of one round share its number from 1; 0 is between the rounds. */
export interface Part { seconds: number; watts: number; effort: Effort; round: number }
/** The numbers of a workout that a rider can change: `seconds` of a round and of the `rest` between two, `share` of the threshold power, and the longest round of the pyramid in minutes. */
export interface Numbers { rounds: number; seconds: number; rest: number; share: number; top: number }
/** What the rider has chosen on the card before the ride. */
export interface Choice { id: WorkoutId; minutes: (typeof TIMES)[number]; leader: boolean; own: Partial<Record<WorkoutId, Partial<Numbers>>> }
/** A workout ready to ride. It keeps the threshold power that it was made with. `test` measures that power. */
export interface Plan { id: WorkoutId; ftp: number; parts: Part[]; rounds: number; numbers: Numbers; test: boolean }

/** A percentage follows the power levels of Coggan: about 95 % holds for 20 minutes, 108 % for 8 and 120 % for 3. */
interface Recipe { effort: Effort; share: number; seconds?: number; rest?: number; most?: number }
const RECIPES: Record<WorkoutId, Recipe> = {
    light: { effort: 'easy', share: 0.7 },
    spark: { effort: 'easy', share: 0.7, seconds: 30, rest: 270, most: 9 },
    blocks: { effort: 'steady', share: 0.92, seconds: 600, rest: 240 },
    waves: { effort: 'steady', share: 0.92, seconds: 540, rest: 240 },
    eights: { effort: 'hard', share: 1.05, seconds: 480, rest: 240, most: 4 },
    thirty: { effort: 'hard', share: 1.18, seconds: 570, rest: 180, most: 4 },
    short: { effort: 'out', share: 1.8, seconds: 20, rest: 160, most: 10 },
    long: { effort: 'out', share: 1.6, seconds: 30, rest: 240, most: 8 },
    pyramid: { effort: 'hard', share: 1, rest: 120 },
    tired: { effort: 'steady', share: 0.95, seconds: 540, rest: 120 },
    ramp: { effort: 'hard', share: 1 },
    twenty: { effort: 'hard', share: 1.05 },
};
/** What the numbers take. */
export const LIMITS = { rounds: [1, 12], seconds: [10, 1800], rest: [30, 600], share: [0.4, 2], top: [2, 5] } as const;

/** The watts of an easy part, and the threshold power that a test starts from when the rider knows none. */
export const EASY = 0.5, UNKNOWN_FTP = 200;
/** The steps of the ramp: the first one, the rise and their number, which is more than anybody holds. */
const RAMP = { first: 0.58, rise: 0.08, steps: 20, seconds: 60 };
/** The share of the threshold power for a round of so many minutes in the pyramid. */
const PYRAMID = [0, 1.25, 1.15, 1.1, 1.05, 1];
const SPRINT = { spark: 1.6, tired: 1.8 }, LIGHT_FIRST = 480;
/** Over and under: two minutes under the threshold, one over it by this share. Thirty, fifteen: so many pairs in a round. */
const UNDER_S = 120, OVER_S = 60, OVER = 0.15, PAIRS = 13;
/** A threshold is this share of the best minute of the ramp, and of the mean of twenty minutes. */
const OF_MINUTE = 0.75, OF_TWENTY = 0.95;

export const isTest = (id: WorkoutId): boolean => id === 'ramp' || id === 'twenty';
const five = (watts: number) => Math.round(watts / 5) * 5, clamp = (value: number, [low, high]: readonly [number, number]) => Math.max(low, Math.min(high, value));
const effortAt = (share: number): Effort => share < 0.76 ? 'easy' : share < 0.94 ? 'steady' : share < 1.2 ? 'hard' : 'out';

export function planOf({ id, minutes, own }: Pick<Choice, 'id' | 'minutes' | 'own'>, threshold: number | undefined): Plan {
    const ftp = threshold ?? UNKNOWN_FTP, { effort, most = LIMITS.rounds[1], ...recipe } = RECIPES[id], mine = own[id] ?? {}, total = minutes * 60, warm = minutes < 40 ? 360 : 420;
    const number = (key: 'seconds' | 'rest' | 'share') => mine[key] === undefined ? recipe[key] ?? 0 : clamp(mine[key], LIMITS[key]);
    const seconds = number('seconds'), rest = number('rest'), share = number('share'), parts: Part[] = [];
    const rounds = (fits: number, least = 1) => mine.rounds === undefined ? clamp(Math.floor(fits), [least, most]) : clamp(mine.rounds, LIMITS.rounds);
    const add = (length: number, of: number, how: Effort, round = 0) => parts.push({ seconds: length, watts: five(of * ftp), effort: how, round }), ease = (length: number, round = 0) => add(length, EASY, 'rest', round);
    let count = 1, top = 0;
    const each = (add: (round: number) => void, gap: () => void = () => ease(rest)) => {
        for (let round = 1; round <= count; round++) {
            add(round);
            if (round < count) gap();
        }
    };
    switch (id) {
        case 'light':
            add(total, share, effort, 1);
            break;
        case 'spark':
            count = rounds((total - LIGHT_FIRST - 60) / (seconds + rest), 2);
            add(LIGHT_FIRST, share, effort);
            each(round => add(seconds, SPRINT.spark, 'out', round), () => add(rest, share, effort));
            add(Math.max(60, total - LIGHT_FIRST - count * seconds - (count - 1) * rest), share, effort);
            break;
        case 'ramp':
            ease(300);
            count = RAMP.steps;
            each(step => (of => add(RAMP.seconds, of, effortAt(of), step))(RAMP.first + (step - 1) * RAMP.rise), () => {});
            ease(300);
            break;
        case 'twenty':
            ease(600);
            add(180, 0.9, 'steady');
            ease(240);
            add(1200, share, effort, 1);
            ease(180);
            break;
        case 'pyramid': {
            top = clamp(mine.top ?? (minutes < 40 ? 3 : minutes < 55 ? 4 : 5), LIMITS.top);
            count = 2 * top - 1;
            ease(warm);
            each(round => (long => add(long * 60, PYRAMID[long], long === 1 ? 'out' : 'hard', round))(top - Math.abs(top - round)));
            break;
        }
        case 'tired': {
            const blocks = minutes < 40 ? 1 : minutes < 55 ? 2 : 3;
            count = blocks + (mine.rounds === undefined ? (minutes < 40 ? 4 : 5) : clamp(mine.rounds, LIMITS.rounds));
            ease(warm);
            each(round => round > blocks ? add(20, SPRINT.tired, 'out', round) : (add(seconds, share, effort, round), ease(180 - (round < count ? rest : 0))));
            top = blocks;
            break;
        }
        default:
            count = rounds((total - warm + rest) / (seconds + rest));
            ease(warm);
            each(round => {
                if (id === 'waves') for (let done = 0; done < seconds; done += UNDER_S + OVER_S) {
                    add(Math.min(UNDER_S, seconds - done), share, effort, round);
                    if (seconds - done > UNDER_S) add(Math.min(OVER_S, seconds - done - UNDER_S), share + OVER, 'hard', round);
                } else if (id === 'thirty') for (let pair = 1; pair <= PAIRS; pair++) {
                    add(30, share, effort, round);
                    if (pair < PAIRS) ease(15, round);
                } else add(seconds, share, effort, round);
            });
    }
    // The ride rolls out to the time that the rider has.
    const left = total - parts.reduce((sum, part) => sum + part.seconds, 0);
    if (!isTest(id) && left > 0) ease(left);
    return { id, ftp, parts: parts.filter(part => part.seconds > 0), rounds: count, numbers: { rounds: id === 'tired' ? count - top : count, seconds, rest, share, top }, test: isTest(id) };
}

/** Whether a part asks for no more than its watts: an easy ride has a limit, not a target. */
export const isLimit = ({ test }: Pick<Plan, 'test'>, { effort }: Pick<Part, 'effort'>): boolean => effort === 'easy' && !test;
/** Whether a part is a sprint. The last steps of the ramp are not. */
export const isSprint = ({ test }: Pick<Plan, 'test'>, { effort }: Pick<Part, 'effort'>): boolean => effort === 'out' && !test;

/** The choice that a browser keeps, or undefined for none or one of another form. */
export function readChoice(text: string | null): Choice | undefined {
    try {
        const { id, minutes, leader, own } = JSON.parse(text ?? '') as Choice;
        if (!IDS.includes(id) || !TIMES.includes(minutes) || typeof leader !== 'boolean') return undefined;
        const numbers = (mine: Partial<Numbers> | undefined) => Object.fromEntries(Object.entries(mine ?? {}).filter(([key, value]) => key in LIMITS && Number.isFinite(value)));
        return { id, minutes, leader, own: Object.fromEntries(IDS.filter(name => own?.[name]).map(name => [name, numbers(own[name])])) };
    } catch {
        return undefined;
    }
}

/** The threshold power that a test measured, or undefined for a test that was too short to tell: `minute` is the best mean of 60 seconds of the ramp, `twenty` the mean of a whole round of twenty minutes. */
export function thresholdOf(id: WorkoutId, { minute, twenty }: { minute?: number; twenty?: number }): number | undefined {
    const watts = id === 'ramp' ? minute && minute * OF_MINUTE : id === 'twenty' ? twenty && twenty * OF_TWENTY : undefined;
    return watts ? Math.round(watts) : undefined;
}
