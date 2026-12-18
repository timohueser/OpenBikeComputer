"""Select additional training rows for a development run from shuffled generator outputs."""
import argparse
import json
import sys
from pathlib import Path
from unicodedata import name

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from audit import archive, names, norm, pattern, sources
from decode import decode
from development import LANGS, cases
from evaluate import load_testset
from schema import canonical


def priority(row):
    where = row['request'].get('where', {})
    edge = where.get('scope') == 'route' and 'part' in where
    return edge or any(c.isalpha() and 'LATIN' not in name(c, '') for c in row['text'])


def select(rows, tokenizer, seen, patterns, entities):
    for row in rows:
        text, request = row['text'], row['request']
        key = norm(text)
        if key in seen or pattern(row) in patterns or entities.intersection(names(request)):
            continue
        if len(tokenizer.encode(text).ids) > 64:
            continue
        # The generator's decoder filter runs before spelling noise.
        if canonical(decode(text, row['intent'], row['labels'])) != canonical(request):
            continue
        seen.add(key)
        yield row


def main():
    from tokenizers import Tokenizer

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path, help='Contains raw/{en,de,fr,it}.jsonl')
    parser.add_argument('--base', required=True, type=Path)
    parser.add_argument('--per-language', required=True, type=int)
    args = parser.parse_args()
    tokenizer = Tokenizer.from_file(str(args.base / 'tokenizer.json'))
    parts = archive()
    evaluation = list(cases()) + load_testset(None) + parts['dev']
    patterns = set(map(pattern, evaluation))
    entities = {name for row in evaluation for name in names(row['request'])}
    seen = {norm(text) for _, rows in sources({**parts, 'evaluation': evaluation}) for _, text in rows}
    for lang in LANGS:
        filename = f'{lang}.jsonl'
        with (args.directory / 'raw' / filename).open() as source:
            pool = list(select(map(json.loads, source), tokenizer, seen, patterns, entities))
        if not 0 < args.per_language <= len(pool):
            parser.error(f'{lang} has {len(pool)} eligible rows for a sample of {args.per_language}')
        sample = sorted(pool, key=priority, reverse=True)[:args.per_language]
        for folder, rows in [('pool', pool), ('train', sample)]:
            path = args.directory / folder / filename
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(''.join(json.dumps(r, ensure_ascii=False) + '\n' for r in rows))
            print(f'{len(rows)} rows in {path}')


if __name__ == '__main__':
    main()
