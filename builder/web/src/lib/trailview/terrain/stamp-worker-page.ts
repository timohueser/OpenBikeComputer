// The stamp worker of the page: it fetches the parts bridge, which the bake inlines instead (stamp-bake.ts), and holds the
// jobs until the bridge is up. This module is not in the bake, so what it imports does not change the stamp version.
import { HttpStatusError, withRetry } from '../../download';
import parts from '../structures/pkg/obc_trailview_parts_bridge_bg.wasm?url';
import { initSync } from '../structures/pkg/obc_trailview_parts_bridge';
import './stamp-worker';

const job = self.onmessage!, url = new URL(parts, import.meta.url);
// A node whose job answers with an error has no stamps for the session (`Unmade` of stamps.ts). So a lost connection, also
// within the body, is tried again without an end while the jobs wait, and only a refusal such as a 404 becomes an error.
const ready = withRetry(async () => {
    const response = await fetch(url);
    if (!response.ok) throw new HttpStatusError(url.href, response.status, response.statusText, response.headers.get('Retry-After'));
    return response.arrayBuffer();
}, { attempts: Infinity }).then(module => void initSync({ module }));
// The jobs keep their order: each waits for the one promise.
self.onmessage = async event => {
    try {
        await ready;
    } catch (error) {
        return void self.postMessage({ id: event.data.id, error: String(error) });
    }
    job.call(self, event);
};
