import { readFileSync } from 'node:fs';
import { expect, it, vi } from 'vitest';

it('shares one load between callers, and loads again after a failed load', async () => {
    // The setup loaded the core of its own module; this test takes a module whose core has not loaded.
    vi.resetModules();
    const { initCore, core } = await import('./bridge');
    expect(() => core()).toThrow('The builder core is not initialized.');
    const failed = initCore(new Uint8Array([0]));
    expect(initCore()).toBe(failed);
    await expect(failed).rejects.toThrow();
    expect(() => core()).toThrow('The builder core is not initialized.');
    const loading = initCore(readFileSync('src/lib/core/pkg/obc_builder_bridge_bg.wasm'));
    expect(initCore()).toBe(loading);
    await loading;
    expect(core().obc_grid_axis_cells(0)).toBeGreaterThan(0);
});
