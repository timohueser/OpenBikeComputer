<script lang="ts">
    import { onMount } from 'svelte';
    import { Sha256 } from '../../lib/core/hash';
    import { stageFirmware } from '../../lib/device/write';
    import { firmwareCheck } from '../../lib/firmware/check.svelte';
    import { updateStatus } from '../../lib/firmware/release';
    import { DeviceError, type FlatStoreClient } from '../../lib/usb/client';

    /** The value and the action of the row Software. Transfers do not queue: `busy` says that a sync uses the client, and
     * `working` that this row does. */
    let { client, running, busy, working = $bindable(false), notice, report }: {
        client: FlatStoreClient; running: string | null; busy: boolean; working?: boolean;
        notice: string | null; report: (version: string, text: string | null) => void;
    } = $props();

    // The check asks the update host only while a device is connected; this row shows only then.
    onMount(() => void firmwareCheck.ensure());

    const release = $derived(firmwareCheck.release);
    const status = $derived(updateStatus(running, release?.version ?? null));
    let step = $state<string | null>(null);

    /** The two steps of the update: the package goes to the card, then the device is asked to install it. Only the
     * answer of the device says that it installs. */
    async function update() {
        const target = release;
        if (!target || step) return;
        const link = client;
        const publish = report;
        working = true;
        publish(target.version, null);
        const controller = new AbortController();
        const ctx = { signal: controller.signal, cancel: (reason?: unknown) => controller.abort(reason), phase: () => {}, progress: () => {} };
        let staged = false;
        try {
            step = `Sending version ${target.version} to the device`;
            const response = await fetch(target.url, { credentials: 'omit' });
            if (!response.ok) throw new Error(`The update could not be downloaded (HTTP ${response.status}).`);
            const bytes = new Uint8Array(await response.arrayBuffer());
            if (bytes.length !== target.bytes || Sha256.hex(bytes) !== target.sha256) throw new Error('The downloaded update failed its check. Nothing went to the device.');
            const { result } = await stageFirmware(link, bytes, ctx);
            staged = true;
            step = 'Asking the device to install it';
            await link.requestInstall(result);
            publish(target.version, `Confirm version ${target.version} on the device to install it.`);
        } catch (cause) {
            // The upload itself can also be refused with `rejected`: then the package is not on the card.
            publish(target.version, staged && cause instanceof DeviceError && cause.code === 'rejected'
                ? `The device refused to install version ${target.version}. The update is on its memory card, and the device runs version ${running} as before.`
                : cause instanceof Error ? cause.message : String(cause));
        } finally {
            step = null;
            working = false;
        }
    }
</script>

<div>
    {#if status === 'available' && release}
        <p>Version {release.version} is ready</p>
        <p class="second">The device has version {running}</p>
    {:else if status === 'current'}
        <p>Version {running} · Up to date</p>
    {:else if status === 'unknown' && running}
        <p>Development build <span class="mono">{running}</span></p>
        <p class="second">Automatic updates are paused.</p>
    {:else if status === 'unknown' || !running}
        <p>The device did not report its version.</p>
    {:else}
        <p>Version {running}</p>
        {#if status === 'ahead' && release}<p class="second">Newer than the published version {release.version}</p>
        {:else if firmwareCheck.failed}<p class="second">The check for a new version did not answer.</p>{/if}
    {/if}
    {#if step}<p class="second">{step}</p>{/if}
    {#if notice}<p class="second" role="status">{notice}</p>{/if}
</div>
<div>
    {#if status === 'available' && release}
        <button type="button" class="update" onclick={update} disabled={busy || !!step}>Update</button>
    {/if}
</div>

<style>
    p {
        margin: 0;
    }
    .second {
        margin-top: 4px;
        color: var(--ink-soft);
        font-size: 13.5px;
    }
    .mono {
        font-family: var(--mono);
    }
    .update {
        min-height: 34px;
        padding: 5px 14px;
        border: 1px solid var(--rust);
        border-radius: 6px;
        background: var(--rust);
        color: var(--cream);
    }
    .update:disabled {
        opacity: .6;
    }
</style>
