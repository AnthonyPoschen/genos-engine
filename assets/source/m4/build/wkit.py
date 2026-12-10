"""Weapon kit: emit mesh_do command lists for one weapon document at two
levels of detail from one description.

`hi` is the high master: bevelled edges with segments, many lathe segments,
rail teeth, vents, knurling, screws and stamped markings. `lo` is the game
mesh: the same outlines and placements, few segments, no small detail. The
command lists are the replayable record of the model (see the
hard-surface-weapons skill).
"""
import json
import math

# The primary photograph (assets/source/m4/references/side_m4a1_peo_soldier.jpg)
# to the rifle frame: 1.256 px/mm, muzzle tip at x 1004.5, bore at y 132.3.
PX_PER_M = 1256.0
MUZZLE_PX = 1004.5
BORE_PX = 132.3
MUZZLE_Z = 0.526
BORE_Y = 0.044
STOCK_SHIFT = -0.059  # the photograph's stock is one position short of fully open


def Z(px):
    return round(MUZZLE_Z - (MUZZLE_PX - px) / PX_PER_M, 5)


def Y(py):
    return round(BORE_Y - (py - BORE_PX) / PX_PER_M, 5)


def zy(points, shift=0.0):
    return [[round(Z(x) + shift, 5), Y(y)] for x, y in points]


class Doc:
    def __init__(self, lod):
        self.lod = lod
        self.hi = lod == "hi"
        self.cmds = []
        self.parts = {}
        self.made = set()
        # The part every stamp goes into; an attachment names its own, so it
        # imports into the rifle without a clash.
        self.marking_part = "markings"
        self.kind = {}

    # -- primitives ---------------------------------------------------------
    def _add(self, part, prim, at, rotate):
        cmd = {"command": "add_primitive", "rotate": rotate, "at": [round(v, 6) for v in at], "primitive": prim}
        if part in self.made:
            # A part name is unique: later pieces join it from the selection.
            self.cmds.append(cmd)
            self.cmds.append({"command": "part_add_verts", "name": part})
        else:
            cmd["part"] = part
            self.cmds.append(cmd)
            self.made.add(part)
        self.parts.setdefault(part, None)
        self.kind.setdefault(part, "lathe" if prim["kind"] == "lathe" else "box")

    def prism(self, part, outline, depth, x=0.0, bevel=0.0, seg=None, sink=0.0):
        """Side outline [[z, y], ...] extruded across x, centred on x.

        `sink`: on the master only, each side face sits this far inside the
        game mesh's. The bake takes the master surface NEAREST the game mesh
        along its normal (in or out), so detail standing on a face that
        coincides with the game mesh never bakes: the face under it wins at
        distance 0. Sink a face deeper than the detail on it stands (the
        engravings, the magazine ribs), and the detail is the nearest."""
        if self.hi:
            depth -= 2.0 * sink
        # The game mesh keeps the master's bevel where it is 0.8 mm or more,
        # in 2 steps (3 at 3 mm or more): the silhouette corners are round,
        # and the baked edge highlights sit on rounded geometry.
        if self.hi:
            b, s = bevel, (seg if seg is not None else 4)
        else:
            b = bevel if bevel >= 0.0008 else 0.0
            s = 3 if bevel >= 0.003 else 2
        prim = {"kind": "prism", "outline": outline, "depth": round(depth, 6), "bevel": round(b, 6), "segments": s if b > 0 else 1}
        self._add(part, prim, [x, 0.0, 0.0], [0, -90, 0])

    def prism_xy(self, part, outline, depth, z0=0.0, bevel=0.0, seg=None):
        """Cross-section [[x, y], ...] extruded along +z from z0 (a profile along the bore)."""
        if self.hi:
            b, s = bevel, (seg if seg is not None else 3)
        else:
            b, s = (bevel if bevel >= 0.0008 else 0.0), 2
        prim = {"kind": "prism", "outline": outline, "depth": round(depth, 6), "bevel": round(b, 6), "segments": s if b > 0 else 1}
        # A prism outline [a, b] maps to (z, y) under rotate [0, -90, 0]; with
        # rotate [0, 0, 0] it is (x, y) and the depth runs along z, centred.
        self._add(part, prim, [0.0, 0.0, z0 + depth / 2.0], [0, 0, 0])

    def lathe(self, part, profile, at, seg_hi=96, seg_lo=16, axis="z", closed=False):
        """Profile [[r, h], ...] turned about the axis through `at`, h along +axis."""
        rot = {"z": [90, 0, 0], "y": [0, 0, 0], "x": [0, 0, -90], "-x": [0, 0, 90]}[axis]
        # The game mesh takes at least half of the master's segments: tubes read round.
        segs = seg_hi if self.hi else max(seg_lo, seg_hi // 2)
        prim = {"kind": "lathe", "profile": [[round(r, 6), round(h, 6)] for r, h in profile], "segments": segs, "closed": closed}
        self._add(part, prim, at, rot)

    def box(self, part, lo, hi):
        size = [round(h - l, 6) for l, h in zip(lo, hi)]
        centre = [(l + h) / 2.0 for l, h in zip(lo, hi)]
        self._add(part, {"kind": "cuboid", "size": size}, centre, [0, 0, 0])

    def bbox(self, part, lo, hi, bevel=0.0006, seg=2):
        """A box with bevelled edges on the master (a prism of its side outline)."""
        if bevel <= 0:
            return self.box(part, lo, hi)
        if not self.hi:
            # A one-step chamfer on the game mesh.
            outline = [[lo[2], lo[1]], [hi[2], lo[1]], [hi[2], hi[1]], [lo[2], hi[1]]]
            b = min(max(bevel, 0.0005), 0.3 * min(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]))
            prim = {"kind": "prism", "outline": outline, "depth": round(hi[0] - lo[0], 6), "bevel": round(b, 6), "segments": 1}
            return self._add(part, prim, [(lo[0] + hi[0]) / 2.0, 0.0, 0.0], [0, -90, 0])
        outline = [[lo[2], lo[1]], [hi[2], lo[1]], [hi[2], hi[1]], [lo[2], hi[1]]]
        b = min(bevel, 0.45 * min(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]))
        self.prism(part, outline, hi[0] - lo[0], x=(lo[0] + hi[0]) / 2.0, bevel=b, seg=seg)

    def cyl(self, part, r, length, at, axis="z", seg_hi=48, seg_lo=10, chamfer=0.0):
        c = chamfer if self.hi else 0.0
        if c > 0:
            prof = [[0, 0], [r - c, 0], [r, c], [r, length - c], [r - c, length], [0, length]]
        else:
            prof = [[0, 0], [r, 0], [r, length], [0, length]]
        self.lathe(part, prof, at, seg_hi, seg_lo, axis)

    def array_last(self, count, offset):
        """Copy the last primitive's faces count times by offset (select_array)."""
        # add_primitive (and part_add_verts) leave the new piece selected.
        self.cmds.append({"command": "select_array", "count": count, "offset": [round(v, 6) for v in offset]})

    # -- detail (master only) --------------------------------------------------
    def screw_head(self, part, centre, normal_axis, r=0.0022, slot=True):
        """A domed screw head with a cross slot, its base on the surface."""
        if not self.hi:
            return
        prof = [[0, 0], [r, 0], [r, 0.0004], [r * 0.85, 0.0009], [r * 0.5, 0.0012], [0, 0.0013]]
        self.lathe(part, prof, centre, 32, 8, normal_axis)
        if slot:
            # The slot as two dark bars sunk into the dome (a groove for the bake).
            ax = {"x": 0, "-x": 0, "y": 1, "z": 2}[normal_axis.strip("-")]
            sgn = -1 if normal_axis.startswith("-") else 1
            for k in range(2):
                lo = list(centre)
                hi = list(centre)
                lo[ax] += sgn * 0.0008 if sgn > 0 else -0.0014
                hi[ax] += sgn * 0.0014 if sgn > 0 else -0.0008
                other = [i for i in range(3) if i != ax][k]
                cross = [i for i in range(3) if i != ax][1 - k]
                lo[other] -= r * 0.9
                hi[other] += r * 0.9
                lo[cross] -= 0.00025
                hi[cross] += 0.00025
                self.box(part, [min(a, b) for a, b in zip(lo, hi)], [max(a, b) for a, b in zip(lo, hi)])

    def knurl_panel(self, part, x_face, outward, zy_lo, zy_hi, pitch=0.0015, height=0.0004, clip=None):
        """Checkering: a grid of small four-sided pyramids on a face at x = x_face."""
        if not self.hi:
            return
        n_z = int((zy_hi[0] - zy_lo[0]) / pitch)
        n_y = int((zy_hi[1] - zy_lo[1]) / pitch)
        half = pitch * 0.5
        for i in range(n_z):
            for j in range(n_y):
                cz = zy_lo[0] + (i + 0.5) * pitch
                cy = zy_lo[1] + (j + 0.5) * pitch
                if clip and not clip(cz, cy):
                    continue
                prof = [[0, 0], [half * 1.41, 0], [0, height]]
                self._add(part, {"kind": "lathe", "profile": prof, "segments": 4}, [x_face, cy, cz], [0, 0, -90 * outward])

    def stamp(self, part, text, x_face, outward, z0, y0, height=0.0022, depth=0.00012, axis_u=1):
        """Stamped markings: the glyph pixels as small blocks proud of a side
        face at x = x_face (outward +1 for +x, -1 for -x), text running along
        +z (or -z on the right side so it reads from outside)."""
        if not self.hi:
            return
        # z0 is the centre of the line. Seen from +x the rifle points left,
        # so text there runs toward -z; seen from -x it runs toward +z.
        # Every stamp goes into one `markings` part (material stamped_marking:
        # no wear, so the letters neither wear nor wear a halo into the part
        # round them; dirt fills them like an engraving).
        part = self.marking_part
        px = height / 7.0
        run = -outward
        cz = z0 - run * len(text) * 6 * px / 2.0
        for ch in text.upper():
            rows = FONT.get(ch, FONT[" "])
            for r, line in enumerate(rows):
                for c, bit in enumerate(line):
                    if bit != "1":
                        continue
                    u = cz + c * px * run
                    zlo, zhi = sorted([u, u + px * run])
                    ylo = y0 + (6 - r) * px
                    xlo, xhi = sorted([x_face - depth * 0.5 * outward, x_face + depth * outward])
                    self.box(part, [xlo, ylo, zlo], [xhi, ylo + px, zhi])
            cz += 6 * px * run

    @staticmethod
    def glyph_rects(text, outward, z0, y0, height):
        """The pixel rectangles [(zlo, zhi, ylo, yhi)] of a line of text on a
        side face, laid out as stamp() lays it out (z0 is the line's centre,
        y0 its bottom)."""
        px = height / 7.0
        run = -outward
        cz = z0 - run * len(text) * 6 * px / 2.0
        out = []
        for ch in text.upper():
            for r, line in enumerate(FONT.get(ch, FONT[" "])):
                for c, bit in enumerate(line):
                    if bit == "1":
                        u = cz + c * px * run
                        zlo, zhi = sorted([u, u + px * run])
                        ylo = y0 + (6 - r) * px
                        out.append((zlo, zhi, ylo, ylo + px))
            cz += 6 * px * run
        return out

    def engrave(self, face_part, x_face, outward, height, texts=(), rects=(), depth=0.0003):
        """Recessed engraving on a flat side face at x = x_face (master only).

        A grid sheet lies on the game mesh's face over the text (the face
        part is sunk 0.4 mm on the master, see prism), with cells half a
        glyph pixel wide. The nodes inside the glyphs go down `depth` (0.3 mm; the bake keeps about 0.17 mm of a 0.2 mm groove),
        so each stroke is a V groove: the bake carries
        it into the normal and AO maps (a vertical wall is invisible to the
        bake's rays). The glyph cells join `<face_part>_engraving_fill`
        (stamped_marking), so the fill reads in the albedo; the sheet is
        `<face_part>_engraving`, a child of the face part. A sheet's edge is
        a step with no slope over the sunk face: it leaves no line in the
        normal map.
        texts: [(text, z_centre, y_bottom)] at `height`; rects: extra
        [(zlo, zhi, ylo, yhi)] (pointer ticks), snapped to the cells."""
        if not self.hi:
            return
        lift = 0.0  # the sheet on the game mesh's face; the face part is sunk (prism sink) deeper than `depth`
        cell = height / 14.0
        glyphs = list(rects)
        for text, z0, y0 in texts:
            glyphs += self.glyph_rects(text, outward, z0, y0, height)
        zlo = min(g[0] for g in glyphs) - 2 * cell
        zhi = max(g[1] for g in glyphs) + 2 * cell
        ylo = min(g[2] for g in glyphs) - 2 * cell
        yhi = max(g[3] for g in glyphs) + 2 * cell
        nz = int(math.ceil((zhi - zlo) / cell))
        ny = int(math.ceil((yhi - ylo) / cell))
        zc, yc = zlo + nz * cell / 2.0, ylo + ny * cell / 2.0
        sheet = face_part + "_engraving"
        fill = sheet + "_fill"
        xs = x_face + outward * lift
        # grid: local x spans world y, local z spans world z; normal outward.
        self._add(sheet, {"kind": "grid", "width": round(ny * cell, 7), "depth": round(nz * cell, 7), "cells_x": ny, "cells_z": nz},
                  [xs, yc, zc], [0, 0, -90 * outward])
        self.parts[sheet] = (None, face_part, None)
        node_y = [yc + (i - ny / 2.0) * cell for i in range(ny + 1)]
        node_z = [zc + (j - nz / 2.0) * cell for j in range(nz + 1)]

        def glyph_cell(i, j):
            if not (0 <= i < ny and 0 <= j < nz):
                return False
            cy, cz = (node_y[i] + node_y[i + 1]) / 2, (node_z[j] + node_z[j + 1]) / 2
            return any(g[0] <= cz <= g[1] and g[2] <= cy <= g[3] for g in glyphs)

        cells = {(i, j) for i in range(ny) for j in range(nz) if glyph_cell(i, j)}
        corner = {(i + a, j + b) for i, j in cells for a in (0, 1) for b in (0, 1)}
        down = {(i, j) for i, j in corner if all((i - a, j - b) in cells for a in (0, 1) for b in (0, 1))}
        eps = cell * 0.25
        xe = 0.00001

        def runs(nodes):
            for i in range(ny + 1):
                js = sorted(j for (ii, j) in nodes if ii == i)
                start = None
                for k, j in enumerate(js):
                    if start is None:
                        start = j
                    if k + 1 == len(js) or js[k + 1] != j + 1:
                        yield i, start, j
                        start = None

        def box(i, j0, j1):
            return {"command": "select", "by": "box", "op": "set",
                    "min": [round(xs - xe, 7), round(node_y[i] - eps, 7), round(node_z[j0] - eps, 7)],
                    "max": [round(xs + xe, 7), round(node_y[i] + eps, 7), round(node_z[j1] + eps, 7)]}

        # Vertex mode: a box in face mode tests face centres.
        self.cmds.append({"command": "select_mode", "mode": "vertex"})
        for i, j0, j1 in runs(corner):
            self.cmds.append(box(i, j0, j1))
            if fill in self.made:
                self.cmds.append({"command": "part_add_verts", "name": fill})
            else:
                self.cmds.append({"command": "add_part", "name": fill, "parent": sheet})
                self.made.add(fill)
        self.parts[fill] = ("stamped_marking", sheet, None)
        for i, j0, j1 in runs(down):
            self.cmds.append(box(i, j0, j1))
            self.cmds.append({"command": "select_move", "delta": [round(-outward * depth, 7), 0, 0]})
        self.cmds.append({"command": "select_mode", "mode": "face"})

    # -- parts, materials, output ------------------------------------------------
    def part(self, name, material, parent=None, color=None):
        self.parts[name] = (material, parent, color)

    def finish(self):
        out = list(self.cmds)
        for name, spec in self.parts.items():
            if spec is None:
                continue
            material, parent, _ = spec
            if parent:
                out.append({"command": "set_part_parent", "name": name, "parent": parent})
            if material:
                out.append({"command": "set_part_material", "name": name, "material": material})
        return out

    def uv_cmds(self, texture=4096):
        """Game-mesh UVs: a box projection (a seam wherever two faces take
        different sides), then every island packed at one texel density."""
        return [{"command": "project_uvs", "projection": "box", "size": 1},
                {"command": "pack_uvs", "texture_size": texture, "gap": 0.0005, "equalize": True}]

    def write(self, path):
        cmds = self.finish() + ([] if self.hi else self.uv_cmds())
        with open(path, "w") as f:
            json.dump(cmds, f)
        return len(self.cmds)


# A 5 x 7 font for stamped markings: upper case, digits and a few signs.
FONT = {
    " ": ["00000"] * 7,
    "A": ["01110", "10001", "10001", "11111", "10001", "10001", "10001"],
    "B": ["11110", "10001", "10001", "11110", "10001", "10001", "11110"],
    "C": ["01110", "10001", "10000", "10000", "10000", "10001", "01110"],
    "D": ["11110", "10001", "10001", "10001", "10001", "10001", "11110"],
    "E": ["11111", "10000", "10000", "11110", "10000", "10000", "11111"],
    "F": ["11111", "10000", "10000", "11110", "10000", "10000", "10000"],
    "G": ["01110", "10001", "10000", "10111", "10001", "10001", "01111"],
    "H": ["10001", "10001", "10001", "11111", "10001", "10001", "10001"],
    "I": ["01110", "00100", "00100", "00100", "00100", "00100", "01110"],
    "K": ["10001", "10010", "10100", "11000", "10100", "10010", "10001"],
    "L": ["10000", "10000", "10000", "10000", "10000", "10000", "11111"],
    "M": ["10001", "11011", "10101", "10101", "10001", "10001", "10001"],
    "N": ["10001", "11001", "10101", "10011", "10001", "10001", "10001"],
    "O": ["01110", "10001", "10001", "10001", "10001", "10001", "01110"],
    "P": ["11110", "10001", "10001", "11110", "10000", "10000", "10000"],
    "R": ["11110", "10001", "10001", "11110", "10100", "10010", "10001"],
    "S": ["01111", "10000", "10000", "01110", "00001", "00001", "11110"],
    "T": ["11111", "00100", "00100", "00100", "00100", "00100", "00100"],
    "U": ["10001", "10001", "10001", "10001", "10001", "10001", "01110"],
    "V": ["10001", "10001", "10001", "10001", "10001", "01010", "00100"],
    "W": ["10001", "10001", "10001", "10101", "10101", "10101", "01010"],
    "X": ["10001", "10001", "01010", "00100", "01010", "10001", "10001"],
    "Y": ["10001", "10001", "01010", "00100", "00100", "00100", "00100"],
    "0": ["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
    "1": ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
    "2": ["01110", "10001", "00001", "00010", "00100", "01000", "11111"],
    "3": ["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
    "4": ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
    "5": ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
    "6": ["00110", "01000", "10000", "11110", "10001", "10001", "01110"],
    "7": ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
    "8": ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
    "9": ["01110", "10001", "10001", "01111", "00001", "00010", "01100"],
    ".": ["00000", "00000", "00000", "00000", "00000", "01100", "01100"],
    "-": ["00000", "00000", "00000", "11111", "00000", "00000", "00000"],
    "/": ["00001", "00010", "00010", "00100", "01000", "01000", "10000"],
}
