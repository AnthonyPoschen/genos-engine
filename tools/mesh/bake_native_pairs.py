"""Bake native PBR maps from named mesh pairs and produce a flat-normal control.

Requires Pillow and genos-mesh-build. Run from the engine checkout. The lit
and flat folders each contain prop.json and its sibling maps. Projection
coverage includes closest-point fallback. Separated pairs isolate AO too.
"""
import argparse
import json
import math
from pathlib import Path
import shutil
import subprocess

from PIL import Image


def arguments():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--low', type=Path, required=True, help='Native cage JSON')
    ap.add_argument('--high', type=Path, required=True, help='Native master JSON')
    ap.add_argument('--out', type=Path, default=Path('genos-debug/native-pairs'),
                    help='Empty output directory (default genos-debug/native-pairs)')
    ap.add_argument('--tool', type=Path, default=Path('target/debug/genos-mesh-build'),
                    help='Build binary (default target/debug/genos-mesh-build)')
    ap.add_argument('--size', type=int, default=1024, help='Square atlas width (default 1024 px)')
    ap.add_argument('--distance', type=float, default=.006,
                    help='Inward and outward projection reach (default 0.006 mesh units)')
    ap.add_argument('--ao-radius', type=float, default=.02,
                    help='AO radius (default 0.02 mesh units)')
    ap.add_argument('--materials', type=Path, default=Path('assets/materials'),
                    help='Recipe directory (default assets/materials)')
    ap.add_argument('--material', action='append', default=[], metavar='PART=RECIPE',
                    help='Override material on both meshes. Repeat or quote *=RECIPE for all parts')
    ap.add_argument('--joined', action='store_true',
                    help='Allow projection and AO across parts as a diagnostic control')
    ap.add_argument('--max-misses', type=int, default=0,
                    help='Fail after writing the report if more than this many texels miss (default 0)')
    args = ap.parse_args()
    if args.max_misses < 0:
        ap.error('Use a nonnegative miss limit')
    if args.size < 1 or not all(0 < x < math.inf for x in (args.distance, args.ao_radius)):
        ap.error('Expected positive size and finite positive distances')
    if args.out.exists() and any(args.out.iterdir()):
        ap.error('Choose a new or empty --out directory')
    return args


def owners(mesh):
    by_vertex = {}
    names = set()
    for part in mesh['parts']:
        name = part['name']
        if not name or name in names or not part['vertices']:
            raise ValueError(f'Expected unique nonempty named parts, got {name!r}')
        names.add(name)
        for v in part['vertices']:
            if v in by_vertex:
                raise ValueError(f'Part {name} shares vertex {v}')
            by_vertex[v] = name
    if not names or set(by_vertex) != {v for v, *_ in mesh['vertices']}:
        raise ValueError('Expected one named part per vertex')
    used = set()
    for face, vertices in mesh['faces']:
        parts = {by_vertex[v] for v in vertices}
        if len(parts) != 1:
            raise ValueError(f'Face {face} spans multiple parts')
        used.update(parts)
    if used != names:
        raise ValueError(f'Parts without faces: {names - used}')
    return by_vertex


def sources(args):
    docs = [json.loads(path.read_text()) for path in (args.low, args.high)]
    low, high = [owners(doc['mesh']) for doc in docs]
    names = set(low.values())
    if names != set(high.values()):
        raise ValueError(f'Unpaired names: {names ^ set(high.values())}')
    override = {}
    for item in args.material:
        part, _, recipe = item.partition('=')
        if not recipe or part not in names | {'*'}:
            raise ValueError(f'Invalid material override: {item}')
        override[part] = recipe

    # Leave a gap larger than both the AO radius and projection reach between
    # adjacent X slabs, even when the high and low bounds differ.
    xs = [x for doc in docs for _, x, _, _ in doc['mesh']['vertices']]
    step = max(xs) - min(xs) + 2 * max(args.ao_radius, args.distance)
    offsets = {name: 0 if args.joined else i * step for i, name in enumerate(sorted(names))}
    original = docs[0]['mesh']['vertices']
    src = args.out / 'source'
    src.mkdir(parents=True, exist_ok=True)
    for target, doc, ids in zip(('cage', 'master'), docs, (low, high)):
        mesh = doc['mesh']
        for p in mesh['parts']:
            if p['name'] in override or '*' in override:
                p['material'] = override.get(p['name'], override.get('*'))
        mesh['vertices'] = [[v, x + offsets[ids[v]], y, z] for v, x, y, z in mesh['vertices']]
        (src / (target + '.json')).write_text(json.dumps(doc))
    return original, offsets


def main(args):
    original, offsets = sources(args)
    lit = args.out / 'lit'
    result = subprocess.run([
        args.tool, '--mode', 'cage', '--source', args.out / 'source', '--name', 'prop',
        '--out', lit, '--size', str(args.size), '--materials', args.materials,
        '--ao-samples', '8', '--format', 'json', '--cage-offset', str(args.distance),
        '--max-distance', str(args.distance), '--ao-radius', str(args.ao_radius), '--miss-map',
    ], check=True, stdout=subprocess.PIPE)
    report = json.loads(result.stdout)
    bake = report['bake']
    n, missed = bake['texels_baked'], bake['ray_misses']
    with Image.open(lit / 'prop_miss.png') as image:
        counts = {rgb: count for count, rgb in image.convert('RGB').getcolors()}
    if n <= 0 or counts.get((255, 32, 32), 0) != missed or counts.get((40, 180, 80), 0) != n - missed:
        raise ValueError('Projection report and miss map disagree or atlas is empty')

    prop = lit / 'prop.json'
    low = json.loads(prop.read_text())
    if {v[0] for v in original} != {v[0] for v in low['mesh']['vertices']}:
        raise ValueError('The bake changed cage vertex IDs')
    low['mesh']['vertices'] = original
    prop.write_text(json.dumps(low))
    flat = args.out / 'flat'
    flat.mkdir()
    for f in lit.glob('prop*'):
        shutil.copyfile(f, flat / f.name)
    Image.new('RGB', (args.size, args.size), (128, 128, 255)).save(flat / 'prop_normal.png')
    summary = dict(projection_coverage=(n - missed) / n, misses=missed,
                   projected=n - missed, sampled=n, max_distance_hit=bake['max_distance_hit'],
                   triangles=report['low_triangles'], joined=args.joined, pair_x_offsets=offsets)
    (args.out / 'coverage.json').write_text(json.dumps(summary, indent=2))
    print(json.dumps(summary))
    if missed > args.max_misses:
        raise SystemExit(f'{missed} projection misses exceed {args.max_misses}. See {lit / "prop_miss.png"}')


if __name__ == '__main__':
    main(arguments())
