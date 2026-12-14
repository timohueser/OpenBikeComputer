/**
 * One update check per page.
 *
 * The check runs on {@link FirmwareCheck.ensure}, and **nothing calls it until a device is
 * connected**: with nothing to compare against, a request buys the visitor nothing and costs them a
 * connection to a host they did not ask to talk to.
 */

import { fetchFirmwareRelease, type FirmwareRelease } from "./release";

export class FirmwareCheck {
    /** The published release. Null both before the check has run and when nothing is published. */
    release = $state<FirmwareRelease | null>(null);
    /** The check could not be made sense of: unreachable, or a manifest that parsed as nothing. A
     *  404 is not this — that is the ordinary "nothing published yet" answer. */
    failed = $state(false);

    private started: Promise<void> | null = null;

    /**
     * Make the check, at most once per page — later callers await the first one's promise.
     *
     * **Only ever called with a device connected.** The options exist for the tests and for nothing
     * else; the app calls this with no arguments.
     */
    ensure(options: { url?: string; fetch?: typeof globalThis.fetch } = {}): Promise<void> {
        this.started ??= this.run(options);
        return this.started;
    }

    private async run(options: { url?: string; fetch?: typeof globalThis.fetch }): Promise<void> {
        try {
            this.release = await fetchFirmwareRelease(options);
        } catch {
            this.failed = true;
        }
    }
}

/** The one check the app makes. */
export const firmwareCheck = new FirmwareCheck();
