"""Select shuffled, release-matched or paired training rows for a development run."""
import argparse
import json
import os
import sys
from collections import Counter
from itertools import islice
from pathlib import Path
from random import Random
from unicodedata import name

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from audit import archive, names, norm, pattern, sources
from decode import decode
from development import LANGS, cases
from evaluate import load_testset
from gen.generate import Generator, SHARE, parse
from lexicon import WORDS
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


def generate(generator, intent, count, eligible):
    draws = (generator.one(intent) for _ in range(count * 40))
    rows = eligible(row for row in draws if row is not None)
    batch = list(islice(rows, count))
    if len(batch) != count:
        raise ValueError(f'Only {len(batch)} of {count} eligible {intent} queries')
    return batch


def match_archive(generator, original, retained, multiple, eligible):
    target = Counter(r['intent'] for r in original)
    kept = Counter(r['intent'] for r in retained)
    sample = retained.copy()
    for intent, n in target.items():
        count = n * multiple - kept[intent]
        sample.extend(generate(generator, intent, count, eligible))
    return sample


def focused(generator, eligible):
    templates = generator.L.templates.copy()
    for intent, marker, count in [
        ('places', '{SCOPE:edge}', 600), ('places', '{RADIUS:distance}', 500),
        ('places', '{ALONG:here}', 250), ('places', '{WHAT:single} (', 350),
        ('place', '{NAME:business}', 350),
    ]:
        generator.L.templates[intent] = [t for t in templates[intent] if marker in t[0]]
        yield from generate(generator, intent, count, eligible)


def conversation(generator, eligible, constraints=False):
    phrases = generator.L.data['constraints' if constraints else 'conversation']
    areas = [
        ('{SCOPE:boundary}', 3000), ('{ALONG:distance}', 2500),
        ('{DAY:numbered}', 2200), ('{RADIUS:distance} {SCOPE:rider}', 1500),
    ] if constraints else [
        ('{RADIUS:distance} {SCOPE:rider}', 10000), ('{SCOPE:edge}', 7000),
        ('{ALONG:interval}', 4500), ('{DAY:dated}', 4000), ('{SCOPE:here}', 2500),
    ]
    for area, count in areas:
        templates = [p.replace('AREA', area) for p in phrases['places']]
        generator.L.templates['places'] = [(p, parse(p)) for p in templates]
        yield from generate(generator, 'places', count, eligible)
    templates = [p.replace('BUSINESS', slot) for p in phrases['place']
                 for slot in ('{NAME:business}', '{NAME:biz_town}', '{NAME}')]
    generator.L.templates['place'] = [(p, parse(p)) for p in templates]
    yield from generate(generator, 'place', 1000 if constraints else 6500, eligible)
    if constraints:
        generator.L.templates['none'] = [(p, parse(p)) for p in phrases['unsupported']]
        yield from generate(generator, 'none', 600, eligible)


def short_queries(generator, eligible, fallback=False):
    def batch(intent, sources, count):
        generator.L.templates[intent] = [(s, parse(s)) for s in sources]
        return generate(generator, intent, count, eligible)

    terms = ['{WHAT:sg}', '{WHAT:plural}']
    if fallback:
        # A break noun is a search. Only an explicit instruction proposes a stop.
        commands = generator.L.data['constraints']['stop']
        for intent, phrases in [('places', ['{WHAT:break}']), ('add_point', commands)]:
            sources = [s for p in phrases for area in ('{DAY:short}', '{DAY:dated}', '{ALONG:short}', '{ALONG:interval}')
                       for s in (f'{area} {p}', f'{p} {area}')]
            yield from batch(intent, sources, 1200)
        along = generator.L.banks['ALONG']
        along['edge'] = [entry for entry in along['short'] if entry[1]['ref'] in ('start', 'end')]
        areas = ['{DAY:short} {ALONG:edge}', '{ALONG:edge} {DAY:short}']
        yield from batch('places', [f'{term} {area}' for term in terms for area in areas], 800)
        yield from batch('none', generator.L.data['constraints']['unsupported'], 600)
        generator.L.banks['SCOPE']['section'] = [
            ([parse(term) for term in phrases[generator.L.lang]], dict(scope='route', part=part, section=True))
            for part, phrases in WORDS['route_section'].items()]
        questions = [p.replace('AREA', '{SCOPE:section}') for p in generator.L.data['constraints']['places']]
        yield from batch('places', questions, 600)
        areas = [('{SCOPE:section}', 2000), ('{SCOPE:edge}', 2600), ('{SCOPE:short}', 1200), ('{SCOPE:here}', 1200),
                 ('{ALONG:interval}', 2200), ('{ALONG:short}', 1600), ('{DAY:numbered}', 1500),
                 ('{RADIUS:short} {SCOPE:rider}', 1900), ('{RADIUS:distance} {SCOPE:rider}', 1000)]
    else:
        yield from batch('place', ['{NAME}', '{NAME:business}', '{NAME:biz_town}'], 4500)
        yield from batch('places', terms, 500)
        areas = [('{DAY:short}', 2500), ('{SCOPE:short}', 2500), ('{SCOPE:here}', 2000),
                 ('{ALONG:short}', 3000), ('{RADIUS:short}', 2000)]
    for area, count in areas:
        sources = [s for kind in terms for s in (f'{kind} {area}', f'{area} {kind}')]
        yield from batch('places', sources, count)


VERBS = {'en': ('add', 'insert', 'include'), 'de': ('einplanen', 'einfügen', 'hinzufügen'),
         'fr': ('ajoute', 'insère', 'ajouter'), 'it': ('aggiungi', 'includi', 'inserisci')}


def paired_edit(row, rng):
    lang, text, lookup = row['lang'], row['text'], row['request']
    verb = rng.choice(VERBS[lang])
    labels = [tag.replace('-WHAT', '-POINT') for tag in row['labels']]
    if lang == 'de':
        text += ' ' + verb
        labels.append('O')
    else:
        text = verb + ' ' + text
        labels.insert(0, 'O')
    request = dict(type='add_point', point={'kind': lookup['what'][0]}, where=lookup['where'])
    return dict(intent='add_point', lang=lang, text=text, labels=labels, request=request)


def contrasts(generator, rng, eligible):
    templates = dict(generator.L.templates['places'])
    for slot, count in [('DAY:dated', 300), ('ALONG:mark', 300), ('SCOPE:edge', 400)]:
        source = '{WHAT:single} {' + slot + '}'
        generator.L.templates['places'] = [(source, templates[source])]
        kept = 0
        for _ in range(count * 40):
            row = generator.one('places')
            if not row:
                continue
            # Route edges are lookup-only. Keep each other lookup and edit together.
            batch = [row] if slot == 'SCOPE:edge' else [row, paired_edit(row, rng)]
            if len(batch[-1]['text']) > 80 or len(list(eligible(batch))) != len(batch):
                continue
            yield from batch
            kept += 1
            if kept == count:
                break
        else:
            raise ValueError(f'Only {kept} of {count} eligible {slot} examples')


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
    mode.add_argument('--contrast-from', type=Path, help='Replay prior training rows and add lookup/edit pairs')
    mode.add_argument('--focus-from', type=Path, nargs='+', help='Replay training sets and add spatial and business lookups')
    mode.add_argument('--conversation-from', type=Path, nargs='+', help='Mix prior rows with conversational lookups')
    mode.add_argument('--constraints-from', type=Path, nargs='+', help='Mix prior rows with route qualifiers and refusals')
    mode.add_argument('--short-from', type=Path, nargs='+', help='Mix prior rows with terse rider searches')
    mode.add_argument('--fallback-from', type=Path, nargs='+', help='Focus terse searches on spatial qualifiers')
    parser.add_argument('--exclude', type=Path, help='Additional evaluation rows in JSONL format')
    parser.add_argument('--seed', type=int, default=7)
    args = parser.parse_args()
    tokenizer = Tokenizer.from_file(str(args.base / 'tokenizer.json'))
    parts = archive()
    evaluation = list(cases()) + load_testset(None) + parts['dev']
    if args.exclude:
        with args.exclude.open() as source:
            evaluation.extend(map(json.loads, source))
    patterns = set(map(pattern, evaluation))
    if args.short_from or args.fallback_from:
        # A bare name has no surrounding phrasing. Reserve the actual entities below.
        patterns = {p for p in patterns if p[2] != '@'}
    entities = {name for row in evaluation for name in names(row['request'])}
    seen = {norm(text) for _, rows in sources({'evaluation': evaluation}) for _, text in rows}

    def eligible(rows):
        return select(rows, tokenizer, seen, patterns, entities)

    if args.per_language is None and os.environ.get('PYTHONHASHSEED') != '0':
        parser.error('Use PYTHONHASHSEED=0 for reproducible generation')
    replay_dirs = [args.contrast_from] if args.contrast_from else (
        args.focus_from or args.conversation_from or args.constraints_from or args.short_from or args.fallback_from)
    if replay_dirs:
        replay_seen = seen.copy()
        prior = {}
        for lang in LANGS:
            prior[lang] = []
            for directory in replay_dirs:
                with (directory / f'{lang}.jsonl').open() as source:
                    prior[lang].extend(map(json.loads, source))
            seen.update(norm(row['text']) for row in prior[lang])
    if args.archive_multiple is not None:
        if args.archive_multiple < 1:
            parser.error('Use a positive multiple')
        original = [row for row in parts['train'] if row['intent'] in SHARE]
        retained = list(eligible(original))
    # Even discarded release rows must not count as new examples.
    seen.update(norm(row['text']) for row in parts['train'])
    for lang in LANGS:
        filename = f'{lang}.jsonl'
        if replay_dirs:
            rng = Random(f'{args.seed}:{lang}')
            rng.shuffle(prior[lang])
            rows = select(prior[lang], tokenizer, replay_seen, patterns, entities)
            count = 3000 if args.short_from else 4000
            if args.conversation_from or args.constraints_from:
                count = 18000 if args.conversation_from else 5500
            sample = list(islice(rows, count))
            if len(sample) != count:
                parser.error(f'{lang} needs {count} eligible prior rows')
            generator = Generator(lang, args.seed, bool(args.focus_from or args.contrast_from))
            if args.short_from or args.fallback_from:
                sample.extend(short_queries(generator, eligible, fallback=bool(args.fallback_from)))
            elif args.conversation_from or args.constraints_from:
                sample.extend(conversation(generator, eligible, bool(args.constraints_from)))
            elif args.focus_from:
                sample.extend(focused(generator, eligible))
            else:
                sample.extend(contrasts(generator, rng, eligible))
        elif args.archive_multiple:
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
