"""Build name and spelling indexes from the package's place records."""
import json
import re
import unicodedata
from pathlib import Path

ROOT = Path(__file__).parent
ADDRESS_TERMS = json.loads((ROOT / 'web/address-terms.json').read_text())


def exact(s):
    s = unicodedata.normalize('NFC', s.lower())
    if s.isascii():
        return re.sub(r'[\W_]+', ' ', s).strip()
    return ' '.join(''.join(c if unicodedata.category(c)[0] in 'LNM' else ' ' for c in s).split())


LATIN = str.maketrans({'ß': 'ss', 'ø': 'o', 'ł': 'l', 'æ': 'ae', 'đ': 'd', 'œ': 'oe'})


def fold(key):
    if key.isascii():
        return key
    # Only Latin keyboard alternatives. Marks can be vowels or change a consonant.
    s = unicodedata.normalize('NFD', key.translate(LATIN))
    return unicodedata.normalize('NFC', re.sub(r'([a-z])[\u0300-\u036f]+', r'\1', s))


def norm(s):
    return fold(exact(s))


def dictionary(rows):
    entries = {}
    for row in rows:
        for word in row:
            key, canonical = norm(word), norm(row[0])
            entries[key] = None if key in entries and entries[key] != canonical else canonical
    return entries


WORDS = dictionary(ADDRESS_TERMS['words'])
SUFFIXES = sorted(((k, v) for k, v in dictionary(ADDRESS_TERMS['suffixes']).items()
                   if len(k) >= 2 and v), key=lambda pair: -len(pair[0]))


def street_norm(text):
    out = []
    for word in text.split():
        if WORDS.get(word):
            out.append(WORDS[word])
            continue
        for suffix, full in SUFFIXES:
            if len(word) > len(suffix) + 1 and word.endswith(suffix):
                word = word[:-len(suffix)] + ' ' + full
                break
        out.append(word)
    return ' '.join(out)


def index_search(db):
    db.executescript("""
      CREATE TABLE names(term TEXT,place_id INTEGER,PRIMARY KEY(term,place_id)) WITHOUT ROWID;
      CREATE TABLE compact_names(term TEXT,place_id INTEGER,PRIMARY KEY(term,place_id)) WITHOUT ROWID;
      CREATE VIRTUAL TABLE terms USING fts5(name,context,content='',detail=column,
        tokenize='unicode61 remove_diacritics 2 categories ''L* N* M*''',prefix='3');
    """)
    name_rows, compact_rows, text_rows = [], [], []

    def flush():
        db.executemany('INSERT OR IGNORE INTO names VALUES (?,?)', name_rows)
        db.executemany('INSERT OR IGNORE INTO compact_names VALUES (?,?)', compact_rows)
        db.executemany('INSERT INTO terms(rowid,name,context) VALUES (?,?,?)', text_rows)
        name_rows.clear()
        compact_rows.clear()
        text_rows.clear()

    for pid, name, aliases, kind, context in db.execute('SELECT id,name,aliases,kind,context FROM places'):
        if not aliases:
            continue
        # A common keyboard spelling can exhaust the compact lookup. Keep a literal-only index.
        mapped = {exact(s) for s in {name, *aliases.split(';')}}
        mapped.discard('')
        name_rows.extend((term, pid) for term in sorted(mapped))
        forms = set(mapped)
        for key in mapped:
            forms.add(fold(key))
            german = key.replace('ä', 'ae').replace('ö', 'oe').replace('ü', 'ue')
            if german != key:
                forms.add(fold(german))
        if kind == 'street':
            forms.update(street_norm(fold(term)) for term in list(forms))
        # In sorted order: the order of a set changes with the hash seed, and the pages with it.
        forms = sorted(forms)
        compact_rows.extend((term.replace(' ', ''), pid) for term in forms)
        text_rows.append((pid, ' '.join(forms), norm(context)))
        if len(text_rows) >= 10000:
            flush()
    flush()
    db.execute("INSERT INTO terms(terms) VALUES('optimize')")
    print('Building spelling dictionary', flush=True)
    db.executescript('''
      CREATE TABLE lexicon(term TEXT);
      INSERT INTO lexicon SELECT DISTINCT term FROM compact_names WHERE length(term) BETWEEN 5 AND 80;
      CREATE VIRTUAL TABLE fuzzy USING fts5(term,content='lexicon',detail=none,tokenize='trigram');
      INSERT INTO fuzzy(fuzzy) VALUES('rebuild');
      INSERT INTO fuzzy(fuzzy) VALUES('optimize');
      ANALYZE main;
    ''')
    db.commit()

