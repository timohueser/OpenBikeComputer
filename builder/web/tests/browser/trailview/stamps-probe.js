// stamps.mjs puts this before the scripts of trailview.html. On a run of the bench page (`bench` in the address) it
// measures the load and the drive of the run, keeps the result with the bench's plan and goes back to the bench page.
// Its times count from the start of the page's navigation.
(() => {
    if (!new URLSearchParams(location.search).has('bench')) return;
    const KEY = 'trailview-stamps-bench', LIMIT_MS = 300_000;
    const now = () => performance.now();
    performance.setResourceTimingBufferSize?.(100_000);

    // A stamp worker works while it holds a job: from the post that finds it without one to the answer that leaves it none.
    const work = { jobs: 0, ms: 0 }, holding = new Set();
    const Native = window.Worker;
    window.Worker = class extends Native {
        constructor(url, options) {
            super(url, options);
            if (!String(url).includes('stamp-worker')) return;
            let held = 0;
            const holder = { since: 0 };
            this.postMessage = (...args) => {
                if (held++ === 0) holding.add(Object.assign(holder, { since: now() }));
                work.jobs++;
                super.postMessage(...args);
            };
            this.addEventListener('message', () => {
                if (--held > 0) return;
                work.ms += now() - holder.since;
                holding.delete(holder);
            });
        }
    };

    const plan = JSON.parse(localStorage.getItem(KEY));
    const variant = plan.runs[plan.next];
    const errors = [];
    addEventListener('error', event => errors.push(event.message));
    addEventListener('unhandledrejection', event => errors.push(String(event.reason?.message ?? event.reason)));
    addEventListener('DOMContentLoaded', () => {
        const label = Object.assign(document.createElement('div'), { textContent: `bench run ${plan.next + 1} of ${plan.runs.length}: ${variant}` });
        label.style.cssText = 'position:fixed;left:8px;bottom:8px;z-index:9;padding:4px 8px;background:#000a;color:#fff;font:12px system-ui';
        document.body.append(label);
    });

    const within = (promise, what) => {
        let timer;
        const late = new Promise((_, reject) => (timer = setTimeout(() => reject(new Error(`no ${what} within ${LIMIT_MS / 1000} s`)), LIMIT_MS)));
        return Promise.race([promise, late]).finally(() => clearTimeout(timer));
    };
    const layer = () => {
        const reads = performance.getEntriesByType('resource').filter(entry => entry.name.includes('/trailview-stamps.pmtiles'));
        return { requests: reads.length, kB: reads.reduce((sum, entry) => sum + (entry.encodedBodySize || 0), 0) / 1e3 };
    };
    const mix = (p, q, t) => p + (q - p) * t;

    async function measure() {
        const tv = await within((async () => {
            while (!window.trailView) await new Promise(resolve => setTimeout(resolve, 10));
            return window.trailView;
        })(), 'engine');
        let first;
        const drawn = setInterval(() => tv.stats().drawn > 0 && (first = now()) && clearInterval(drawn), 10);
        const eye = tv.eyeReady().then(now), near = tv.nearReady().then(now);
        await within(tv.waitForIdle(), 'complete view');
        const start = { first, eye: await eye, near: await near, complete: now(), ...work, ...layer() };
        // The drive of the bench plan, one view a drawn frame as flight.mjs drives: every run asks for the same views.
        tv.reuse = false;
        const from = { ...tv.view }, { to, frames } = plan.drive, t0 = now();
        for (let i = 1; i <= frames; i++) {
            const t = i / frames;
            tv.view = { ...from, lat: mix(from.lat, to.lat, t), lon: mix(from.lon, to.lon, t), heading: mix(from.heading, to.heading, t), pitch: mix(from.pitch, to.pitch, t), height: mix(from.height, to.height, t) };
            await tv.nextFrame();
        }
        const arrived = now();
        await within(tv.waitForIdle(), 'complete view after the drive');
        const end = layer();
        return { start, drive: { seconds: arrived - t0, complete: now() - arrived, jobs: work.jobs - start.jobs, ms: work.ms - start.ms, requests: end.requests - start.requests, kB: end.kB - start.kB } };
    }

    // A run that fails keeps what the stamp workers did until then, the jobs that they still hold included.
    const until = () => ({ at: now(), jobs: work.jobs, ms: [...holding].reduce((sum, { since }) => sum + now() - since, work.ms), ...layer() });
    measure().then(result => ({ variant, ...result, errors }), error => ({ variant, errors: [String(error?.message ?? error), ...errors], until: until() })).then(result => {
        plan.results.push(result);
        plan.next++;
        localStorage.setItem(KEY, JSON.stringify(plan));
        location.replace('stamps.html');
    });
})();
