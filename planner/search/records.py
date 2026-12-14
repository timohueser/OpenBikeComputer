"""Shared source classification for independently built search components."""
import json
from functools import cache
import re
from urllib.parse import parse_qs, unquote, urlsplit
from pathlib import Path

def values(d, keys):
    out = []
    for k in keys:
        v = d.get(k, '')
        out.extend(v if isinstance(v, list) else [v])
    return list(dict.fromkeys(str(v) for v in out if v))


def names(d):
    return values(d, ['name', 'name:de', 'name:en', 'name:fr', 'name:it', 'name:es',
                      'name:nl', 'alt_name', 'loc_name', 'short_name', 'official_name', 'int_name'])


# OSM shelters that are no place to sleep. A roof over a picnic table is a rest place; a bus shelter, field shelter
# and the like get no record.
REST_SHELTERS = {'picnic_shelter', 'gazebo', 'pavilion', 'pergola', 'roof', 'sun_shelter'}
OTHER_SHELTERS = {'public_transport', 'field_shelter', 'smoking', 'changing_rooms', 'parking', 'wildlife_hide'}


def category(p):
    k, v = p['osm_key'], p['osm_value']
    if v == 'shelter':
        shelter = p.get('extra', {}).get('shelter_type')
        if shelter in REST_SHELTERS:
            return 'picnic_site'
    if k == 'mountain_pass':
        return 'pass'
    if v == 'yes':
        return k
    if p.get('address_type') in ('city', 'town', 'village', 'hamlet', 'suburb', 'district', 'state', 'country'):
        return p['address_type']
    if k == 'boundary':
        return 'locality'
    if p.get('address_type') == 'street':
        return 'street'
    return {'peak': 'summit', 'saddle': 'pass', 'camp_site': 'campsite',
            'alpine_hut': 'hut', 'wilderness_hut': 'hut', 'bicycle': 'bike_shop',
            'bicycle_repair_station': 'repair_station', 'station': 'train_station',
            'water': 'lake', 'doctors': 'doctor', 'charging_station': 'charging',
            'ferry_terminal': 'ferry', 'public_bath': 'shower'}.get(v, v)


@cache
def unnamed_kinds():
    """Kinds retained without a name; settlements require a name."""
    root = Path(__file__).parent
    contract = json.loads((root / 'query/contract.json').read_text())
    rider = json.loads((root / 'place-kinds.json').read_text())
    return (set(contract['data']) - set(contract['kinds']['town']['data'])) | {
        kind for kinds in rider.values() for kind in kinds}


def usable(p):
    # Photon derives postcode centroids from addresses without an OSM identity.
    return not (p['osm_key'] == 'place' and p['osm_value'] == 'postcode' and not p.get('object_type'))


def has_addresses(p):
    if not usable(p):
        return False
    street = p.get('address', {}).get('street', '')
    if category(p) == 'street' and names(p.get('name', {})):
        street = names(p.get('name', {}))[0]
    return bool(street and (p.get('housenumber') or category(p) == 'street'))


def has_poi(p):
    if not usable(p):
        return False
    kind, ns = category(p), names(p.get('name', {}))
    # A rider cannot pitch a tent at a caravan site or at a camp site with tents=no. The place tiles read this
    # database, so they leave both out too.
    if kind == 'caravan_site' or (kind == 'campsite' and p.get('extra', {}).get('tents') == 'no'):
        return False
    # A bus shelter, a smoking shelter and the like give a rider no shelter.
    if kind == 'shelter' and p.get('extra', {}).get('shelter_type') in OTHER_SHELTERS:
        return False
    return kind != 'street' and (bool(ns) or kind in unnamed_kinds()) and not (
        p['osm_key'] == 'building' and p.get('housenumber') and not ns)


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
