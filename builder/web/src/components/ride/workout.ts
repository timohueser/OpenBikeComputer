/** What the ride's cards say of a workout: its lengths in words, and how a hard stretch lies and went. */
import { formatDistance, formatMinutes } from '../../lib/settings/format';
import { settings } from '../../lib/settings/settings.svelte';
import type { Round, Span, Stretch, Workout } from '../../lib/trailview/ride/intervals';

/** A rider within this share of the target is on it. */
export const ON = 0.05;
/** A hard stretch is steeply downhill when this share of it falls at this grade in percent or more: there the trainer cannot hold a rider back. */
const DOWN_GRADE = -3, DOWN_SHARE = 0.3, DOWN_STEP_M = 25;

/** "4 min", "1:30 min", "45 s", "1.0 km". */
export function spanText({ in: unit, much }: Span): string {
    if (unit === 'm') return settings.units === 'km' && much % 1000 === 0 ? `${much / 1000}\u00a0km` : formatDistance(much);
    if (much < 60 && much > 0) return `${much}\u00a0s`;
    return `${much % 60 ? `${Math.floor(much / 60)}:${String(much % 60).padStart(2, '0')}` : much / 60}\u00a0min`;
}

/** "35 min", "1h 5m". */
export const wholeText = (seconds: number): string => (minutes => minutes < 60 ? `${minutes}\u00a0min` : formatMinutes(minutes))(Math.round(seconds / 60));

/** "3:05", "1:02:40". */
export function clockText(seconds: number): string {
    const whole = Math.floor(seconds), two = (n: number) => String(n).padStart(2, '0'), hours = Math.floor(whole / 3600);
    return `${hours ? `${hours}:${two(Math.floor(whole / 60) % 60)}` : Math.floor(whole / 60)}:${two(whole % 60)}`;
}

export const sameWorkout = (a: Workout, b: Workout): boolean => JSON.stringify([a.warm, a.rounds, a.hard, a.share, a.rest]) === JSON.stringify([b.warm, b.rounds, b.hard, b.share, b.rest]);

/** The numbers, from 1, of the hard stretches that go steeply downhill. */
export function downhill(stretches: readonly Stretch[], grade: (metres: number) => number): number[] {
    return stretches.flatMap(({ from, to }, i) => {
        const count = Math.max(1, Math.round((to - from) / DOWN_STEP_M));
        const down = Array.from({ length: count }, (_, k) => grade(from + (k + 0.5) * (to - from) / count)).filter(percent => percent <= DOWN_GRADE).length;
        return down / count >= DOWN_SHARE ? [i + 1] : [];
    });
}

/** "Round 3", "Rounds 3 and 4", "Rounds 2, 3 and 4". */
export function roundsText(numbers: readonly number[]): string {
    const last = numbers.at(-1);
    return numbers.length < 2 ? `Round ${last}` : `Rounds ${numbers.slice(0, -1).join(', ')} and ${last}`;
}

/** Where the route ends when it ends before the workout does: in a hard stretch or before one, with its number from 1. */
export function endsEarly(stretches: readonly Stretch[], rounds: number, end: number, length: number): { round: number; inside: boolean } | undefined {
    const inside = !!stretches.length && stretches.at(-1)!.to >= length - 1;
    if (end < length - 1 && stretches.length >= rounds) return undefined;
    return inside ? { round: stretches.length, inside } : stretches.length < rounds ? { round: stretches.length + 1, inside } : undefined;
}

/** Where the watts stand against the target. */
export const against = (watts: number, target: number): 'under' | 'on' | 'over' => watts < target * (1 - ON) ? 'under' : watts > target * (1 + ON) ? 'over' : 'on';

/** The mean watts of a hard stretch, and whether the rider left it before its end. */
export function roundResult({ seconds, metres, joules }: Round, hard: Span): { watts: number; cut: boolean } {
    return { watts: seconds > 0 ? joules / seconds : 0, cut: (hard.in === 's' ? seconds : metres) < hard.much * 0.98 };
}

/** The colour of text on a zone's colour: the darkest zone of each look takes white. */
export const onZone = (zone: number, dark: boolean): string => zone === (dark ? 0 : 4) ? '#fff' : '#1c1b14';
