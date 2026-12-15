/** mulberry32: seeded, so a red run names its case. */
export function seededRandom(seed: number): () => number {
    let s = seed;
    return () => {
        s = (s + 0x6d2b_79f5) | 0;
        let t = Math.imul(s ^ (s >>> 15), 1 | s);
        t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
        return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296;
    };
}
