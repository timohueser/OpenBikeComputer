import assert from 'node:assert/strict';
import test from 'node:test';
import { markdown } from '../site/markdown.js';

test('the notes of a round become HTML in which agent text makes no tag of its own', () => {
    assert.equal(markdown('<img src=x onerror=alert(1)> **a** `<b>` [x](javascript:alert(1)) [y](https://e.org/?a=1&b=2)'),
        '<p>&lt;img src=x onerror=alert(1)&gt; <strong>a</strong> <code>&lt;b&gt;</code> [x](javascript:alert(1)) <a href="https://e.org/?a=1&amp;b=2">y</a></p>');
    assert.equal(markdown('## Land\n1. one\n   more\n  - inner\n  > quoted\n2. two\n\nafter'),
        '<h3>Land</h3><ol><li>one<br>more<ul><li>inner<blockquote>quoted</blockquote></li></ul></li><li>two</li></ol><p>after</p>');
});
