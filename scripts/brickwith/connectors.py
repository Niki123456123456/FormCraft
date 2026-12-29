"""Generate BrickLib connector metadata from the export cache and LDCad shadow ZIP.

Requires numpy, complete.zip and ldrawunf.zip in .cache. Shadow source:
https://github.com/RolandMelkert/LDCadShadowLibrary/archive/9b1131fb1991f8c0bfc072325e4e12f6271aba35.zip
Adapted connector data CC BY-SA 4.0, see stud-types.json.
"""
import argparse
import collections
import functools
import itertools
import json
from pathlib import Path
import re
import struct
import zipfile

import numpy as np

HERE = Path(__file__).resolve().parent
CACHE = HERE / '.cache'
ASSETS = HERE.parents[1] / 'assets/bricklib'
I = np.eye(3)
Y = I[:, 1]
TO_GLB = np.diag([1., -1., -1.])


def archive(path, prefix):
    z = zipfile.ZipFile(path)
    return {f.lower()[len(prefix):]: (z, f) for f in z.namelist()
            if f.lower().startswith(prefix) and f.endswith('.dat')}


def read(index, name):
    for folder in ('parts/', 'p/'):
        if (item := index.get(folder + name)):
            return item[0].read(item[1]).decode(errors='replace').lower().replace('\\', '/')
    return ''


@functools.cache
def commands(name):
    lines = read(shadow, name).splitlines()
    return [(line.split()[2], dict(re.findall(r'\[(\w+)=([^\]]+)\]', line)))
            for line in lines if line.startswith('0 !ldcad snap_')]


def grid(spec):
    if not spec:
        yield np.zeros(3)
        return
    tokens = iter(spec.split())

    def axis():
        n = next(tokens)
        centered = n == 'c'
        count = int(next(tokens) if centered else n)
        return np.arange(count) - ((count - 1) / 2 if centered else 0)

    axes = [axis() for _ in range(len(spec.replace('c', '').split()) // 2)]
    steps = list(map(float, tokens))
    for coords in itertools.product(*(a * step for a, step in zip(axes, steps))):
        yield np.array(coords if len(coords) == 3 else [coords[0], 0, coords[1]])


def local_snap(d):
    """Only decode stud-sized cylinders and full-depth Technic bores."""
    section = d.get('secs', '').split()
    if len(section) < 3 or d.get('group'):
        return
    if d.get('gender') == 'm' and section == ['r', '6', '4']:
        yield 'open_stud' if d.get('id') == 'studo' else 'stud', 0, -1
    if d.get('gender') != 'f':
        return
    if ' '.join(section) in ('r 8 2 r 6 16 r 8 2', 'r 8 2 r 6 6 r 8 2'):
        half = (float(section[5]) + 4) / 2
        for sign in (-1, 1):
            yield 'pin_hole', half * sign - (0 if d.get('center') == 'true' else half), sign
    elif (section[0] in ('s', 'r') and section[1] == '6' and float(section[2]) >= 4
          and d.get('center') != 'true' and d.get('slide') != 'true'):
        yield 'antistud', 0, 1


def walk(name, parts, origin, matrix, ancestry=(), only_shadow=False):
    if name in ancestry:
        return
    path = ancestry + (name,)
    directives = commands(name)
    if not only_shadow and not any(op == 'snap_clear' and not d for op, d in directives):
        text = parts.get(name)
        if text is None:
            text = read(official, name)
        for line in text.splitlines():
            line = line.strip()
            if not line.startswith('1 '):
                continue
            fields = line.split(maxsplit=14)
            child = fields[14].strip()
            if child not in parts and 'parts/' + child not in official and not commands(child):
                continue
            if 'p/' + child in official and not commands(child) and not child.startswith(('stud', 'stug')):
                continue
            values = np.array(fields[2:14], float)
            yield from walk(child, parts, origin + matrix @ values[:3],
                            matrix @ values[3:].reshape(3, 3), path)
    for op, d in directives:
        if op not in ('snap_cyl', 'snap_incl'):
            continue
        pos = origin + matrix @ np.fromstring(d.get('pos', '0 0 0'), sep=' ')
        rot = matrix @ (np.fromstring(d['ori'], sep=' ').reshape(3, 3) if 'ori' in d else I)
        for shift in grid(d.get('grid')):
            start = pos + rot @ shift
            if op == 'snap_incl' and 'ref' in d:
                yield from walk(d['ref'], parts, start, rot, path, True)
            elif op == 'snap_cyl':
                for kind, delta, sign in local_snap(d):
                    yield kind, start + rot @ Y * delta, rot @ Y * sign


def bounds(path):
    with path.open('rb') as f:
        size = struct.unpack('<4I', f.read(16))[-1]
        f.read(4)
        doc = json.loads(f.read(size))
    acc = doc['accessors'][doc['meshes'][0]['primitives'][0]['attributes']['POSITION']]
    return np.round(np.array([acc['min'], acc['max']]) * 2500, 3)


def points(item, lo, hi):
    number = item['id']
    src = CACHE / (item['code'] + '.mpd')
    root = number.lower() + '.dat'
    parts = {}
    if src.exists():
        text = src.read_text().lower().replace('\\', '/')
        for section in re.split('^0 file ', text, flags=re.M)[1:]:
            name, _, data = section.partition('\n')
            if data.strip():
                parts[name.strip()] = data
        root = next(iter(parts), root)
    if number == '19482':
        root = '19482-f1.dat'
    if number == '2827':
        root = '53400.dat'
    found = {}

    def add(kind, pos, normal):
        if not (np.all(pos >= lo - .1) and np.all(pos <= hi + .1)):
            return
        if not .98 <= np.linalg.norm(normal) <= 1.02:
            return
        if kind in ('stud', 'open_stud'):
            tip = pos + 4 * normal
            if np.any(tip < lo - .1) or np.any(tip > hi + .1):
                return
        key = tuple(np.round(np.r_[pos / 20, normal / np.linalg.norm(normal)], 5))
        if key not in found or kind == 'open_stud':
            found[key] = kind

    for args in walk(root, parts, np.zeros(3), TO_GLB):
        add(*args)
    # Older flattened MPDs sometimes omit the subfile carrying bottom sockets.
    if 'antistud' not in found.values() and root in parts:
        for args in walk(root, {}, np.zeros(3), TO_GLB):
            if args[0] == 'antistud':
                add(*args)
    if 'antistud' not in found.values() and re.fullmatch(r'(?:Brick|Plate|Tile) \d+ x \d+(?: x \d+)?|Baseplate .*\(Thick\)', item['name']):
        for x in np.arange(lo[0] + 10, hi[0], 20):
            for z in np.arange(lo[2] + 10, hi[2], 20):
                add('antistud', np.array([x, lo[1], z]), -Y)
    # Flattened vendor parts with no primitive references. These contact planes
    # were measured from the GLB cylinder rims, in LDraw units (Y up).
    if number == '3766':
        for x, z in itertools.product(range(-50, 51, 20), range(-30, 31, 20)):
            if abs(x) == 50 and abs(z) == 30:
                continue
            add('stud', np.array([x, 0, z]), Y)
            add('antistud', np.array([x, -8, z]), -Y)
    if number == '68382':
        for x in (-30,-10,10,30):
            add('stud', np.array([x,0,0]), Y)
    if number == '21229':
        for x,z in [(0,0), (40,-20), (60,-60)]:
            add('stud', np.array([x,48,z]), Y)
    if number == 'GDS-90254':
        add('stud', np.array([0,11.41,.467]), np.array([0,.8704,.49235]))
        add('antistud', np.array([0,lo[1],0]), -Y)
    if number == 'GDS-90264':
        for y,z in [(10.233,9.666), (18.905,-8.356)]:
            add('stud', np.array([0,y,z]), np.array([0,.9011,.4336]))
        for z in (-10,10):
            add('antistud', np.array([0,lo[1],z]), -Y)
    if number == 'GDS-90196':
        found.clear()
        for x, z in itertools.product([-20, 0, 20], [-69.75, -49.75, -29.75, -9.75]):
            add('stud', np.array([x, 7.99, z]), Y)
            add('antistud', np.array([x, lo[1], z]), -Y)
    double = {'GDS-2233': ([0], [0], 4.5), 'GDS-1581': ([-10.13,10.13], [0], 4.63),
              'GDS-90248': ([-10,10], [-10,10], 4.5), 'GDS-90292': ([-10,10], [0], 4.5),
              'GDS-90293': ([0], [0], 4.5)}
    if number in double:
        xs, zs, height = double[number]
        for x, z in itertools.product(xs, zs):
            add('stud', np.array([x, hi[1]-height, z]), Y)
            add('stud', np.array([x, lo[1]+height, z]), -Y)
    side = {'GDS-2201': ([0], 7.68, 9.93), 'GDS-90190': ([9.75], 5.68, -4.07),
            'GDS-90192': ([-10,10], 5.68, -4.07), 'GDS-90193': ([9.75,29.75], -.18, 2.07)}
    if number in side:
        zs, y, side_y = side[number]
        for z in zs:
            add('open_stud', np.array([2.25, y, z]), Y)
            add('stud', np.array([-7.75, side_y, z]), -I[0])
            add('antistud', np.array([2.25, y-8, z]), -Y)
    if number == 'GDS-90140':
        add('stud', np.array([-17.75,-2.22,-2.22]), -I[0])
        add('antistud', np.array([22.25,-2.22,-2.22]), I[0])
        for x in (-8,12):
            add('open_stud', np.array([x,7.53,-2.22]), Y)
            add('open_stud', np.array([x,-2.22,7.53]), I[2])
    if number == 'GDS-90294':
        add('stud', np.array([7.5,5.88,0]), I[0])
    if number == 'GDS-90296':
        add('stud', np.array([0,4.91,0]), -Y)
    flat = {'14418': [(-17.63,0),(2.37,0)], '3688': [(0,.33)], 'GDS-90294': [(-2.25,0)],
            'GDS-90194': [(-8.81,9.75)], 'GDS-90295': [(-10,10),(30,30),(-30,-30)]}
    for x,z in flat.get(number, []):
        add('open_stud' if number == 'GDS-90194' else 'stud', np.array([x,hi[1]-4.5,z]), Y)
        add('antistud', np.array([x,lo[1],z]), -Y)
    # Collar centre, not the end of the shaft, meets the outside face of a beam.
    if number in ('3673', 'GDS-889', '4459', '61332', '6558', '32556', '4274', '32002'):
        kind = 'friction_pin' if 'with ' in item['name'].lower() and 'friction' in item['name'].lower() else 'pin'
        collar = -10 if number in ('6558', '32556') else 0
        for sign in ([-1] if number in ('4274', '32002') else [-1, 1]):
            add(kind, np.array([collar, 6.87 if number == '61332' else 0, 0]), I[:, 0] * sign)

    def clean(vec):
        return [int(v) if v == int(v) else float(v) for v in vec]

    return [dict(type=kind, position=clean(key[:3]), normal=clean(key[3:]))
            for key, kind in found.items()]


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('library', type=Path)
    parser.add_argument('shadow_zip', type=Path)
    parser.add_argument('out', type=Path)
    args = parser.parse_args()
    shadow = archive(args.shadow_zip, zipfile.ZipFile(args.shadow_zip).namelist()[0].lower())
    official = archive(CACHE / 'ldrawunf.zip', '') | archive(CACHE / 'complete.zip', 'ldraw/')
    catalog = json.loads((args.library / 'catalog.json').read_text())
    counts = collections.Counter()
    snapshot = {}
    for item in catalog:
        model = args.library / '3d_models' / (item['id'] + '.glb')
        connectors = points(item, *bounds(model)) if model.exists() else []
        item['connectorStatus'] = 'detected' if connectors else ('none_detected' if model.exists() else 'no_model')
        item['connectors'] = connectors
        if connectors:
            snapshot[item['id']] = connectors
        counts.update(c['type'] for c in connectors)
    print(len(snapshot), counts)
    args.out.mkdir(exist_ok=True, parents=True)
    # Keep one connector per line, preserving the original catalogue layout.
    def formatted(item):
        points = item.pop('connectors')
        head = json.dumps(item, indent=2, ensure_ascii=False)[:-2]
        body = ',\n    '.join(json.dumps(c) for c in points)
        body = '[\n    ' + body + '\n  ]' if body else '[]'
        return '  ' + (head + ',\n  "connectors": ' + body + '\n}').replace('\n', '\n  ')

    (args.out / 'catalog.json').write_text('[\n' + ',\n'.join(map(formatted, catalog)) + '\n]\n')
    (ASSETS / 'connectors.json').write_text(json.dumps(snapshot, separators=(',', ':')) + '\n')
