"""Shared source classification for independently built search components."""
import json
from functools import cache
import re
from urllib.parse import parse_qs, unquote, urlsplit
from pathlib import Path

def values(d, keys):
    out = []
    for k in keys:
        v = d.get(k)
        if v:
            out.extend(v if isinstance(v, list) else [v])
    return list(dict.fromkeys(str(v) for v in out if v))


NAME_TAGS = ('name', 'name:de', 'name:en', 'name:fr', 'name:it', 'name:es', 'name:nl',
             'alt_name', 'loc_name', 'short_name', 'official_name', 'int_name')
LOCAL_NAME_TAGS = {
    'ch': ('name:rm', 'name:gsw'),
    'de': ('name:gsw',),
    'fr': ('name:gsw',),
    'gb': ('name:ga', 'name:gd', 'name:cy'),
    'ie': ('name:ga',),
    'it': ('name:lld',),
    'li': ('name:gsw',),
}


def names(p):
    local = LOCAL_NAME_TAGS.get(p.get('country_code'), ())
    return values(p.get('name', {}), NAME_TAGS + local)


SETTLEMENTS = ('city', 'town', 'village', 'hamlet', 'suburb', 'district', 'state', 'country')


def category(p):
    """The kind of a record: its settlement type, else the place kind that the search dump gives it
    (`host/obc-places/src/kind.rs`), else a kind from its OSM tag."""
    k, v = p['osm_key'], p['osm_value']
    if p.get('address_type') in SETTLEMENTS:
        return p['address_type']
    if p.get('kind'):
        return p['kind']
    if v == 'yes':
        return k
    if k == 'boundary':
        return 'locality'
    if p.get('address_type') == 'street':
        return 'street'
    return {'water': 'lake', 'doctors': 'doctor', 'charging_station': 'charging'}.get(v, v)


@cache
def unnamed_kinds():
    """Kinds retained without a name; settlements require a name."""
    root = Path(__file__).parent
    contract = json.loads((root / 'query/contract.json').read_text())
    rider = json.loads((root / 'place-kinds.json').read_text())
    return (set(contract['data']) - set(contract['kinds']['town']['data'])) | {
        kind for category in rider['categories'].values() for kind in category['kinds']}


def usable(p):
    # Photon derives postcode centroids from addresses without an OSM identity.
    return not (p['osm_key'] == 'place' and p['osm_value'] == 'postcode' and not p.get('object_type'))


def has_addresses(p):
    if not usable(p):
        return False
    street = p.get('address', {}).get('street', '')
    if category(p) == 'street':
        return bool(street or names(p))
    return bool(street and p.get('housenumber'))


def has_poi(p):
    if not usable(p):
        return False
    kind = category(p)
    # A raw OSM value alone cannot certify a refill. Only the baker sees the drinking-water tags.
    if not p.get('kind') and kind in ('spring', 'water_tap', 'water_point', 'fountain'):
        return False
    if kind in ('street', 'caravan_site', 'other_shelter', 'undrinkable_water'):
        return False
    if p.get('name') and names(p):
        return True
    return kind in unnamed_kinds() and not (p['osm_key'] == 'building' and p.get('housenumber'))


def wikipedia_identity(value, language=''):
    if not isinstance(value, str):
        return None
    value = value.strip()
    if value.startswith(('https://', 'http://')):
        url = urlsplit(value)
        host = url.hostname or ''
        if not host.endswith('.wikipedia.org') or url.fragment:
            return None
        language = host.removesuffix('.wikipedia.org')
        value = unquote(url.path.removeprefix('/wiki/')) if url.path.startswith('/wiki/') else parse_qs(url.query).get('title', [''])[0]
    elif not language:
        language, _, value = value.partition(':')
    if not re.fullmatch(r'[a-z][a-z0-9-]*', language) or not value or '#' in value:
        return None
    return f"{language}:{value.replace('_', ' ').strip()}"
