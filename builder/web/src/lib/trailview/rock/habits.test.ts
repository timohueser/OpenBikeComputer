import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import type { Vocabulary } from '../rules/regions';
import { HABIT_OF } from './habits';

it('gives a habit only to lithologies of the vocabulary', () => {
    // A name that the vocabulary lacks would leave its rock in beds without a word.
    const vocabulary: Vocabulary = JSON.parse(readFileSync(new URL('../../../../../../data/trailview/materials.json', import.meta.url), 'utf8'));
    const known = vocabulary.lithologies.map(({ id }) => id);
    expect(Object.keys(HABIT_OF).filter(id => !known.includes(id))).toEqual([]);
});
