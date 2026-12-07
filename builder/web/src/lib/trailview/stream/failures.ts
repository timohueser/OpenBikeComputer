/** Milliseconds before a failed part loads again: the first wait, doubled per failure up to the last. Chosen so a short outage heals in seconds and a lasting one costs a request a minute. */
const RETRY_MS = 2000, RETRY_MAX_MS = 60_000;

/**
 * The parts, such as tiles, whose load failed, by name. A failed part waits, longer after each failure, then `wake`
 * asks for a frame, which loads it again if it still wants it. A failed request enters; an absent part and a load that
 * the engine's stop ended do not.
 */
export class Failures {
    private readonly parts = new Map<string, { count: number; until: number }>();

    constructor(private readonly wake: () => void) {}

    /** Whether a part waits after a failure. */
    waits(name: string): boolean {
        // A frame asks this of every part that it wants.
        if (!this.parts.size) return false;
        return (this.parts.get(name)?.until ?? 0) > Date.now();
    }

    failed(name: string): void {
        const count = (this.parts.get(name)?.count ?? 0) + 1, wait = Math.min(RETRY_MAX_MS, RETRY_MS * 2 ** (count - 1));
        this.parts.set(name, { count, until: Date.now() + wait });
        setTimeout(this.wake, wait);
    }

    /** Whether a part failed and has not arrived since. */
    has(name: string): boolean {
        return this.parts.has(name);
    }

    /** A part arrived, or is known absent; whether it had failed. */
    arrived(name: string): boolean {
        return this.parts.delete(name);
    }
}
