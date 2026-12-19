import json
import pytest
import lexicon
import schema
from artifacts import check_labels, label_contract, model_identity


def test_contract_json_is_generated_from_the_schema():
    assert schema.CONTRACT.read_text() == schema.contract_json(), 'Run python3 query/schema.py'


def test_training_defaults_only_unanchored_place_radii_to_the_rider():
    from gen.generate import build

    spans = [({"slot": "WHAT", "value": "bakery"}, "bakery"),
             ({"slot": "RADIUS", "value": {"value": .7, "unit": "km"}}, "within 700 metres")]
    assert build("places", spans)["where"] == {"scope": "here"}
    for scope in ("route", "view"):
        anchored = spans + [({"slot": "SCOPE", "value": scope}, scope)]
        assert build("places", anchored)["where"] == {"scope": scope}


def test_marks_json_is_generated_from_the_word_lists():
    assert lexicon.LOCAL.read_text() == lexicon.local_json(), 'Run python3 query/lexicon.py marks'
    assert lexicon.MARKS.read_text() == lexicon.marks_json(), 'Run python3 query/lexicon.py marks'


def test_label_order_is_part_of_the_model_contract(tmp_path):
    labels = label_contract()
    path = tmp_path / 'labels.json'
    path.write_text(json.dumps(labels))
    check_labels(tmp_path)
    labels['intents'] = list(reversed(labels['intents']))
    path.write_text(json.dumps(labels))
    with pytest.raises(ValueError, match='Model labels'):
        check_labels(tmp_path)
    path.unlink()
    with pytest.raises(FileNotFoundError):
        check_labels(tmp_path)


def test_runtime_identity_names_the_opened_model_files(tmp_path):
    names = ('labels.json', 'tokenizer.json', 'model.int8.onnx')
    for name in names:
        (tmp_path / name).write_bytes(name.encode())
    before = model_identity(tmp_path)
    assert set(before) == set(names)
    (tmp_path / 'model.int8.onnx').write_bytes(b'changed')
    assert model_identity(tmp_path)['model.int8.onnx'] != before['model.int8.onnx']
    (tmp_path / 'tokenizer.json').unlink()
    with pytest.raises(FileNotFoundError):
        model_identity(tmp_path)


@pytest.mark.parametrize('lang', ['en', 'de', 'fr', 'it'])
def test_training_distinguishes_route_points_and_sections(lang, monkeypatch):
    from gen.generate import Generator, Lang, parse

    monkeypatch.setattr(Lang, '_names', lambda self: {})
    generator = Generator(lang, seed=7, use_filter=True)
    template = '[water|WHAT=water] {SCOPE:edge}'
    generator.L.templates['places'] = [(template, parse(template))]
    covered = set()
    for edge in generator.L.banks['SCOPE']['edge']:
        generator.L.banks['SCOPE']['edge'] = [edge]
        # Two banks can render the same wording. Validate each in isolation.
        generator.seen.clear()
        row = generator.one('places')
        assert row, generator.stats['examples']
        where = row['request']['where']
        assert where['scope'] == 'route'
        covered.add((where['part'], where.get('section', False)))
    assert covered == {(part, section) for part in ('start', 'end') for section in (True, False)}


@pytest.mark.parametrize('lang', ['en', 'de', 'fr', 'it'])
def test_conversation_covers_each_spatial_constraint_and_names(lang, monkeypatch):
    from gen import expand
    from gen.generate import Generator, Lang, parse

    monkeypatch.setattr(Lang, '_names', lambda self: dict.fromkeys(
        ['towns', 'passes', 'peaks', 'huts', 'lakes', 'common'], ['Baden']) | {'biz': [parse('Hotel Adler')]})
    generate = expand.generate
    monkeypatch.setattr(expand, 'generate', lambda gen, intent, n, eligible: generate(gen, intent, 1, eligible))
    gen = Generator(lang, seed=53, use_filter=True)
    radius, edge, interval, day, nearby, business = [
        r['request'] for r in expand.conversation(gen, lambda rows: rows)]
    assert radius['radius']['unit'] == 'km' and radius['where'] == {'scope': 'here'}
    assert edge['where']['part'] in ('start', 'end')
    assert interval['where']['along']['ref'] in ('here', 'end')
    assert 'day' in day['where']
    assert nearby['where']['scope'] == 'here'
    assert business['type'] == 'place' and business['name']
    edge, interval, day, radius, business, refusal = [
        r['request'] for r in expand.conversation(gen, lambda rows: rows, constraints=True)]
    assert edge['where']['part'] in ('start', 'end')
    assert interval['where']['along']['ref'] in ('here', 'end')
    assert isinstance(day['where']['day'], int)
    assert radius['radius']['unit'] == 'km' and radius['where'] == {'scope': 'here'}
    assert business['type'] == 'place' and business['name']
    assert refusal['type'] == 'none'


@pytest.mark.parametrize('lang', ['en', 'de', 'fr', 'it'])
def test_short_queries_preserve_bare_names_and_numeric_modifiers(lang, monkeypatch):
    from gen import expand
    from gen.generate import Generator, Lang, parse

    monkeypatch.setattr(Lang, '_names', lambda self: dict.fromkeys(
        ['towns', 'passes', 'peaks', 'huts', 'lakes', 'common'], ['Baden']) | {'biz': [parse('Hotel Adler')]})
    generate = expand.generate
    monkeypatch.setattr(expand, 'generate', lambda gen, intent, n, eligible: generate(gen, intent, 1, eligible))
    gen = Generator(lang, seed=83, use_filter=True)
    name, term, day, edge, nearby, along, distance = [
        r['request'] for r in expand.short_queries(gen, lambda rows: rows)]
    assert name['type'] == 'place' and name['name']
    assert term['type'] == 'places' and 'where' not in term
    assert day['where']['day'] > 0
    assert edge['where']['part'] in ('start', 'end')
    assert nearby['where']['scope'] == 'here'
    assert along['where']['along']['to']['unit'] == 'km'
    assert distance['radius']['unit'] == 'km' and distance['where'] == {'scope': 'here'}
    lookup, command, combined, *rows = expand.short_queries(gen, lambda rows: rows, fallback=True)
    assert lookup['intent'] == 'places' and lookup['request']['where']
    assert command['intent'] == 'add_point' and command['request']['kind'] == 'stop'
    assert command['request']['point']['kind'] and command['request']['where']
    assert combined['request']['where']['day'] > 0
    assert combined['request']['where']['along']['ref'] in ('start', 'end')
    assert rows[0]['intent'] == 'none'
    assert all(r['request']['where']['section'] for r in rows[1:3])
    assert all(r['intent'] == 'places' and r['request']['where'] for r in rows[1:])
    assert {key for r in rows[1:] for key in r['request']['where']} >= {'part', 'along', 'day'}
    assert any('radius' in r['request'] for r in rows)


@pytest.mark.parametrize('lang', ['en', 'de', 'fr', 'it'])
def test_contrasts_keep_both_halves_and_change_only_the_edit_cue(lang, monkeypatch):
    from itertools import islice
    from random import Random
    from types import SimpleNamespace
    from gen.expand import contrasts, select
    from gen.generate import Generator, Lang

    monkeypatch.setattr(Lang, '_names', lambda self: {})
    generator = Generator(lang, seed=31, use_filter=True)
    tokenizer = SimpleNamespace(encode=lambda text: SimpleNamespace(ids=[1]))
    seen, batches = set(), []

    def eligible(batch):
        accepted = list(select(batch, tokenizer, seen, set(), set()))
        if accepted == batch:
            batches.append(batch)
            if len(batches) == 1:
                return batch[:1]
        return accepted

    lookup, edit = islice(contrasts(generator, Random(31), eligible), 2)
    assert [lookup, edit] == batches[1]
    assert lookup['text'] in edit['text']
    assert lookup['request']['where'] == edit['request']['where']
    assert lookup['request']['what'] == [edit['request']['point']['kind']]


def test_expansion_filters_after_noise_and_reserves_evaluation_names_and_patterns():
    from types import SimpleNamespace
    from audit import pattern
    from gen.expand import select

    def place(text):
        return dict(text=text, lang='en', intent='place', labels=['B-NAME'],
                    request={'type': 'place', 'name': text})

    tokenizer = SimpleNamespace(encode=lambda text: SimpleNamespace(ids=[1]))
    rows = [place('Davos'), place('DAVOS'), place('Chur'), place('Bern')]
    rows.append(dict(text='hotel', lang='en', intent='places', labels=['B-WHAT'],
                     request={'type': 'places', 'what': ['water']}))
    assert list(select(rows, tokenizer, {'chur'}, set(), {'bern'})) == [place('Davos')]
    assert not list(select([place('Davos')], tokenizer, set(), {pattern(place('Biel'))}, set()))


def test_archive_mix_replaces_filtered_rows_and_keeps_each_intent_share():
    from collections import Counter
    from types import SimpleNamespace
    from gen.expand import match_archive

    original = [dict(intent=i, id=n) for n, i in enumerate(['place', 'places', 'places'])]
    generator = SimpleNamespace(one=lambda intent: dict(intent=intent))
    sample = match_archive(generator, original, original[:1], 2, iter)
    assert [r['id'] for r in sample if 'id' in r] == [0]
    assert Counter(r['intent'] for r in sample) == {'place': 2, 'places': 4}
    with pytest.raises(ValueError, match='eligible place'):
        match_archive(generator, original, [], 2, lambda rows: iter(()))


def test_sentence_overlap_keeps_language_substrings_and_decoder_gold_separate():
    from audit import compare, decoder_inputs

    source = [('en', 'Straße   1'), ('de', 'am Straßenrand')]
    rows = [dict(id=i, lang='de', text=s, request={'type': 'none'})
            for i, s in enumerate(['STRASSE 1', 'Straße   1', 'am Straßenrand', 'Rand'])]
    hits = compare(rows, source)
    assert (hits['exact'], hits['normalized'], hits['sameExact'], hits['sameNormalized']) == (2, 3, 1, 1)
    assert hits['ids'] == [0, 1, 2] and hits['substringOnly'] == 1
    assert list(decoder_inputs('("place", "[A|NAME]", {"name": "B"})')) == ['A']
    source = '''
@pytest.mark.parametrize("phrase", ["[water|WHAT] at [the start|DAY]"])
def test_edge(phrase):
    test_decode("places", phrase, {})
    test_decode("places", "[food|WHAT] [nearby|SCOPE]", {"name": "B"})
'''
    assert sorted(decoder_inputs(source)) == ['food nearby', 'water at the start']


def test_development_tasks_are_matched_and_counted_once_per_language():
    from development import LANGS, cases
    from interpretation import score, summarize

    rows = list(cases())
    assert len({r['id'] for r in rows}) == len(rows)
    for row in rows:
        schema.validate(row['request'])
        row.update(score(row, {'crash': 'fixture failure'}))
    reports = [r for r in summarize(rows) if r['group'] in LANGS]
    assert len(reports) == len(LANGS)
    for report in reports:
        assert report['n'] == report['crash'] == len(rows) // len(LANGS)
        assert report['tasks'] == [0, len({r['group'] for r in rows})]


def test_correct_diagnostic_or_top_hit_cannot_hide_a_lost_limiter():
    from interpretation import score

    gold = {'type': 'places', 'what': ['restaurant'], 'where': {'day': 2, 'part': 'end'}}
    row = dict(text='dinner', request=gold, parsed=gold)
    result = score(row, dict(invoked=False, request={**gold, 'where': {'day': 2}}, top1=True))
    assert result['standalone'] and result['stage'] == 'bypass'
    assert result['dropped'] == ['where.part'] and result['silent'] and not result['passed']
    row.update(overflow=False, parsed={**gold, 'where': {'day': 1, 'part': 'end'}})
    result = score(row, dict(invoked=True, request=row['parsed'], top1=True))
    assert result['inferred'] and result['changed'] == ['where.day'] and not result['passed']
    result = score({**row, 'overflow': True}, dict(invoked=True, request={'type': 'place', 'name': 'dinner'}))
    assert not result['inferred'] and result['stage'] == 'overflow'


def test_refusal_excludes_parser_crashes_and_silent_edits():
    from interpretation import score

    none = {'type': 'none'}
    row = dict(text='x', request=none, parsed=none, overflow=False)
    fallback = dict(invoked=True, request={'type': 'place', 'name': 'x'}, submitted={'notice': 'fallback', 'count': 0})
    assert score(row, fallback)['passed']
    assert score({**row, 'parsed': None, 'parserError': 'invalid'}, fallback)['stage'] == 'crash'
    edit = {'type': 'reverse'}
    result = score({**row, 'parsed': edit}, dict(invoked=True, request=edit, submitted={'changes': [{'op': 'reverse'}]}))
    assert result['acceptedUnsupported'] and result['silentEdit'] and result['wrongEdit']


def test_stop_proposal_must_match_control_and_land_in_requested_interval():
    from interpretation import score

    gold = dict(type='add_point', kind='stop', point={'kind': 'cafe'}, where={'day': 2})
    row = dict(text='add coffee break day 2', request=gold, parsed=gold)
    point = dict(source='n1', kind='cafe')
    change = dict(op='add_point', kind='stop', point=point)
    result = dict(request=gold, allow=[point], submitted={'changes': [change]}, resolved={'changes': [change]})
    assert score(row, result)['passed']
    assert score(row, {**result, 'submitted': {}})['stage'] == 'edit'
    assert score(row, {**result, 'resolved': {}})['wrongEdit']
    assert score(row, {**result, 'allow': [dict(point, source='n2')]})['silentEdit']


def test_blind_comparison_pairs_whole_tasks_and_separates_controls(tmp_path):
    from blind import paired, prompts
    from development import LANGS

    tasks = [dict(group='a', family='business', style='keywords', request=dict(type='place', name='A'), point=[8, 47]),
             dict(group='b', family='unsupported', request=dict(type='none'), point=None)]
    (tmp_path / 'tasks.jsonl').write_text(''.join(json.dumps(t) + '\n' for t in tasks))
    for lang in LANGS:
        (tmp_path / f'{lang}.tsv').write_text('a\tA\tShow A\nb\tBuy tickets\n')
    pin = [dict(row, passed=True) for row in prompts(tmp_path)]
    current = [dict(row, passed=row['id'] not in ('en-a-1', 'de-b-0')) for row in reversed(pin)]
    reports = {r['group']: r for r in paired(pin, current)}
    assert reports['supported']['n'] == 4 and reports['supported']['losses'] == 1
    assert reports['en/supported']['candidate'] == 0 and reports['de/supported']['candidate'] == 1
    assert reports['unsupported']['losses'] == 1
    assert reports['style/keywords']['n'] == 4 and reports['en/style/keywords']['losses'] == 1
    with pytest.raises(ValueError, match='Different samples'):
        list(paired(pin, current[:-1]))
    (tmp_path / 'en.tsv').write_text('a\tA\ta\n')
    with pytest.raises(ValueError, match='duplicate'):
        list(prompts(tmp_path))
