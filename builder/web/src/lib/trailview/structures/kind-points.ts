import type { Instances } from '../instances/instances';
import type { ModelFiles } from '../instances/model-files';
import type { Anchor } from '../frame/space';
import type { Ground } from '../ground/ground';
import { streets } from '../models/streets';
import { CENTRE, PAVING, STREET_KINDS } from '../roads/frontages';
import { f16, Points, POINT_WORDS } from '../instances/points';
import { KINDS, POINT_MODELS } from '../kinds';
import { poolWords } from './light-pools';

/** Points of the kinds on the GPU at most. */
const CAPACITY = 2 ** 15;

/** Spare travel between uploads of the planted beds. */
const TRAVEL_M = 100;
const models = new Map(Object.entries(streets).map(([key, spec]) => [key, { index: POINT_MODELS.indexOf('road/' + key), height: f16(spec.height), reach: spec.reach }]));
const FURTHEST_M = Math.max(...Object.values(streets).map(model => model.reach)) + TRAVEL_M;

/**
 * The models on the surface of the kinds: their models in the instances, in the order of POINT_MODELS, from the objects
 * file (models/model-file.ts), and the points of the drawn nodes in one pool.
 */
export class KindPoints {
    private readonly pool: Points;
    private readonly first?: number;
    private centre?: Anchor;
    private revision = -1;
    private lists: Uint32Array[] = [];
    /** The light of each model, in the order of POINT_MODELS. */
    private readonly lightOf = [...KINDS].flatMap(([, kind]) => Object.keys(kind.models ?? {}).map(model => kind.lights?.[model]));
    /** The pools of light of the points, as light-pools.ts takes them. */
    lights = new Uint32Array(0);
    lawns = new Uint32Array(512);
    constructor(instances: Instances, private readonly files: ModelFiles) {
        const { objects } = files.models, first = instances.add(...objects.points.map(() => ({ tiers: [] })));
        this.first = first;
        this.pool = new Points(instances, CAPACITY);
        void files.load(objects.file).then(models => {
            if (first === undefined || !models) return;
            objects.points.forEach(({ until, casts }, k) => {
                const { tiers, shape } = models[objects.rocks + k];
                instances.replace(first + k, { tiers: tiers.map((mesh, t) => ({ mesh, until: until[t] })), shape, casts });
            });
        });
    }

    /** Whether the models have arrived, or failed. */
    get idle(): boolean {
        return this.files.done(this.files.models.objects.file);
    }

    /** The points of the drawn nodes' kinds, each list as `packPoints` packs it; a new set of lists replaces the pool's points. */
    update(lists: Uint32Array[], ground: Ground, eye: Anchor): void {
        const first = this.first, [ex, ey] = eye.whole;
        const near = this.centre && Math.hypot(ex - this.centre.whole[0], ey - this.centre.whole[1]) * eye.unit < TRAVEL_M;
        if (first === undefined || (near && this.revision === ground.changes && lists.length === this.lists.length && lists.every((list, i) => list === this.lists[i]))) return;
        this.centre = eye;
        this.lists = lists;
        this.revision = ground.changes;
        const out = new Uint32Array(lists.reduce((n, list) => n + list.length, 0));
        const lawns = new Uint32Array(512);
        let at = 0;
        // All mapped points take priority over generated scenery when the pool fills.
        for (const list of lists) for (let k = 0; k < list.length; k += POINT_WORDS) {
            if ((list[k + 2] & 0xffff) >= PAVING) continue;
            for (let j = 0; j < POINT_WORDS; j++) out[at++] = list[k + j];
        }
        for (const list of lists) for (let k = 0; k < list.length && at < CAPACITY * POINT_WORDS; k += POINT_WORDS) {
            const site = list[k + 2] & 0xffff;
            if (site < PAVING) continue;
            const x = list[k], y = list[k + 1];
            const distance = Math.hypot(x - ex, y - ey) * eye.unit;
            if (distance > FURTHEST_M) continue;
            const names = ground.regionAt(x, y)?.streets?.[STREET_KINDS[site - PAVING]];
            if (!names?.length) continue;
            const seed = site === CENTRE ? (Math.imul(x, 73856093) ^ Math.imul(y, 19349663)) >>> 0 : list[k + 2] >>> 24;
            const model = models.get(names[seed % names.length]);
            if (!model || model.index < 0 || distance > model.reach + TRAVEL_M) continue;
            out[at++] = x;
            out[at++] = y;
            out[at++] = (list[k + 2] & 0xff0000) | model.index | ((80 + seed % 96) << 24);
            // The high byte without a beside distance marks a bed or an entrance in points.wgsl.
            out[at++] = site === PAVING ? (list[k + 3] & 0xffff) | (0x200 << 16) : model.height | (0x100 << 16);
            // The plant grid reaches 60 m. Only mark yards within that reach plus the spare travel and half a yard.
            if (site === PAVING && distance < 60 + TRAVEL_M + 10) {
                for (let j = (y >> 7) - 3; j <= (y >> 7) + 3; j++) for (let i = (x >> 7) - 3; i <= (x >> 7) + 3; i++)
                    lawns[(j & 127) * 4 + ((i & 127) >> 5)] |= 1 << (i & 31);
            }
        }
        // A point's model is its number in POINT_MODELS: the instances number them from `first`.
        const lights: number[] = [], ints = new Int32Array(out.buffer);
        for (let i = 2; i < at; i += POINT_WORDS) {
            // The pool draws CAPACITY points at most: a point that it leaves out sheds no light either.
            const light = i < CAPACITY * POINT_WORDS ? this.lightOf[out[i] & 0xffff] : undefined;
            if (light) lights.push(...poolWords(ints[i - 2], ints[i - 1], (out[i] >> 16) & 255, light));
            out[i] = (out[i] & 0xffff0000) | ((out[i] & 0xffff) + first);
        }
        this.lawns = lawns;
        this.lights = new Uint32Array(lights);
        this.pool.write(out.subarray(0, at));
    }
}
