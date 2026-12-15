// Imports nothing: the cover job checks the adapter before it loads the engine.
/**
 * Whether this browser renders stills on a GPU: false with no adapter, and with a software adapter,
 * whose still takes minutes. `software` lets a script render on one. It asks for an adapter, never a device.
 */
export async function canRenderStills({ software = false } = {}): Promise<boolean> {
    const adapter = await navigator.gpu?.requestAdapter();
    if (!adapter) return false;
    const { isFallbackAdapter, vendor, architecture, description } = adapter.info;
    return software || !(isFallbackAdapter || /swiftshader/i.test(`${vendor} ${architecture} ${description}`));
}
