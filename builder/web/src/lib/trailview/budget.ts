/** The device class of a view, chosen once. The development page chooses explicitly (`tierOf` of view.ts). */
export type Tier = 'desktop' | 'phone';

/** Use the smaller pools on touch-first devices and where the browser reports at most 4 GiB of RAM. */
export function plannerTier(): Tier {
    const { deviceMemory } = navigator as Navigator & { deviceMemory?: number };
    return matchMedia('(pointer: coarse)').matches || (deviceMemory !== undefined && deviceMemory <= 4) ? 'phone' : 'desktop';
}

export interface Budget {
    /** Pixel area of the interactive canvas at most. A still has its own output size. */
    outputPixels: number;
    /** The frames per second that the engine draws while the view moves. */
    frameRate: number;
    /** The share of the terrain's page pools, 0 to 1, after the feature masks take theirs. */
    terrainShare: number;
    /** The ground look's pages: whole layers of 16. */
    groundPages: number;
    /** Loads in flight at most: terrain tiles, ground tiles, house tiles, stamp jobs of each stamp worker, canopy tiles, tree model files. */
    loads: { terrain: number; ground: number; houses: number; stamps: number; canopy: number; models: number };
    /**
     * Byte caps in MiB. They are not hard limits: a decode in flight stays, a stamp worker keeps the tiles that a
     * view wants past its cap, and the page keeps the stamped nodes that the last frame read. Worker caps: the decoded
     * images of each ground worker, the feature tiles of each stamp worker and of the house worker, and the heap of a plan
     * worker, past which it starts again. Main page caps: the stamped nodes, the records of the plan's debug draw
     * (`plan=faces`), and the encoded bodies of the terrain tiles, of the feature tiles and of each ground archive.
     */
    caps: {
        groundDecode: number; stamp: number; house: number; planHeap: number;
        nodes: number; debugRecords: number; terrainBodies: number; featureBodies: number; groundBodies: number;
    };
    /** The plan workers of the ground plan. */
    planWorkers: number;
    /**
     * The cells whose builds run or wait with their inputs (terrain/model.ts). The desktop's are the eye's cell and its eight
     * neighbours: the eye view waits for them, so their inputs load at once and not one by one behind the builds.
     */
    planAsks: number;
    /** The stamp workers (terrain/stamps.ts), each with feature tiles of its own. */
    stampWorkers: number;
    /** The pages per frame that draw their ways as strokes (terrain/strokes.ts): the tiles of the stroke atlas, a square number. */
    strokeTiles: number;
    /**
     * The MiB of the records texture (terrain/model.ts): the nearest cells' blocks, a whole number of rows of 16 KiB. The
     * phone's holds the cells that its 32 MiB held before each cell's far block took rows too.
     */
    recordsMb: number;
    /**
     * The terrain's CDLOD range in node sizes, and its morph band in levels of log2 distance (`cdlod` of lod.ts). Below the
     * least, a node can reach past the morph band of its parent's level, and neighbours would not meet (lod.test.ts); a
     * narrower band lets them meet at a lower least. Above the most, a level leaves its LOD map window.
     */
    lod: { least: number; most: number; morph: number };
}

export const MiB = 2 ** 20;

/** Cap the pixel ratio along both axes together. CSS coordinates for controls and picks stay unchanged. */
export function canvasSize(width: number, height: number, dpr: number, { outputPixels: pixels }: Pick<Budget, 'outputPixels'>): [number, number] {
    const ratio = Math.min(dpr, 2);
    const w = Math.max(1, Math.round(width * ratio)), h = Math.max(1, Math.round(height * ratio));
    if (w * h <= pixels) return [w, h];
    const scale = Math.sqrt(pixels / (w * h));
    return [Math.max(1, Math.floor(w * scale)), Math.max(1, Math.floor(h * scale))];
}

/**
 * The output caps preserve flight.mjs's desktop frame and an iPhone 13's 390 × 844 CSS pixels at the 2× limit.
 * The desktop's canopy loads are the 3 × 3 tiles about the eye at once. An iPhone 13 does not load a view with more
 * than 64 ground pages. The phone's least and most range are equal: its range does not follow the render size
 * (`bestRange` of terrain.ts), and no quality step lowers it.
 */
export const BUDGETS: Record<Tier, Budget> = {
    desktop: {
        outputPixels: 2560 * 1600,
        frameRate: 60, terrainShare: 1, groundPages: 192, loads: { terrain: 6, ground: 4, houses: 6, stamps: 8, canopy: 9, models: 6 },
        caps: { groundDecode: 96, stamp: 48, house: 32, planHeap: 55, nodes: 64, debugRecords: 32, terrainBodies: 64, featureBodies: 32, groundBodies: 16 },
        planWorkers: 2, planAsks: 9, stampWorkers: 3, strokeTiles: 16, recordsMb: 64,
        lod: { least: 4.6, most: 8, morph: 0.3 },
    },
    phone: {
        outputPixels: 780 * 1688,
        frameRate: 30, terrainShare: 0.5, groundPages: 64, loads: { terrain: 3, ground: 2, houses: 3, stamps: 4, canopy: 5, models: 3 },
        caps: { groundDecode: 16, stamp: 24, house: 16, planHeap: 40, nodes: 24, debugRecords: 16, terrainBodies: 16, featureBodies: 8, groundBodies: 2 },
        planWorkers: 1, planAsks: 2, stampWorkers: 1, strokeTiles: 4, recordsMb: 34,
        lod: { least: 3.7, most: 3.7, morph: 0.15 },
    },
};

/**
 * The phone's byte caps added up, in MiB. The owner chose the phone's caps so that the page stays under 896 MiB on an
 * iPhone 13: iOS ends a page there at about 1,408 MiB, and a load keeps 512 MiB of headroom. A change that raises a cap
 * raises this sum and says why; the phone runs measure the memory that the caps leave. The stamped nodes can pass their
 * cap (`nodes`) by the nodes that one frame reads (terrain/stamps.ts).
 */
export const PHONE_CAPS = 188;
