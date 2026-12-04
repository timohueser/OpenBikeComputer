// The hub page: what waits for the owner, every unit, and the way into the review of a round.

import { esc, markdown } from './markdown.js';
import { review } from './review.js';

const STATUS = { queued: 'Queued', working: 'Working', check: 'Check', review: 'Your review', changes: 'Changes requested', approved: 'Approved', blocked: 'Blocked', done: 'Done' };
const OWNERS = ['review', 'blocked'];
const AGENTS = ['working', 'check', 'changes', 'approved', 'queued'];
/** The order of the progress bar and of the legend; `none` is a region that has not started. */
const ORDER = ['done', 'approved', 'review', 'changes', 'working', 'queued', 'blocked', 'none'];
const POLL_MS = 20_000;
/** A dispatcher that reported within this time is running: it reports each minute. */
const DISPATCHER_MS = 180_000;

const view = document.querySelector('#view');
let catalog = { regions: [], countries: [] }, state = { units: {} }, drawn = '';

/** A call of the service; throws its message when it refuses. */
async function api(path, body) {
    const response = await fetch(`/api/${path}`, body === undefined ? undefined : { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
    const answer = await response.json();
    if (!response.ok) throw new Error(answer.error ?? `The service answered ${response.status}`);
    return answer;
}

/** An address for a link: a round and the catalog come from agents, and only an https address is followed. */
const web = address => (/^https:\/\//.test(address ?? '') ? esc(address) : '#');

const region = id => catalog.regions.find(r => r.id === id);
const country = id => catalog.countries.find(c => c.id === id);
const names = list => (list.length > 1 ? `${list.slice(0, -1).join(', ')} and ${list.at(-1)}` : list.join(''));
const chip = status => `<span class="chip ${esc(status)}">${STATUS[status]}</span>`;
const image = (key, n, file) => `/img/units/${key}/rounds/${n}/${encodeURIComponent(file)}`;
const prompt = key => `Work on tune unit ${key} with the tune skill.`;

function titleOf(key, unit = state.units[key]) {
    const [kind, id] = key.split('/');
    if (kind === 'region') return region(id)?.name ?? id;
    if (kind === 'country') return `${country(id)?.name ?? id.toUpperCase()}, national sources`;
    return unit?.title ?? id;
}

function ago(time) {
    const minutes = Math.max(0, Math.round((Date.now() - Date.parse(time)) / 60_000));
    if (minutes < 60) return `${minutes} min`;
    if (minutes < 60 * 48) return `${Math.round(minutes / 60)} h`;
    return `${Math.round(minutes / 1440)} days`;
}

/** The countries of a region whose sources are not judged yet. */
const waitsFor = r => r.countries.filter(id => state.units[`country/${id}`]?.status !== 'done').map(id => country(id)?.name ?? id);

function startButton(key, waits = []) {
    return `<button class="btn small${waits.length ? '' : ' dark'}" data-start="${esc(key)}">${waits.length ? 'Start anyway' : 'Start'}</button>`;
}

/** What the running session of a unit did last, from the dispatcher's report of the last minutes; empty without one. */
function step(key) {
    const d = state.dispatcher, s = d && Date.now() - Date.parse(d.at) < DISPATCHER_MS ? d.sessions?.[key] : undefined;
    if (!s?.started) return '';
    return `${ago(s.started)} in${s.last ? `, last step ${ago(s.last)} ago` : ''}${s.step ? `: ${s.step}` : ''}`;
}

function now(key, unit) {
    if (unit.status === 'working') return `${{ tune: 'Tuning', fix: 'Working on the notes', land: 'Landing', check: 'Checking' }[unit.phase]}, round ${unit.round + (unit.phase === 'tune' || unit.phase === 'fix' ? 1 : 0)}${step(key) ? `. ${step(key)}` : ''}`;
    if (unit.status === 'check') return `Round ${unit.round} waits for Claude's check`;
    if (unit.status === 'changes') return `Notes on round ${unit.round}; waits for a free slot`;
    if (unit.status === 'approved') return `Round ${unit.round} approved; waits to land`;
    return 'Waits for a free slot';
}

/** The box of the map in degrees: Europe with the Azores and the Canaries. A region past it is cut. */
const MAP = { west: -32, east: 46, south: 27, north: 72 };

// The map: longitude and latitude as a plane, narrowed to the width of a degree at 52° north.
function map() {
    if (!catalog.regions.some(r => r.outline?.length)) return '';
    const squeeze = Math.cos((52 * Math.PI) / 180);
    const { west, east, south, north } = MAP;
    const x = lon => ((lon - west) * squeeze).toFixed(2), y = lat => (north - lat).toFixed(2);
    const paths = catalog.regions.map(r => {
        const status = state.units[`region/${r.id}`]?.status;
        const d = (r.outline ?? []).map(ring => `M${ring.map(p => `${x(p[0])} ${y(p[1])}`).join('L')}Z`).join('');
        return `<a href="#/region/${esc(r.id)}" class="${esc(status)}"><title>${esc(r.name)}: ${status ? STATUS[status] : 'Not started'}</title><path d="${d}"></path></a>`;
    });
    return `<div class="map"><svg viewBox="0 0 ${x(east)} ${y(south)}" role="img" aria-label="The regions on a map, coloured by status">${paths.join('')}</svg></div>`;
}

function home() {
    const entries = Object.entries(state.units);
    const counts = Object.fromEntries(ORDER.map(s => [s, 0]));
    for (const r of catalog.regions) counts[state.units[`region/${r.id}`]?.status ?? 'none']++;
    const label = s => (s === 'none' ? 'Not started' : STATUS[s]);
    const inFlight = catalog.regions.length - counts.done - counts.none;

    const yours = entries.filter(([, u]) => OWNERS.includes(u.status)).sort((a, b) => a[1].updated.localeCompare(b[1].updated));
    const theirs = entries.filter(([, u]) => AGENTS.includes(u.status)).sort((a, b) => AGENTS.indexOf(a[1].status) - AGENTS.indexOf(b[1].status));

    const waiting = yours.map(([key, unit]) => {
        const kind = { region: 'Region', country: 'Sources', task: 'Task' }[key.split('/')[0]];
        if (unit.status === 'blocked') {
            return `<div class="row">${chip('blocked')}<div class="grow"><strong><a href="#/${esc(key)}">${esc(titleOf(key, unit))}</a></strong><div class="soft notes">${esc(unit.reason)}</div></div>
                <button class="btn small" data-start="${esc(key)}">Start again</button></div>`;
        }
        return `<div class="row lead">
            <div class="grow"><div class="row">${chip('review')}<span class="soft small">${kind}, round ${unit.round}, sent ${ago(unit.updated)} ago by ${esc(unit.by)}</span></div>
                <h3><a href="#/${esc(key)}">${esc(titleOf(key, unit))}</a></h3>${unit.reason ? `<p class="notes"><strong>Claude asks:</strong> ${esc(unit.reason)}</p>` : ''}<p class="soft" data-notes="${esc(key)}"></p>
                <div class="row"><a class="btn primary" href="#/${esc(key)}/round/${unit.round}">Review round ${unit.round}</a></div></div>
            <div class="thumbs" data-thumbs="${esc(key)}"></div></div>`;
    });

    const rows = catalog.regions.map(r => {
        const key = `region/${r.id}`, unit = state.units[key], waits = waitsFor(r);
        const status = unit ? chip(unit.status) : `<span class="soft">Not started. ${waits.length ? `Waits for ${esc(names(waits))}` : 'Ready'}</span>`;
        const act = !unit ? startButton(key, waits)
            : unit.status === 'done' ? `<button class="btn small" data-start="${esc(key)}">Start again</button>`
            : unit.status === 'review' ? `<a class="btn small primary" href="#/${esc(key)}/round/${unit.round}">Review round ${unit.round}</a>` : '';
        return `<tr><td class="name"><a href="#/${esc(key)}">${esc(r.name)}</a></td><td class="soft">${esc(r.countries.map(id => country(id)?.name ?? id).join(', '))}</td>
            <td class="num">${r.spots.length}</td><td>${status}</td><td class="act">${act}</td></tr>`;
    });

    view.innerHTML = `${notice()}
        <section aria-label="Progress" class="atlas">
            <div class="grow" style="display: flex; flex-direction: column; gap: 12px">
                <div class="row baseline"><h1>${counts.done} of ${catalog.regions.length} regions landed</h1><span class="soft">${inFlight} in flight, ${counts.none} not started</span></div>
                <div class="progress" role="img" aria-label="${ORDER.map(s => `${counts[s]} ${label(s).toLowerCase()}`).join(', ')}">${ORDER.map(s => `<span class="${s}" style="flex: ${counts[s]} 1 0"></span>`).join('')}</div>
                <div class="legend">${ORDER.map(s => `<span class="${s}"><i></i>${label(s)} ${counts[s]}</span>`).join('')}</div>
            </div>${map()}
        </section>
        <section><h2>Waiting for you <span class="count">${yours.length}</span></h2>
            ${yours.length ? `<div class="panel">${waiting.join('')}</div>` : '<p class="soft">Nothing waits for you.</p>'}</section>
        <section><h2>With the agents <span class="count">${theirs.length}</span></h2>
            ${theirs.length ? `<div class="panel scroll"><table><thead><tr><th>Work</th><th>Status</th><th>Now</th><th>Session</th><th class="num">Since</th></tr></thead><tbody>
                ${theirs.map(([key, unit]) => `<tr><td class="name"><a href="#/${esc(key)}">${esc(titleOf(key, unit))}</a></td><td>${chip(unit.status)}</td><td class="soft">${esc(now(key, unit))}</td>
                    <td>${unit.status === 'working' ? esc(unit.by) : '<span class="soft">None yet</span>'}</td><td class="num">${ago(unit.updated)}</td></tr>`).join('')}
                </tbody></table></div>` : '<p class="soft">No unit is with an agent. Start a region below.</p>'}</section>
        <section><div class="row baseline"><h2>All regions <span class="count">${catalog.regions.length}</span></h2><span class="soft small">A region waits until the sources of its countries are judged.</span></div>
            <div class="panel scroll"><table><thead><tr><th>Region</th><th>Countries</th><th class="num">Spots</th><th>Status</th><th><span class="hidden">Action</span></th></tr></thead>
                <tbody>${rows.join('')}</tbody></table></div></section>`;

    // The pictures and the agent's notes of each round in review come after the page is up.
    for (const [key, unit] of yours.filter(([, u]) => u.status === 'review')) {
        api(`units/${key}`).then(({ rounds }) => {
            const round = rounds.at(-1), thumbs = view.querySelector(`[data-thumbs="${key}"]`), notes = view.querySelector(`[data-notes="${key}"]`);
            if (!round || !thumbs) return;
            notes.textContent = round.notes.length > 280 ? `${round.notes.slice(0, 280)}…` : round.notes;
            thumbs.innerHTML = round.images.slice(0, 4).map(i => `<a href="#/${esc(key)}/round/${unit.round}" aria-label="${esc(i.name)}"><img src="${esc(image(key, round.n, i.file))}" alt="" loading="lazy"></a>`).join('');
        }).catch(() => {});
    }
}

/** Shows what went wrong above the page, in the page. */
function fail(error) {
    view.querySelector('[data-failure]')?.remove();
    view.insertAdjacentHTML('afterbegin', `<p class="notice" role="alert" data-failure>${esc(error.message)}</p>`);
    view.scrollIntoView();
}

function notice() {
    return state.mirror_error ? `<p class="notice">GitHub did not take the last change: ${esc(state.mirror_error)}. The work goes on, and the issues catch up. <button class="linkish" data-mirror>Try again</button></p>` : '';
}

function countries() {
    const rows = catalog.countries.map(c => {
        const key = `country/${c.id}`, unit = state.units[key];
        return `<tr><td class="name"><a href="#/${esc(key)}">${esc(c.name)}</a></td><td class="soft">${esc(c.regions.map(id => region(id)?.name ?? id).join(', '))}</td>
            <td>${unit ? chip(unit.status) : '<span class="soft">Not started</span>'}</td><td class="act">${unit ? '' : startButton(key)}</td></tr>`;
    });
    const fresh = catalog.countries.filter(c => !state.units[`country/${c.id}`]).length;
    view.innerHTML = `${notice()}<section><div class="row baseline"><h1>National sources by country</h1>${fresh ? `<button class="btn dark" data-start-all>Start all ${fresh}</button>` : ''}</div>
        <p class="soft">One unit per country finds the land cover, habitat, geology and forest maps and judges their licences, before the regions of that country are tuned. Claude checks each round and asks you only for a decision.</p>
        <div class="panel scroll"><table><thead><tr><th>Country</th><th>Regions</th><th>Status</th><th><span class="hidden">Action</span></th></tr></thead><tbody>${rows.join('')}</tbody></table></div></section>`;
}

function tasks() {
    const list = Object.entries(state.units).filter(([key]) => key.startsWith('task/'));
    view.innerHTML = `${notice()}<section><h1>Tasks</h1>
        <p class="soft">Anything else that ends in pictures to review: a new model, an engine change, the golden shots that moved.</p>
        ${list.length ? `<div class="panel scroll"><table><thead><tr><th>Task</th><th>Status</th><th class="num">Since</th></tr></thead><tbody>
            ${list.map(([key, unit]) => `<tr><td class="name"><a href="#/${esc(key)}">${esc(titleOf(key, unit))}</a></td><td>${chip(unit.status)}</td><td class="num">${ago(unit.updated)}</td></tr>`).join('')}</tbody></table></div>` : ''}</section>
        <section><h2>New task</h2><form class="task" data-task>
            <label>Title <input type="text" name="title" required maxlength="200" placeholder="Model: Bosnian pine"></label>
            <label>What the agent should do <textarea name="brief" rows="4" required></textarea></label>
            <div class="row">${sessionSelect('claude')}<button class="btn dark">Start the task</button></div></form></section>`;
}

/** The session of a unit, as `sessionOf` of the service's units.mjs chooses it: Codex for a country, Claude for the rest. */
const sessionOf = (key, unit) => unit?.model ?? (key.startsWith('country/') ? 'astra-high' : 'claude');
const sessionSelect = model => `<label class="small soft">Session <select name="model">${[['claude', 'Claude'], ['astra-high', 'Codex Astra']].map(([value, name]) => `<option value="${value}"${model === value ? ' selected' : ''}>${name}</option>`).join('')}</select></label>`;

async function unitPage(key) {
    const [kind, id] = key.split('/');
    const unit = state.units[key];
    const { rounds } = unit ? await api(`units/${key}`) : { rounds: [] };
    const r = kind === 'region' ? region(id) : undefined, c = kind === 'country' ? country(id) : undefined;
    const inReview = unit?.status === 'review';
    const meta = [unit?.round ? `Round ${unit.round}` : '', r ? `${r.spots.length} spots` : '', r?.km2 ? `${esc(r.km2.toLocaleString('en'))} km²` : '', unit?.issue ? `<a href="https://github.com/timohueser/OpenBikeComputer/issues/${esc(unit.issue)}">Issue ${esc(unit.issue)}</a>` : ''].filter(Boolean);

    const roundList = rounds.toReversed().map(round => {
        const f = round.feedback;
        const pins = f ? Object.values(f.images).reduce((sum, i) => sum + i.pins.length, 0) : 0;
        const verdict = f ? `<p><strong>${f.by ? `Claude's check ${f.verdict === 'approved' ? 'approved it' : 'asked for changes'}.` : f.verdict === 'approved' ? 'You approved it.' : 'You asked for changes.'}</strong> ${pins ? `${pins} ${pins === 1 ? 'note' : 'notes'} on ${Object.keys(f.images).length} of ${round.images.length} pictures.` : ''} ${f.note ? `<span class="notes">${esc(f.note)}</span>` : ''}</p>` : '';
        return `<article class="panel pad" style="display: flex; flex-direction: column; gap: 14px">
            <div class="row baseline"><h3>Round ${round.n}</h3><span class="soft small">${esc(round.by)}, ${ago(round.at)} ago</span>
                <a href="#/${esc(key)}/round/${round.n}">${f ? 'See the review' : inReview ? 'Review' : 'See the pictures'}</a></div>
            <div class="prose">${markdown(round.notes)}</div>${verdict}
            <div class="thumbs four">${round.images.slice(0, 8).map(i => `<a href="#/${esc(key)}/round/${round.n}" aria-label="${esc(i.name)}"><img src="${esc(image(key, round.n, i.file))}" alt="" loading="lazy"></a>`).join('')}</div></article>`;
    });

    const tags = list => `<div class="tags">${list.map(s => `<span${s.shown_as ? ' class="standin"' : ''}>${esc(s.name)}${s.latin ? ` <i>${esc(s.latin)}</i>` : ''}${s.shown_as ? `: shown as ${esc(s.shown_as)}` : ''}</span>`).join('')}</div>`;
    const pack = r?.pack;
    const standins = pack ? [...pack.trees, ...pack.ground, ...pack.herds].filter(s => s.shown_as).length : 0;

    view.innerHTML = `${notice()}
        <div style="display: flex; flex-direction: column; gap: 10px">
            <div class="small soft"><a href="#/">Home</a> / ${{ region: 'Regions', country: '<a href="#/countries">Countries</a>', task: '<a href="#/tasks">Tasks</a>' }[kind]}</div>
            <div class="row"><h1>${esc(titleOf(key, unit))}</h1>${unit ? chip(unit.status) : '<span class="soft">Not started</span>'}</div>
            ${meta.length ? `<div class="soft">${meta.join(' · ')}</div>` : ''}
            ${unit?.status === 'working' ? `<p class="soft">${esc(now(key, unit))}</p>` : ''}
            ${unit?.status === 'blocked' ? `<p class="notice notes">${esc(unit.reason)}</p>` : ''}
            ${inReview && unit.reason ? `<p class="notice notes"><strong>Claude asks:</strong> ${esc(unit.reason)}</p>` : ''}
            <div class="row">${inReview ? `<a class="btn primary" href="#/${esc(key)}/round/${unit.round}">Review round ${unit.round}</a>` : ''}
                ${unit && ['queued', 'changes', 'approved'].includes(unit.status) ? `<span class="row" data-modelbox>${sessionSelect(sessionOf(key, unit))}<button class="btn small" data-model="${esc(key)}">Use this session</button></span>` : ''}</div>
            ${!unit || unit.status === 'done' || unit.status === 'blocked' ? `<div class="task" data-startbox>
                <label>What this run should do <textarea name="brief" rows="2" placeholder="${kind === 'country' ? 'Optional. A gap to fill, such as a geology map that allows commercial use.' : 'Optional. What to look at this time.'}">${esc(unit?.brief ?? '')}</textarea></label>
                <div class="row">${sessionSelect(sessionOf(key, unit))}<button class="btn dark" data-start="${esc(key)}">${unit ? 'Start again' : r && waitsFor(r).length ? 'Start anyway' : 'Start'}</button></div></div>` : ''}
        </div>
        <div class="unit"><div>
            ${unit?.brief ? `<section><h2>The task</h2><p class="notes">${esc(unit.brief)}</p></section>` : ''}
            <section><h2>Rounds</h2>${roundList.join('') || '<p class="soft">No round yet.</p>'}</section>
            ${r ? `<section><h2>Spots <span class="count">${r.spots.length}</span></h2><div class="panel scroll"><table><thead><tr><th>Place</th><th>Photograph</th></tr></thead><tbody>
                ${r.spots.map(s => `<tr><td class="name">${esc(s.name)}</td><td class="soft">${s.photo ? (s.photo.page ? `<a href="${web(s.photo.page)}">${esc(s.photo.credit)}</a>` : esc(s.photo.credit)) : 'None: a view without a pair'}</td></tr>`).join('')}</tbody></table></div></section>
            <section><div class="row baseline"><h2>Plants, animals and houses</h2><span class="soft small">${standins} of ${pack.trees.length + pack.ground.length + pack.herds.length} use a stand-in model</span></div>
                <div class="panel pad" style="display: flex; flex-direction: column; gap: 18px">
                    <div><strong>Trees and shrubs</strong> <span class="count">${pack.trees.length}</span>${tags(pack.trees)}</div>
                    <div><strong>Ground plants</strong> <span class="count">${pack.ground.length}</span>${tags(pack.ground)}</div>
                    <div><strong>Animals</strong> <span class="count">${pack.herds.length}</span>${tags(pack.herds)}</div>
                    <div><strong>Houses</strong>${tags(pack.styles.map(name => ({ name })))}</div></div></section>` : ''}
            ${c ? `<section><h2>Regions in ${esc(c.name)}</h2><ul class="pairs panel pad">${c.regions.map(rid => `<li><a href="#/region/${esc(rid)}">${esc(region(rid)?.name ?? rid)}</a>${state.units[`region/${rid}`] ? chip(state.units[`region/${rid}`].status) : '<span class="soft">Not started</span>'}</li>`).join('')}</ul></section>` : ''}
        </div><aside>
            <section class="panel pad"><h2>Prompt for a session</h2><p class="soft small">The dispatcher starts sessions by itself. To run one by hand, paste this in Claude Code or Codex on the tune machine.</p>
                <code class="prompt">${esc(prompt(key))}</code><div><button class="btn dark" data-copy="${esc(prompt(key))}">Copy prompt</button></div></section>
            ${r ? `<section class="panel pad"><h2>National sources by country</h2><ul class="pairs">${r.countries.map(cid => {
                const u = state.units[`country/${cid}`];
                return `<li><a href="#/country/${esc(cid)}">${esc(country(cid)?.name ?? cid)}</a>${u ? chip(u.status) : '<span class="soft">Not started</span>'}</li>`;
            }).join('')}</ul></section>
            <section><h2>About this region</h2><p class="soft small">${esc(r.about)}</p></section>` : ''}
        </aside></div>`;
}

async function route() {
    document.onkeydown = view.onclick = view.oninput = null;
    const parts = location.hash.replace(/^#\/?/, '').split('/').filter(Boolean);
    const section = { region: '', country: 'countries', task: 'tasks' }[parts[0]] ?? parts[0] ?? '';
    document.querySelectorAll('.bar nav a').forEach(a => a.toggleAttribute('aria-current', a.dataset.nav === section));
    view.className = parts[2] === 'round' ? 'review' : '';
    drawn = JSON.stringify(state);
    try {
        if (!parts.length) home();
        else if (parts[0] === 'countries') countries();
        else if (parts[0] === 'tasks') tasks();
        else if (parts[2] === 'round') await review(view, parts.slice(0, 2).join('/'), Number(parts[3]), { api, esc, web, titleOf, image, fail });
        else await unitPage(parts.slice(0, 2).join('/'));
    } catch (error) {
        view.innerHTML = `<p class="notice">${esc(error.message)}</p>`;
    }
}

function header() {
    const d = state.dispatcher, on = d && Date.now() - Date.parse(d.at) < DISPATCHER_MS;
    document.querySelector('#dispatcher').innerHTML = `<span class="dot${on ? ' on' : ''}" aria-hidden="true"></span><span>${on ? `Dispatcher running, ${d.busy} of ${d.slots} slots in use` : 'Dispatcher off'}</span>`;
}

async function refresh(force) {
    state = await api('state');
    header();
    // A review keeps its marks: only the other pages draw again when the state changed.
    if (force || (JSON.stringify(state) !== drawn && !location.hash.includes('/round/'))) await route();
}

view.addEventListener('click', async event => {
    const start = event.target.closest('[data-start]'), copy = event.target.closest('[data-copy]'), model = event.target.closest('[data-model]');
    try {
        if (model) {
            await api(`units/${model.dataset.model}/model`, { model: model.closest('[data-modelbox]').querySelector('select').value });
            await refresh(true);
        } else if (start) {
            const box = start.closest('[data-startbox]');
            await api(`units/${start.dataset.start}/start`, { model: box?.querySelector('select').value, brief: box?.querySelector('textarea').value });
            await refresh(true);
        } else if (event.target.closest('[data-start-all]')) {
            // A country that started in the meantime refuses; the others still start.
            for (const c of catalog.countries) if (!state.units[`country/${c.id}`]) await api(`units/country/${c.id}/start`, {}).catch(() => {});
            await refresh(true);
        } else if (copy) {
            await navigator.clipboard.writeText(copy.dataset.copy);
            copy.textContent = 'Copied';
        } else if (event.target.closest('[data-mirror]')) {
            await api('mirror', {});
            await refresh(true);
        }
    } catch (error) {
        fail(error);
    }
});
view.addEventListener('submit', async event => {
    const form = event.target.closest('[data-task]');
    if (!form) return;
    event.preventDefault();
    const { title, brief, model } = Object.fromEntries(new FormData(form));
    const id = title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 60);
    try {
        await api(`units/task/${id}/start`, { title, brief, model });
        location.hash = `#/task/${id}`;
        await refresh(true);
    } catch (error) {
        fail(error);
    }
});

const trailview = document.querySelector('#trailview');
trailview.value = localStorage.getItem('tune.trailview') ?? 'http://localhost:5180';
trailview.addEventListener('change', () => localStorage.setItem('tune.trailview', trailview.value.replace(/\/$/, '')));

window.addEventListener('hashchange', route);
catalog = await api('catalog');
await refresh(true);
setInterval(() => refresh().catch(() => {}), POLL_MS);
