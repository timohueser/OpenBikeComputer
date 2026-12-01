#!/usr/bin/env node
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { include, reached } from '../builder/web/src/lib/trailview/gpu/include.ts';

const kit = fileURLToPath(new URL('../builder/web/tests/browser/trailview/phone-compile.js', import.meta.url));
function inlinedSize(code, entry) {
    return JSON.parse(execFileSync(process.execPath, [kit, '--size', entry], { input: code, encoding: 'utf8' }));
}

test('nested WGSL calls include one copy of the body per call site', () => {
    const leaf = '{ return 1u; }', pair = '{ return leaf() + leaf(); }', main = '{ let n = pair() + pair(); }';
    const code = `fn main() ${main}\nfn pair() -> u32 ${pair}\nfn leaf() -> u32 ${leaf}\nfn unused() { leaf(); }`;
    assert.equal(inlinedSize(code, 'main'), main.length + 2 * pair.length + 4 * leaf.length);
});

const root = new URL('../builder/web/src/lib/trailview/', import.meta.url);
// The owner allows 4% growth over develop at 907e419d0, half the growth that exceeded the phone compiler's limit.
for (const [file, entry, budget] of [
    ['terrain/stamp.wgsl', 'stamp_heights', 130_127],
    ['plan/corners.wgsl', 'corners', 181_127],
]) {
    test(`${file} (${entry})`, t => {
        const code = reached(include(file, path => readFileSync(new URL(path, root), 'utf8')));
        const size = inlinedSize(code, entry);
        const result = `${entry}: ${size} inlined bytes, budget ${budget}`;
        t.diagnostic(result);
        assert.ok(size <= budget, result);
    });
}
