/**
 * The habit of each lithology: how its rock breaks on a wall, as its picture (picture-make.wgsl) and the strength of
 * that picture's light (GRAINS of picture.wgsl). The ground's rules carry it to the GPU beside the lithology's hardness
 * (ground/rules.ts).
 */
const HABITS = ['bedded', 'massive', 'flaky', 'columnar', 'soft', 'chalk'] as const;

/** The lithologies of `materials.json` whose rock does not break in beds. */
export const HABIT_OF: Partial<Record<string, (typeof HABITS)[number]>> = {
    granite: 'massive',
    'schist-slate-shale': 'flaky',
    'basalt-lava': 'columnar', 'felsic-lava': 'columnar', 'lava-flow': 'columnar', dolerite: 'columnar',
    'marl-clay': 'soft', gypsum: 'soft', 'cinder-scoria': 'soft', pumice: 'soft', tuff: 'soft', 'alluvium-colluvium': 'soft', 'variegated-marl': 'soft',
    chalk: 'chalk',
};

/** The habit of a lithology of `materials.json`; rock that names none breaks in beds. */
export function habitOf(lithology: string): number {
    return HABITS.indexOf(HABIT_OF[lithology] ?? 'bedded');
}
