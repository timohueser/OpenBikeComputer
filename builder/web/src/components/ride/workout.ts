/** What the ride's cards say of a workout: its words and its lengths, what the display shows now, and how the rounds went. */
import { formatMinutes } from '../../lib/settings/format';
import { ON, type Round, type Stretch } from '../../lib/trailview/ride/intervals';
import type { Training } from '../../lib/trailview/ride/session.svelte';
import { COUNT_S, LOST_M } from '../../lib/trailview/ride/leader';
import { EFFORTS, isLimit, isSprint, type Effort, type Part, type Plan, type WorkoutId } from '../../lib/trailview/ride/workouts';

/** A hard stretch is steeply downhill when this share of it falls at this grade in percent or more: there the trainer cannot hold a rider back. */
const DOWN_GRADE = -3, DOWN_SHARE = 0.3, DOWN_STEP_M = 25;
/** The display shows a round that is done for this long, and the word at the start of a hard part for this long, in seconds. A shorter rest shows no round. */
const DONE_S = 3.6, FRESH_S = 1.6, TINY_S = 20;
/** A workout fits the time of the rider to this, in seconds. */
const OVER_S = 120;

/** The workouts of the menu in rows, from the lightest. `bars` are the effort and the height of each bar of the row's sign. */
export const ROWS: { name: string; good: string; ids: [WorkoutId, WorkoutId]; bars: [Effort, number][] }[] = [
    { name: 'Easy', good: 'The base for long days.', ids: ['light', 'spark'], bars: [['easy', 6]] },
    { name: 'Steady', good: 'Your all-day pace.', ids: ['blocks', 'waves'], bars: [['steady', 6], ['steady', 10]] },
    { name: 'Hard', good: 'Your limit on climbs.', ids: ['eights', 'thirty'], bars: [['hard', 6], ['hard', 10], ['hard', 14]] },
    { name: 'All out', good: 'Snap for steep ramps.', ids: ['short', 'long'], bars: [['out', 6], ['out', 10], ['out', 14], ['out', 18]] },
    { name: 'Mixed', good: 'More than one effort.', ids: ['pyramid', 'tired'], bars: [['steady', 8], ['out', 18], ['steady', 8], ['hard', 14]] },
    { name: 'Test', good: 'Sets your threshold.', ids: ['ramp', 'twenty'], bars: [['easy', 6], ['steady', 10], ['hard', 14], ['out', 18]] },
];

const watts = (value: number) => `${value}\u00a0W`;
const times = ({ numbers: { rounds, seconds } }: Plan) => `${rounds} × ${spanText(seconds)}`;
const steps = (top: number) => Array.from({ length: 2 * top - 1 }, (_, i) => top - Math.abs(top - 1 - i));
const work = ({ parts }: Plan) => parts.filter(({ round, effort }) => round && effort !== 'rest').map(part => part.watts);
const first = (plan: Plan) => watts(plan.id === 'spark' ? plan.parts[0].watts : work(plan)[0]);
const between = ({ numbers: { rest } }: Plan, before = ', ') => `${before}${spanText(rest)} easy between`;
const rounds = (plan: Plan) => `${times(plan)} ${plan.parts.some(({ effort }) => effort === 'out') ? 'flat out' : `at ${first(plan)}`}${between(plan)}.`;
const holds = 'They hold your target. Stay on the wheel. In the easy parts they wait for you.', jumps = 'They jump first. Get back to the wheel before the time is up. Then you both roll easy.';

/** The words of a workout: `tag` and `recipe` say what it is, `why` what it is good for, and `leader` what the rider ahead does in it. */
export const WORDS: Record<WorkoutId, { name: string; why: string; tag(plan: Plan): string; recipe(plan: Plan): string; leader(plan: Plan): string }> = {
    light: { name: 'Long and light', why: 'Hours like this are most of what good riders do.', tag: () => 'One pace, start to end', recipe: plan => `Ride at ${first(plan)} or less. If you can still sing, it is right.`, leader: plan => `They ride at ${first(plan)}. Sit on their wheel. If you have to brake, you ride too hard.` },
    spark: { name: 'Light with sprints', why: 'Keeps your snap, and tires you little more than a light ride.', tag: plan => `${times(plan)} on the way`, recipe: plan => `Ride at ${first(plan)}. Sprint for ${spanText(plan.numbers.seconds)}, ${plan.numbers.rounds === 1 ? 'once' : `${plan.numbers.rounds} times`}.`, leader: () => 'They ride easy with you. Now and then they jump. Get back to the wheel before the sprint is over.' },
    blocks: { name: 'Long blocks', why: 'More time near your limit than you could hold in one go.', tag: times, recipe: rounds, leader: () => holds },
    waves: { name: 'Over and under', why: 'You learn to recover while you push.', tag: times, recipe: plan => `${times(plan)}: 2\u00a0min at ${first(plan)}, 1\u00a0min at ${watts(Math.max(...work(plan)))}, and again.`, leader: () => 'They surge each third minute. Go with them, and recover on the wheel.' },
    eights: { name: 'Eights', why: 'Long enough to count, short enough to hold.', tag: times, recipe: rounds, leader: () => holds },
    thirty: { name: 'Thirty, fifteen', why: 'The tiny breaks let you stay at a high effort for longer.', tag: () => '30\u00a0s on, 15\u00a0s off', recipe: plan => `30\u00a0s at ${first(plan)}, 15\u00a0s easy, 13 times. ${plan.numbers.rounds === 1 ? 'Once.' : `${plan.numbers.rounds} rounds${between(plan, ' with ')}.`}`, leader: () => holds },
    short: { name: 'Short and sharp', why: 'Full rest, so that each one is fast.', tag: times, recipe: rounds, leader: () => jumps },
    long: { name: 'Long sprints', why: 'A few minutes of work that you feel for a day.', tag: times, recipe: rounds, leader: () => jumps },
    pyramid: { name: 'Pyramid', why: 'No two rounds in a row are the same, so it goes by fast.', tag: plan => steps(plan.numbers.top).join(' '), recipe: plan => `1 to ${plan.numbers.top}\u00a0min and back down, at ${Math.min(...work(plan))} to ${watts(Math.max(...work(plan)))}${between(plan)}.`, leader: () => 'They change the pace each round, so you never have to look up the next target.' },
    tired: { name: 'Tired sprints', why: 'For the last ramp of a long day.', tag: ({ numbers }) => `${numbers.top} × ${spanText(numbers.seconds)}, ${numbers.rounds} × 20\u00a0s`, recipe: plan => `${plan.numbers.top} × ${spanText(plan.numbers.seconds)} at ${first(plan)}. Then ${plan.numbers.rounds === 1 ? 'one sprint' : `${plan.numbers.rounds} sprints`} of 20\u00a0s on those legs.`, leader: () => 'They hold your target in the blocks. Then they jump, and you get back to the wheel.' },
    ramp: { name: 'Ramp test', why: 'Short, and you need no plan. The best first test.', tag: () => 'Up each minute', recipe: plan => `About ${watts(Math.round(0.08 * plan.ftp / 5) * 5)} more each minute until you stop.`, leader: () => 'They go harder each minute. When they ride away from you, you have your result.' },
    twenty: { name: 'Twenty minutes', why: 'More tiring, but close to a real long climb.', tag: () => 'As hard as you can', recipe: () => 'Warm up, then ride 20\u00a0minutes as hard as you can hold.', leader: plan => `They hold ${watts(plan.parts.find(part => part.round)!.watts)}, a little over your threshold. Stay with them to the end and you got stronger.` },
};

/** "4 min", "1:30 min", "45 s". */
export function spanText(seconds: number): string {
    if (seconds < 60) return `${seconds}\u00a0s`;
    return `${seconds % 60 ? clockText(seconds) : seconds / 60}\u00a0min`;
}

/** "35 min", "1h 5m". */
export const wholeText = (seconds: number): string => (minutes => minutes < 60 ? `${minutes}\u00a0min` : formatMinutes(minutes))(Math.round(seconds / 60));

/** How long a workout takes that the rider's own numbers made longer than the time for it, in seconds. */
export function overrun({ parts }: Plan, minutes: number): number | undefined {
    const whole = parts.reduce((sum, part) => sum + part.seconds, 0);
    return whole > minutes * 60 + OVER_S ? whole : undefined;
}

/** "3:05", "1:02:40". */
export function clockText(seconds: number): string {
    const whole = Math.floor(seconds), two = (n: number) => String(n).padStart(2, '0'), hours = Math.floor(whole / 3600);
    return `${hours ? `${hours}:${two(Math.floor(whole / 60) % 60)}` : Math.floor(whole / 60)}:${two(whole % 60)}`;
}

export const zoneColour = (effort: Effort): string => `var(--zone-${EFFORTS.indexOf(effort) + 1})`;
/** The colour of text on a zone's colour: the darkest zone of each look takes white. */
export const onZone = (effort: Effort, dark: boolean): string => effort === (dark ? 'rest' : 'out') ? '#fff' : '#1c1b14';

/** The parts of a workout as bars in a box, one path for each effort: wide as they are long, high as they are hard. */
export function bars({ parts, ftp }: Plan, width: number, height: number): { effort: Effort; path: string }[] {
    const whole = parts.reduce((sum, part) => sum + part.seconds, 0), high = (watts: number) => Math.min(1.5, watts / ftp), most = Math.max(1.25, ...parts.map(part => high(part.watts))), paths = new Map<Effort, string>();
    let at = 0;
    for (const { seconds, watts, effort } of parts) {
        const from = at / whole * width, wide = Math.max(0.6, seconds / whole * width);
        paths.set(effort, `${paths.get(effort) ?? ''}M${from.toFixed(1)} ${height}v${(-high(watts) / most * height).toFixed(1)}h${wide.toFixed(1)}V${height}z`);
        at += seconds;
    }
    return [...paths].map(([effort, path]) => ({ effort, path }));
}

/** The numbers, from 1, of the rounds that go steeply downhill. */
export function downhill(stretches: readonly Pick<Stretch, 'round' | 'from' | 'to'>[], grade: (metres: number) => number): number[] {
    const found = new Map<number, { all: number; down: number }>();
    for (const { round, from, to } of stretches) {
        if (!round) continue;
        const count = Math.max(1, Math.round((to - from) / DOWN_STEP_M)), sum = found.get(round) ?? { all: 0, down: 0 };
        for (let k = 0; k < count; k++) if (grade(from + (k + 0.5) * (to - from) / count) <= DOWN_GRADE) sum.down += (to - from) / count;
        sum.all += to - from;
        found.set(round, sum);
    }
    return [...found].filter(([, { all, down }]) => down / all >= DOWN_SHARE).map(([round]) => round);
}

/** "Round 3", "Rounds 3 and 4", "Rounds 2, 3 and 4". */
export function roundsText(numbers: readonly number[]): string {
    const last = numbers.at(-1);
    return numbers.length < 2 ? `Round ${last}` : `Rounds ${numbers.slice(0, -1).join(', ')} and ${last}`;
}

/** What the display shows: a hard or an easy part, the count before one, or a round that has just ended, which a test has not. */
export interface Moment {
    kind: 'work' | 'rest' | 'ready' | 'done';
    effort: Effort;
    label: string;
    /** The large number: the target, or what the rider held in the round that is done. Undefined in an easy part. */
    watts?: number;
    /** The seconds that are left, and the share of a rest that is. */
    left: number; rest: number;
    /** The rider does what the part asks for. */
    on: boolean;
    /** The target is the most, and not what to hold. */
    limit: boolean;
    round: number;
    /** The share of the round that is done, from 0 to 1. */
    share: number;
}

export function moment({ plan, part, done, left, on, rounds, gap }: Training, watts: number): Moment {
    const { parts } = plan, now = parts[part], next = parts[part + 1], before = parts[part - 1], works = now.effort !== 'rest', limit = isLimit(plan, now);
    // A round that the rider skipped without a turn of the pedals has no watts to show.
    const held = before?.round ? rounds.find(({ number }) => number === before.round) : undefined;
    const kind = left <= COUNT_S && next && next.effort !== 'rest' && (!works || limit && next.effort === 'out') ? 'ready' : works ? 'work' : !plan.test && held && before.round !== now.round && done < DONE_S && now.seconds >= TINY_S ? 'done' : 'rest';
    const shown = kind === 'ready' ? next : kind === 'done' ? before : now, off = Math.round(watts - now.watts), much = Math.max(5, Math.round(Math.abs(off) / 5) * 5);
    const last = Math.max(0, ...parts.slice(0, part + 1).map(({ round }) => round)), round = shown.round || last;
    const length = (of: readonly Part[]) => of.reduce((sum, one) => sum + (one.round === now.round ? one.seconds : 0), 0);
    const share = kind === 'ready' && shown.round !== now.round ? 0 : now.round ? (length(parts.slice(0, part)) + done) / length(parts) : 1;
    const label = kind === 'ready' ? shown.round === plan.rounds && shown.round !== now.round && plan.rounds > 1 ? 'Last one. Get ready' : 'Get ready'
        : kind === 'done' ? plan.rounds > 1 ? `Round ${round} done. You held` : 'You held' : kind === 'rest' ? 'Roll easy'
        : !limit && done < FRESH_S && before && before.effort !== now.effort ? 'Go'
        : isSprint(plan, now) && gap !== undefined && gap > LOST_M ? `${Math.round(gap)} m to the wheel`
        : on ? limit ? 'Nice and easy' : 'Hold it' : `${much} W ${off < 0 ? 'more' : 'less'}`;
    return { kind, effort: shown.effort === 'rest' ? 'easy' : shown.effort, label, watts: kind === 'rest' ? undefined : kind === 'done' ? held && Math.round(held.joules / held.seconds) : shown.watts, left, rest: left / now.seconds, on, limit, round, share: Math.min(1, share) };
}

/** The words after a ride: how far the rider came, and what it was worth. `used` is a threshold power that the rider may take in place of `known`. */
export function result({ plan, rounds, tally, threshold }: Training, known?: number): { title: string; text: string; used?: number } {
    const full = rounds.filter(round => !isCut(round)).length, used = plan.test && threshold && threshold > 0.5 * plan.ftp ? threshold : undefined;
    const title = plan.id === 'ramp' ? `${full} ${full === 1 ? 'minute' : 'minutes'} up the ramp` : plan.id === 'twenty' ? full ? 'Twenty minutes done' : 'Test not finished' : plan.id === 'light' ? 'An easy ride, kept easy' : full >= plan.rounds ? plan.rounds > 1 ? `All ${plan.rounds} rounds done` : 'The round is done' : `${full} of ${plan.rounds} rounds done`;
    if (plan.test) return { title, used, text: used ? `That puts your threshold at ${watts(used)}.${known ? ` It was ${watts(known)}.` : ''}` : 'Too short to tell your threshold.' };
    const sprints = plan.parts.some(part => isSprint(plan, part));
    const text = tally && sprints && tally.sprints ? `You got back to the wheel in ${tally.back} of ${tally.sprints} sprints.`
        : tally && tally.work > 60 ? `You stayed on the wheel for ${Math.round(tally.kept / 60)} of ${Math.round(tally.work / 60)} minutes.` : WORDS[plan.id].why;
    return { title, text };
}

/** Whether the rider left a round before its end. */
export const isCut = ({ seconds, asked }: Round): boolean => seconds < asked * 0.98;
/** Where the watts stand against the target. */
export const against = (watts: number, target: number): 'under' | 'on' | 'over' => watts < target * (1 - ON) ? 'under' : watts > target * (1 + ON) ? 'over' : 'on';
