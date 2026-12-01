/** The /phone/compile measuring kit's count for an unstubbed entry in composed, comment-free WGSL. */
export function inlinedSize(code, entry) {
    const functions = new Map();
    const declarations = /\bfn\s+([A-Za-z_]\w*)\s*\(/g;
    for (let match; (match = declarations.exec(code));) {
        const open = code.indexOf('{', declarations.lastIndex);
        let close = open + 1, depth = 1;
        while (depth && close < code.length) {
            const char = code[close++];
            if (char === '{') depth++;
            if (char === '}') depth--;
        }
        if (open < 0 || depth) throw new Error(`Incomplete WGSL function: ${match[1]}`);
        functions.set(match[1], { open, close, sites: new Map() });
        declarations.lastIndex = close;
    }

    for (const fn of functions.values()) {
        for (const [, callee] of code.slice(fn.open, fn.close).matchAll(/\b([A-Za-z_]\w*)\s*\(/g)) {
            if (functions.has(callee)) fn.sites.set(callee, (fn.sites.get(callee) ?? 0) + 1);
        }
    }

    const memo = new Map();
    function cost(name) {
        if (!memo.has(name)) {
            const fn = functions.get(name);
            if (!fn) throw new Error(`Missing WGSL function: ${name}`);
            let size = fn.close - fn.open;
            for (const [callee, sites] of fn.sites) size += sites * cost(callee);
            memo.set(name, size);
        }
        return memo.get(name);
    }
    return cost(entry);
}
