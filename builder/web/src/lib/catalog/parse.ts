// Primitive validators shared by the root and satellite document parsers.

/** A catalog document this consumer refuses whole. */
export class CatalogFormatError extends Error {
    constructor(message: string) {
        super(message);
        this.name = "CatalogFormatError";
    }
}

export type Obj = Record<string, unknown>;

/** Kebab id, as the catalog spec spells every id it constrains. */
export const KEBAB = /^[a-z0-9]+(-[a-z0-9]+)*$/;
/** Slash-separated region / extract id. */
export const PATH_ID = /^[a-z0-9]+(-[a-z0-9]+)*(\/[a-z0-9]+(-[a-z0-9]+)*)*$/;
export const SHA256 = /^[0-9a-f]{64}$/;
export const DATE = /^\d{4}-\d{2}-\d{2}$/;

export function fail(what: string): never {
    throw new CatalogFormatError(what);
}

export function obj(v: unknown, where: string): Obj {
    if (typeof v !== "object" || v === null || Array.isArray(v)) fail(`${where}: expected an object`);
    return v as Obj;
}

export function arr(v: unknown, where: string): unknown[] {
    if (!Array.isArray(v)) fail(`${where}: expected an array`);
    return v;
}

export function str(o: Obj, key: string, where: string, pattern?: RegExp): string {
    const v = o[key];
    if (typeof v !== "string" || v.length === 0) fail(`${where}: ${key} must be a non-empty string`);
    if (pattern && !pattern.test(v)) fail(`${where}: ${key} is malformed (${JSON.stringify(v)})`);
    return v;
}

export function int(o: Obj, key: string, where: string, min = 0, max = Number.MAX_SAFE_INTEGER): number {
    const v = o[key];
    if (typeof v !== "number" || !Number.isInteger(v) || v < min || v > max) {
        fail(`${where}: ${key} must be an integer in ${min}..=${max}`);
    }
    return v as number;
}

export function oneOf<T extends string>(o: Obj, key: string, where: string, allowed: readonly T[]): T {
    const v = o[key];
    if (typeof v !== "string" || !allowed.includes(v as T)) {
        fail(`${where}: ${key} must be one of ${allowed.join(", ")}`);
    }
    return v as T;
}

export function bool(o: Obj, key: string, where: string): boolean {
    const v = o[key];
    if (typeof v !== "boolean") fail(`${where}: ${key} must be a boolean`);
    return v;
}

/** An optional string that may also be spelled as an explicit `null`; both mean
 *  absent, which is how the generator writes "no parent". */
export function optionalStr(o: Obj, key: string, where: string, pattern?: RegExp): string | null {
    if (o[key] === undefined || o[key] === null) return null;
    return str(o, key, where, pattern);
}

/** A calendar date that exists: `2026-02-30` and `2023-02-29` are rejected. */
export function realDate(spelling: string, where: string): void {
    const [y, m, d] = spelling.slice(0, 10).split("-").map(Number);
    const probe = new Date(Date.UTC(y, m - 1, d));
    if (probe.getUTCFullYear() !== y || probe.getUTCMonth() !== m - 1 || probe.getUTCDate() !== d) {
        fail(`${where}: ${spelling} is not a real date`);
    }
}

/** Whole body in, parsed tree out. A document is read entire and parsed as one JSON
 *  value, because JSON is self-delimiting and no proper prefix of a valid document
 *  parses. Nothing incremental, ever. */
export function json(body: string, where: string): unknown {
    try {
        return JSON.parse(body);
    } catch (e) {
        fail(`${where}: not a JSON document: ${e instanceof Error ? e.message : String(e)}`);
    }
}

/**
 * A `{ "<kebab id>": integer }` map, as `bytes_by_band` and `cell_count` are.
 *
 * Null-prototype, because the keys are band ids from a document and
 * `"constructor"` is a perfectly legal kebab id. On an ordinary object literal
 * `bytesByBand["constructor"]` would answer with a *function* for a band the
 * document never mentioned, and `?? 0` does not catch a function — the price of
 * that band would come out as `NaN` and take the total with it.
 */
export function intMap(v: unknown, where: string): Record<string, number> {
    const o = obj(v, where);
    const out: Record<string, number> = Object.create(null);
    for (const key of Object.keys(o)) {
        if (!KEBAB.test(key)) fail(`${where}: ${JSON.stringify(key)} is not a band id`);
        out[key] = int(o, key, where, 0);
    }
    return out;
}
