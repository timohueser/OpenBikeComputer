// The review of a round: one picture at a time, numbered notes and drawn lines on it, and the
// verdict. The marks of a picture are a list in the order they were made, so Undo takes the last.
// Positions are shares of the picture's width and height.

import { markdown } from './markdown.js';

const MARK = '#cc2a93';
/** The widest marked picture that goes to the agent. */
const MARKED_WIDTH = 1920;

const load = src => new Promise((resolve, reject) => {
    const picture = new Image();
    picture.onload = () => resolve(picture);
    picture.onerror = () => reject(new Error(`The picture ${src} did not load`));
    picture.src = src;
});

/** The picture with its lines and its numbered pins drawn in, as a data URL: what the agent looks at. */
async function marked(src, items) {
    const picture = await load(src);
    const scale = Math.min(1, MARKED_WIDTH / picture.naturalWidth);
    const canvas = document.createElement('canvas');
    canvas.width = Math.round(picture.naturalWidth * scale);
    canvas.height = Math.round(picture.naturalHeight * scale);
    const context = canvas.getContext('2d'), { width, height } = canvas;
    context.drawImage(picture, 0, 0, width, height);
    context.strokeStyle = MARK;
    context.lineWidth = Math.max(3, width / 320);
    context.lineCap = context.lineJoin = 'round';
    const radius = Math.max(12, width / 90);
    let number = 0;
    for (const item of items) {
        if (item.kind === 'stroke') {
            context.beginPath();
            item.points.forEach(([x, y], i) => context[i ? 'lineTo' : 'moveTo'](x * width, y * height));
            context.stroke();
            continue;
        }
        const x = item.x * width, y = item.y * height;
        context.beginPath();
        context.arc(x, y, radius, 0, Math.PI * 2);
        context.fillStyle = MARK;
        context.fill();
        context.lineWidth = radius / 6;
        context.strokeStyle = '#fff';
        context.stroke();
        context.strokeStyle = MARK;
        context.lineWidth = Math.max(3, width / 320);
        context.fillStyle = '#fff';
        context.font = `700 ${Math.round(radius * 1.1)}px sans-serif`;
        context.textAlign = 'center';
        context.textBaseline = 'middle';
        context.fillText(String(++number), x, y + radius * 0.06);
    }
    return canvas.toDataURL('image/webp', 0.85);
}

const plural = (n, word) => `${n} ${word}${n === 1 ? '' : 's'}`;

/** Draws the review of round `n` of the unit `key` into `view`. */
export async function review(view, key, n, { api, esc, web, titleOf, image, fail }) {
    const { unit, rounds } = await api(`units/${key}`);
    const round = rounds.find(r => r.n === n);
    if (!round) throw new Error(`${titleOf(key, unit)} has no round ${n}`);
    const given = round.feedback;
    const open = !given && ['review', 'check'].includes(unit.status) && unit.round === n;
    const draftKey = `tune.draft.${key}.${n}`;
    const draft = (open && JSON.parse(localStorage.getItem(draftKey) ?? 'null')) || { note: '', items: {} };
    if (given) {
        draft.note = given.note;
        for (const [file, marks] of Object.entries(given.images)) {
            draft.items[file] = [...marks.strokes.map(points => ({ kind: 'stroke', points })), ...marks.pins.map(pin => ({ kind: 'pin', ...pin }))];
        }
    }
    let at = 0, tool = 'pin', drawing;
    const itemsOf = file => (draft.items[file] ??= []);
    const save = () => open && localStorage.setItem(draftKey, JSON.stringify(draft));
    const source = file => image(key, n, file);

    function totals() {
        let notes = 0, lines = 0, pictures = 0;
        for (const items of Object.values(draft.items)) {
            if (items.length) pictures++;
            for (const item of items) item.kind === 'pin' ? notes++ : lines++;
        }
        return { notes, lines, pictures, any: notes + lines > 0 || draft.note.trim() !== '' };
    }

    function overlay(items) {
        let number = 0;
        const lines = items.filter(i => i.kind === 'stroke').map(i => `<polyline points="${i.points.map(([x, y]) => `${(x * 1000).toFixed(1)},${(y * 1000).toFixed(1)}`).join(' ')}"></polyline>`);
        const pins = items.filter(i => i.kind === 'pin').map(i => `<span class="pin" aria-hidden="true" style="left: ${(i.x * 100).toFixed(2)}%; top: ${(i.y * 100).toFixed(2)}%">${++number}</span>`);
        return `<svg viewBox="0 0 1000 1000" preserveAspectRatio="none" aria-hidden="true">${lines.join('')}</svg>${pins.join('')}`;
    }

    function sendBar() {
        const t = totals();
        const summary = t.any ? `${plural(t.notes, 'note')} and ${plural(t.lines, 'line')} on ${plural(t.pictures, 'picture')}. They go to the agent together.` : 'No notes on any picture.';
        if (!open) return `<div><div class="grow soft">${given ? `Reviewed: ${given.verdict === 'approved' ? 'approved' : 'changes requested'}.` : 'This round is not waiting for a review.'}</div><a class="btn" href="#/${esc(key)}">Back</a></div>`;
        return `<div><div class="grow soft">${summary}</div>
            <button class="btn${t.any ? ' dark' : ''}" data-verdict="changes"${t.any ? '' : ' disabled'}>Request changes</button>
            <button class="btn${t.any ? '' : ' good'}" data-verdict="approved">Approve round ${n}</button></div>`;
    }

    function paint() {
        if (!round.images.length) return paintText();
        const current = round.images[at], items = itemsOf(current.file);
        const where = new URLSearchParams(current.view ?? '');
        const pins = items.map((item, index) => ({ item, index })).filter(e => e.item.kind === 'pin');
        const lines = items.length - pins.length;
        const base = localStorage.getItem('tune.trailview') ?? 'http://localhost:5180';
        const photo = current.photo && `Photograph: ${current.photo.page ? `<a href="${web(current.photo.page)}">${esc(current.photo.credit)}</a>` : esc(current.photo.credit)}`;
        const render = current.view && `<span>Render: ${esc([where.get('date'), where.get('time'), where.get('weather')].filter(Boolean).join(', '))}. <a href="${esc(base)}/trailview.html${esc(current.view)}">Open in TrailView</a></span>`;
        view.innerHTML = `
            <div class="small soft"><a href="#/">Home</a> / <a href="#/${esc(key)}">${esc(titleOf(key, unit))}</a> / Round ${n}</div>
            <nav class="strip" aria-label="Pictures of this round">${round.images.map((picture, i) => {
                const count = itemsOf(picture.file).length;
                return `<button data-at="${i}" aria-label="Picture ${i + 1}: ${esc(picture.name)}"${i === at ? ' aria-current="true"' : ''}><img src="${esc(source(picture.file))}" alt="" loading="lazy"><b>${i + 1}</b>${count ? `<em>${count}</em>` : ''}</button>`;
            }).join('')}</nav>
            <div class="row"><div class="grow"><h1>${esc(current.name)}</h1>
                <div class="soft small">Picture ${at + 1} of ${round.images.length}.${open ? ' Click to drop a note, or draw to mark an area.' : ''}</div></div>
                <div class="row" role="group" aria-label="Tools">
                    ${open ? `<button class="btn" data-tool="pin" aria-pressed="${tool === 'pin'}">Note</button><button class="btn" data-tool="draw" aria-pressed="${tool === 'draw'}">Draw</button><button class="btn" data-undo${items.length ? '' : ' disabled'}>Undo</button>` : ''}
                    <button class="btn icon" data-step="-1" aria-label="Previous picture"><svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M10 3 5 8l5 5"/></svg></button>
                    <button class="btn icon" data-step="1" aria-label="Next picture"><svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 3 5 5-5 5"/></svg></button>
                </div></div>
            <div><div class="stage${open ? ' marking' : ''}"><img src="${esc(source(current.file))}" alt="${esc(current.name)}">${overlay(items)}</div>
                <div class="captions" style="margin-top: 6px">${photo ? `<span>${photo}</span>` : ''}${render || ''}${current.caption ? `<span>${esc(current.caption)}</span>` : ''}</div></div>
            <div class="row" style="align-items: flex-start; gap: 20px">
                <section class="grow"><h2>Notes on this picture</h2>
                    ${pins.length ? pins.map(({ item, index }, i) => `<div class="note"><span class="pin" aria-hidden="true">${i + 1}</span>${open
                        ? `<textarea rows="2" data-note="${index}" aria-label="Note ${i + 1}" placeholder="What is wrong here?">${esc(item.text)}</textarea><button class="btn icon" data-remove="${index}" aria-label="Remove note ${i + 1}"><svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="m4 4 8 8m0-8-8 8"/></svg></button>`
                        : `<p>${esc(item.text) || '<span class="soft">No text</span>'}</p>`}</div>`).join('') : `<p class="soft">No notes${open ? ' yet. A picture with no notes is fine as it is' : ''}.</p>`}
                    ${lines ? `<p class="soft small">${plural(lines, 'line')} drawn on this picture.</p>` : ''}</section>
                <section style="flex: 1 1 340px; min-width: 0"><h2><label for="round-note">Note for the whole round</label></h2>
                    ${open ? `<textarea id="round-note" rows="3" placeholder="Anything that holds for every picture">${esc(draft.note)}</textarea>` : `<p class="notes">${esc(draft.note) || '<span class="soft">None</span>'}</p>`}</section>
            </div>
            <div class="send" data-send>${sendBar()}</div>`;
        if (open) arm(view.querySelector('.stage'), items);
    }

    // A round without pictures, such as the sources of a country: the agent's text and the verdict.
    function paintText() {
        view.innerHTML = `
            <div class="small soft"><a href="#/">Home</a> / <a href="#/${esc(key)}">${esc(titleOf(key, unit))}</a> / Round ${n}</div>
            <h1>${esc(titleOf(key, unit))}</h1>
            ${open && unit.reason ? `<p class="notice notes"><strong>Claude asks:</strong> ${esc(unit.reason)}</p>` : ''}
            <section class="panel pad"><div class="prose">${markdown(round.notes)}</div></section>
            <section><h2><label for="round-note">${given?.by ? 'The answer of Claude\'s check' : 'Your answer'}</label></h2>
                ${open ? `<textarea id="round-note" rows="4" placeholder="What should change?">${esc(draft.note)}</textarea>` : `<p class="notes">${esc(draft.note) || '<span class="soft">None</span>'}</p>`}</section>
            <div class="send" data-send>${sendBar()}</div>`;
    }

    // The pointer on the picture: a click drops a pin, a drag draws a line.
    function arm(stage, items) {
        const point = event => {
            const box = stage.getBoundingClientRect();
            return [Math.min(1, Math.max(0, (event.clientX - box.left) / box.width)), Math.min(1, Math.max(0, (event.clientY - box.top) / box.height))];
        };
        const live = () => stage.querySelector('svg polyline[data-live]');
        stage.onpointerdown = event => {
            if (event.button !== 0) return;
            const [x, y] = point(event);
            if (tool === 'pin') {
                items.push({ kind: 'pin', x, y, text: '' });
                save();
                paint();
                view.querySelector(`[data-note="${items.length - 1}"]`)?.focus();
                return;
            }
            stage.setPointerCapture(event.pointerId);
            drawing = [[x, y]];
            stage.querySelector('svg').insertAdjacentHTML('beforeend', '<polyline data-live points=""></polyline>');
        };
        stage.onpointermove = event => {
            if (!drawing) return;
            drawing.push(point(event));
            live().setAttribute('points', drawing.map(([x, y]) => `${(x * 1000).toFixed(1)},${(y * 1000).toFixed(1)}`).join(' '));
        };
        stage.onpointerup = stage.onpointercancel = () => {
            if (!drawing) return;
            if (drawing.length > 1) items.push({ kind: 'stroke', points: drawing.map(([x, y]) => [Number(x.toFixed(4)), Number(y.toFixed(4))]) });
            drawing = undefined;
            save();
            paint();
        };
    }

    const step = by => {
        at = (at + by + round.images.length) % round.images.length;
        paint();
    };

    async function send(verdict, button) {
        button.disabled = true;
        button.textContent = 'Sending…';
        try {
            const images = {};
            for (const picture of round.images) {
                const items = itemsOf(picture.file);
                if (!items.length) continue;
                images[picture.file] = {
                    pins: items.filter(i => i.kind === 'pin').map(({ x, y, text }) => ({ x, y, text })),
                    strokes: items.filter(i => i.kind === 'stroke').map(i => i.points),
                    marked: await marked(source(picture.file), items),
                };
            }
            await api(`units/${key}/rounds/${n}/feedback`, { verdict, note: draft.note, images });
            localStorage.removeItem(draftKey);
            location.hash = `#/${key}`;
        } catch (error) {
            paint();
            fail(error);
        }
    }

    view.onclick = event => {
        const target = selector => event.target.closest(selector);
        if (target('[data-at]')) {
            at = Number(target('[data-at]').dataset.at);
            paint();
        } else if (target('[data-tool]')) {
            tool = target('[data-tool]').dataset.tool;
            paint();
        } else if (target('[data-undo]')) {
            itemsOf(round.images[at].file).pop();
            save();
            paint();
        } else if (target('[data-remove]')) {
            itemsOf(round.images[at].file).splice(Number(target('[data-remove]').dataset.remove), 1);
            save();
            paint();
        } else if (target('[data-step]')) {
            step(Number(target('[data-step]').dataset.step));
        } else if (target('[data-verdict]')) {
            send(target('[data-verdict]').dataset.verdict, target('[data-verdict]'));
        }
    };
    // Typing changes the draft and the summary, never the picture: the field keeps its focus.
    view.oninput = event => {
        if (event.target.dataset.note !== undefined) itemsOf(round.images[at].file)[Number(event.target.dataset.note)].text = event.target.value;
        else if (event.target.id === 'round-note') draft.note = event.target.value;
        else return;
        save();
        view.querySelector('[data-send]').innerHTML = sendBar();
    };
    document.onkeydown = event => {
        if (event.target.matches('textarea, input, select') || event.metaKey || event.ctrlKey || event.altKey) return;
        if (!round.images.length) return;
        if (event.key === 'ArrowLeft') step(-1);
        else if (event.key === 'ArrowRight') step(1);
    };
    paint();
}
