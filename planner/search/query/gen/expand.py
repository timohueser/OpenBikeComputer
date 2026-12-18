"""Select training rows for a development run, either shuffled or matched to the release."""
import argparse
import json
import os
import sys
from collections import Counter
from itertools import islice
from pathlib import Path
from unicodedata import name

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from audit import archive, names, norm, pattern, sources
from decode import decode
from development import LANGS, cases
from evaluate import load_testset
from gen.generate import Generator, SHARE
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


def match_archive(generator, original, retained, multiple, eligible):
    target = Counter(r['intent'] for r in original)
    kept = Counter(r['intent'] for r in retained)
    sample = retained.copy()
    for intent, n in target.items():
        count = n * multiple - kept[intent]
        draws = (generator.one(intent) for _ in range(count * 40))
        rows = eligible(row for row in draws if row is not None)
        batch = list(islice(rows, count))
        if len(batch) != count:
            raise ValueError(f'Only {len(batch)} of {count} eligible {intent} queries')
        sample.extend(batch)
    return sample


def write(path, rows):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(''.join(json.dumps(r, ensure_ascii=False) + '\n' for r in rows))
    print(f'{len(rows)} rows in {path}')


def main():
    from tokenizers import Tokenizer

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path, help='Output directory, also contains raw/ for shuffled selection')
    parser.add_argument('--base', required=True, type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument('--per-language', type=int, help='Select from shuffled raw/{en,de,fr,it}.jsonl')
    mode.add_argument('--archive-multiple', type=int, help='Generate to a multiple of each supported release count')
    parser.add_argument('--seed', type=int, default=7)
    args = parser.parse_args()
    tokenizer = Tokenizer.from_file(str(args.base / 'tokenizer.json'))
    parts = archive()
    evaluation = list(cases()) + load_testset(None) + parts['dev']
    patterns = set(map(pattern, evaluation))
    entities = {name for row in evaluation for name in names(row['request'])}
    seen = {norm(text) for _, rows in sources({'evaluation': evaluation}) for _, text in rows}

    def eligible(rows):
        return select(rows, tokenizer, seen, patterns, entities)

    if args.archive_multiple is not None:
        if args.archive_multiple < 1 or os.environ.get('PYTHONHASHSEED') != '0':
            parser.error('Use a positive multiple and PYTHONHASHSEED=0 for reproducible generation')
        original = [row for row in parts['train'] if row['intent'] in SHARE]
        retained = list(eligible(original))
    # Even discarded release rows must not count as new examples.
    seen.update(norm(row['text']) for row in parts['train'])
    for lang in LANGS:
        filename = f'{lang}.jsonl'
        if args.archive_multiple:
            local = [r for r in original if r['lang'] == lang]
            replay = [r for r in retained if r['lang'] == lang]
            sample = match_archive(Generator(lang, args.seed, True), local, replay, args.archive_multiple, eligible)
            print(f'{lang}: retaining {len(replay)} release queries')
        else:
            with (args.directory / 'raw' / filename).open() as source:
                pool = list(eligible(map(json.loads, source)))
            if not 0 < args.per_language <= len(pool):
                parser.error(f'{lang} has {len(pool)} eligible rows for a sample of {args.per_language}')
            sample = sorted(pool, key=priority, reverse=True)[:args.per_language]
            write(args.directory / 'pool' / filename, pool)
        write(args.directory / 'train' / filename, sample)


if __name__ == '__main__':
    main()
