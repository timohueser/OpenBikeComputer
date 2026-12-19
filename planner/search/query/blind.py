"""Audit an external Swiss evaluation before inference, then compare paired results."""
import argparse
import json
from collections import Counter, defaultdict
from pathlib import Path

from audit import archive, names, norm, pattern, sources
from development import LANGS, cases
from evaluate import load_testset
from schema import validate


def read(path):
    with path.open() as stream:
        return list(map(json.loads, stream))


def prompts(directory):
    tasks = read(directory / 'tasks.jsonl')
    cards = {c['group']: c for c in tasks}
    if not tasks or len(cards) != len(tasks):
        raise ValueError('Empty or repeated task cards')
    for lang in LANGS:
        seen, pending = set(), cards.copy()
        for line in (directory / f'{lang}.tsv').read_text().splitlines():
            group, *texts = line.split('\t')
            if group not in pending or not texts:
                raise ValueError(f'{lang}-{group}: unknown, repeated or blank task')
            card = pending.pop(group)
            validate(card['request'])
            for i, text in enumerate(texts):
                key = f'{lang}-{group}-{i}'
                if not norm(text) or text != text.strip() or norm(text) in seen:
                    raise ValueError(f'{key}: empty, padded or duplicate query')
                seen.add(norm(text))
                yield dict(card, lang=lang, id=key, text=text)
        if pending:
            raise ValueError(f'{lang}: missing {len(pending)} tasks')


def overlaps(rows, prior, exposed):
    patterns = set(map(pattern, prior))
    entities = {n for r in prior for n in names(r['request'])}
    for r in rows:
        yield r, dict(text=norm(r['text']) in exposed, pattern=pattern(r) in patterns,
                      entity=bool(entities.intersection(names(r['request']))))


def audit(rows, files):
    prior = list(cases()) + load_testset(None)
    for part in archive().values():
        prior.extend(part)
    for path in files:
        prior.extend(read(path))
    exposed = {norm(t) for _, data in sources({'prior': prior}) for _, t in data}
    for r, matches in overlaps(rows, prior, exposed):
        if any(matches.values()):
            print(json.dumps(dict(id=r['id'], **matches)))


def paired(left, right):
    from interpretation import wilson

    def index(rows):
        by_id = {r['id']: r for r in rows if 'id' in r}
        if not by_id or len(by_id) != sum('id' in r for r in rows):
            raise ValueError('Missing or duplicate predictions')
        return by_id

    a, b = index(left), index(right)
    if a.keys() != b.keys():
        raise ValueError('Different samples')
    groups = defaultdict(lambda: defaultdict(list))
    for key, row in a.items():
        other = b[key]
        if row.get('style') != other.get('style') or any(
                row[k] != other[k] for k in ('group', 'lang', 'family', 'request', 'point', 'text')):
            raise ValueError(f'{key}: unmatched task')
        lang, family = row['lang'], row['family']
        cohort = family if family in ('edit', 'unsupported') else 'supported'
        labels = {cohort, f'{lang}/{cohort}', family, f'{lang}/{family}'}
        if cohort == 'supported' and (style := row.get('style')):
            labels.update({f'style/{style}', f'{lang}/style/{style}'})
        for name in labels:
            groups[name][lang, row['group']].append((row, other))
    for name, tasks in sorted(groups.items()):
        results = Counter(tuple(all(pair[i]['passed'] for pair in variants) for i in (0, 1))
                          for variants in tasks.values())
        a_ok = results[True, True] + results[True, False]
        b_ok = results[True, True] + results[False, True]
        yield dict(group=name, n=len(tasks), pin=a_ok, candidate=b_ok, gains=results[False, True],
                   losses=results[True, False], pin95=wilson(a_ok, len(tasks)), candidate95=wilson(b_ok, len(tasks)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument('--audit', type=Path, help='Directory with task cards and independent queries')
    mode.add_argument('--exclude', nargs=2, type=Path, metavar=('SAMPLE', 'TRAIN'),
                      help='Print training rows with no overlap with a retired sample')
    mode.add_argument('--compare', nargs=2, type=Path, metavar=('PIN', 'CANDIDATE'))
    parser.add_argument('--prior', type=Path, nargs='+', help='Training and development JSONL files')
    args = parser.parse_args()
    if args.audit:
        if not args.prior:
            parser.error('Supply all training and development inputs with --prior')
        audit(list(prompts(args.audit)), args.prior)
    elif args.exclude:
        sample, train = args.exclude
        held = list(prompts(sample))
        exposed = {norm(r['text']) for r in held}
        with train.open() as stream:
            for row, matches in overlaps(map(json.loads, stream), held, exposed):
                # Masking a bare name leaves no template. Text and entity checks still apply.
                if matches['pattern'] and pattern(row)[2] == '@':
                    matches['pattern'] = False
                if not any(matches.values()):
                    print(json.dumps(row, ensure_ascii=False))
    else:
        for report in paired(*map(read, args.compare)):
            print(json.dumps(report))
