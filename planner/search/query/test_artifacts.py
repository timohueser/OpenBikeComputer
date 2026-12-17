import json
import pytest
import lexicon
import schema
from artifacts import check_labels, label_contract, model_identity


def test_contract_json_is_generated_from_the_schema():
    assert schema.CONTRACT.read_text() == schema.contract_json(), 'Run python3 query/schema.py'


def test_marks_json_is_generated_from_the_word_lists():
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


def test_sentence_overlap_keeps_language_substrings_and_decoder_gold_separate():
    from audit import compare, decoder_inputs

    source = [('en', 'Straße   1'), ('de', 'am Straßenrand')]
    rows = [dict(id=i, lang='de', text=s, request={'type': 'none'})
            for i, s in enumerate(['STRASSE 1', 'Straße   1', 'am Straßenrand', 'Rand'])]
    hits = compare(rows, source)
    assert (hits['exact'], hits['normalized'], hits['sameExact'], hits['sameNormalized']) == (2, 3, 1, 1)
    assert hits['ids'] == [0, 1, 2] and hits['substringOnly'] == 1
    assert list(decoder_inputs('("place", "[A|NAME]", {"name": "B"})')) == ['A']
