"""Compare matching Genos viewer captures of a paired native bake.

Use the same camera, settings and crop for both screenshots. The pixel count
measures sensitivity to the map. It cannot establish a correct tangent basis.
"""
import argparse
from pathlib import Path

from PIL import Image, ImageChops


def compare(root, view, crop, threshold):
    paths = [root / mode / view for mode in ('lit', 'flat')]
    for path in paths:
        print(path, 'mtime_ns', path.stat().st_mtime_ns)
    lit, flat = [Image.open(path).convert('RGB') for path in paths]
    if lit.size != flat.size:
        raise ValueError('Viewer dimensions differ')
    if crop:
        x, y, right, bottom = crop
        if not (0 <= x < right <= lit.width and 0 <= y < bottom <= lit.height):
            raise ValueError('Expected a non-empty crop inside the capture')
        lit, flat = lit.crop(crop), flat.crop(crop)
    r, g, b = ImageChops.difference(lit, flat).split()
    peak = ImageChops.lighter(ImageChops.lighter(r, g), b)
    count = sum(peak.histogram()[threshold+1:])
    print('changed', count, 'of', lit.width*lit.height, 'peak', peak.getextrema()[1])
    return count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path, help='Native pair folder containing lit and flat')
    parser.add_argument('views', nargs='+', type=Path, help='Capture paths relative to each folder')
    parser.add_argument('--crop', type=int, nargs=4, metavar=('LEFT', 'TOP', 'RIGHT', 'BOTTOM'),
                        help='Region in pixels, excluding right and bottom (default full image)')
    parser.add_argument('--threshold', type=int, default=5,
                        help='Maximum ignored channel change, 0 to 254 (default 5)')
    parser.add_argument('--minimum', type=int, default=1,
                        help='Required changed pixel count in each capture (default 1)')
    args = parser.parse_args()
    if not 0 <= args.threshold < 255 or args.minimum < 1:
        parser.error('Expected threshold 0 to 254 and positive minimum')
    if any(p.is_absolute() or '..' in p.parts for p in args.views):
        parser.error('Use capture paths relative to lit and flat')
    lit, flat = [args.root / mode for mode in ('lit', 'flat')]
    files = {p.name for p in lit.glob('prop*')}
    if files != {p.name for p in flat.glob('prop*')} or 'prop.json' not in files:
        parser.error('Native mesh or sibling file sets differ or are missing')
    changed = {name for name in files if (lit / name).read_bytes() != (flat / name).read_bytes()}
    if changed != {'prop_normal.png'}:
        parser.error(f'Expected only the normal map to differ, found {sorted(changed)}')
    with Image.open(flat / 'prop_normal.png') as image:
        if image.convert('RGB').getextrema() != ((128, 128), (128, 128), (255, 255)):
            parser.error('Control normal is not neutral')
        with Image.open(lit / 'prop_normal.png') as source:
            if source.size != image.size:
                parser.error('Normal map sizes differ')
    counts = [compare(args.root, p, args.crop, args.threshold) for p in args.views]
    if min(counts) < args.minimum:
        raise SystemExit('Insufficient change. Check the capture, material and normal binding.')


if __name__ == '__main__':
    main()
