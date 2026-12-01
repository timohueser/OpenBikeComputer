// The Markdown that agents write in their rounds, as HTML: headings, lists, quotes, rules,
// paragraphs, code, bold, italics and links. Text is escaped before any tag is made, and a link
// goes only to an https address.

export const esc = value => String(value ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);

/** One line of text: code spans first, so that nothing inside them becomes a tag. */
function inline(text) {
    return text.split(/(`[^`]+`)/).map((part, i) => {
        if (i % 2) return `<code>${esc(part.slice(1, -1))}</code>`;
        return esc(part)
            .replace(/\[([^\]]+)\]\((https:\/\/[^)\s]+)\)/g, '<a href="$2">$1</a>')
            .replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>')
            .replace(/(^|[\s(])\*([^*\s][^*]*?)\*(?=[\s).,;:!?]|$)/g, '$1<em>$2</em>');
    }).join('');
}

const ITEM = /^(\s*)([-*]|\d+\.)\s+(.*)$/;

export function markdown(source) {
    const out = [], lists = [];
    let paragraph = [], quote = [];
    const flush = () => {
        if (paragraph.length) out.push(`<p>${paragraph.map(inline).join('<br>')}</p>`);
        if (quote.length) out.push(`<blockquote>${quote.map(inline).join('<br>')}</blockquote>`);
        paragraph = [];
        quote = [];
    };
    /** Closes the lists that are deeper than `indent`; with -1, all of them. */
    const close = indent => {
        while (lists.length && lists.at(-1).indent > indent) out.push(`</li></${lists.pop().tag}>`);
    };
    for (const line of String(source ?? '').split('\n')) {
        const item = ITEM.exec(line), heading = /^(#{1,4})\s+(.*)$/.exec(line), quoted = /^\s*>\s?(.*)$/.exec(line);
        if (item) {
            flush();
            const indent = item[1].length, tag = /\d/.test(item[2]) ? 'ol' : 'ul';
            close(indent);
            const top = lists.at(-1);
            if (top && top.indent === indent && top.tag !== tag) close(indent - 1);
            if (lists.at(-1)?.indent === indent) out.push('</li>');
            else {
                out.push(`<${tag}>`);
                lists.push({ indent, tag });
            }
            out.push(`<li>${inline(item[3])}`);
        } else if (quoted) {
            if (paragraph.length) flush();
            quote.push(quoted[1]);
        } else if (!line.trim()) {
            flush();
        } else if (lists.length && /^\s/.test(line)) {
            flush();
            out.push(`<br>${inline(line.trim())}`);
        } else {
            flush();
            close(-1);
            if (heading) out.push(`<h${heading[1].length + 1}>${inline(heading[2])}</h${heading[1].length + 1}>`);
            else if (/^\s*(-{3,}|\*{3,})\s*$/.test(line)) out.push('<hr>');
            else paragraph.push(line);
        }
    }
    flush();
    close(-1);
    return out.join('');
}
