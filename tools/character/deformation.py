"""Pose-independent topology cache and local deformation measures for Genos meshes.

Compare the same surface in a sample_clip reply and its bind pose.
Changing the coordinate system or units of both leaves the measures unchanged.
"""

import itertools
from collections import Counter

import numpy as np


def chord_deviation(profile):
    """Largest 3D distance from an interior sample to the span between the ends.

    Follow the same surface landmarks across a crease in each pose. The
    unsigned result includes both dents and ridges, in the input units.
    """
    points = np.asarray(profile, dtype=float)
    if points.ndim != 2 or points.shape[1] != 3 or len(points) < 3 or not np.isfinite(points).all():
        raise ValueError("Expected at least three finite 3D positions")
    chord = points[-1] - points[0]
    length_sq = chord @ chord
    if length_sq == 0:
        raise ValueError("Profile endpoints must be distinct")
    offsets = points[1:-1] - points[0]
    along = np.clip(offsets @ chord / length_sq, 0, 1)
    return float(np.linalg.norm(offsets - along[:, None] * chord, axis=1).max())


def _dot(a, b):
    return np.einsum("ij,ij->i", a, b)


def _roll(quads):
    """Signed rotation of both pairs of opposite edges around their midline."""
    out = []
    for i in range(2):
        a, b, c, d = np.roll(quads, -i, axis=1).transpose(1, 0, 2)
        axis = (c - b) + (d - a)
        # Project both edges orthogonal to the line joining their midpoints.
        u, v = np.cross(axis, b - a), np.cross(axis, c - d)
        out.append(np.arctan2(_dot(axis, np.cross(u, v)), _dot(u, v) * np.linalg.norm(axis, axis=1)))
    return np.array(out).T


def _geometry(points, triangles, face_ids):
    a, b, c = points[triangles].transpose(1, 0, 2)
    u, v = b - a, c - a
    normal = np.cross(u, v)
    area = np.linalg.norm(normal, axis=1)
    bad = np.flatnonzero((area <= 0) | ~np.isfinite(area))
    if len(bad):
        raise ValueError(f"Collapsed or invalid triangle on face {face_ids[bad[0]]}")
    angles = np.arctan2(area[:, None], np.column_stack([_dot(u, v), _dot(-u, v - u), _dot(-v, u - v)]))
    return u, v, area, normal / area[:, None], angles


class DeformationScan:
    """Select faces in bind space once. Reuse the selection for every pose."""

    def __init__(self, mesh, part=None, bones=(), bounds=None):
        xyz = {i: p for i, *p in mesh["vertices"]}
        if len(xyz) != len(mesh["vertices"]):
            raise ValueError("Duplicate vertex IDs")
        weights = dict(mesh.get("weights", ()))
        keep = set(xyz)
        if part is not None:
            parts = {p["name"]: p["vertices"] for p in mesh.get("parts", ())}
            if part not in parts:
                raise ValueError(f"Unknown part {part}")
            keep.intersection_update(parts[part])
        if bounds is not None:
            lo, hi = np.array(bounds, dtype=float).reshape(2, 3)
            if not np.isfinite([lo, hi]).all() or np.any(lo > hi):
                raise ValueError("Invalid bind-space bounds")
            keep = {i for i in keep if all(l <= v <= h for l, v, h in zip(lo, xyz[i], hi, strict=True))}
        if bones:
            missing = set(bones) - {b["name"] for b in mesh["bones"]}
            if missing:
                raise ValueError(f"Unknown bones {sorted(missing)}")
            keep.intersection_update(
                i for i, row in weights.items() if any(n in bones and w > 0 for n, w in row)
            )
        self.faces = {}
        seen = set()
        for fid, loop in mesh["faces"]:
            if fid in seen:
                raise ValueError(f"Duplicate face ID {fid}")
            seen.add(fid)
            if not all(v in xyz for v in loop):
                raise ValueError(f"Missing bind vertex on face {fid}")
            if keep.issuperset(loop):
                self.faces[fid] = loop
        if not self.faces:
            raise ValueError("No complete faces in selection")
        self.vertex_ids = np.array(sorted({v for loop in self.faces.values() for v in loop}), dtype=int)
        self.rest = np.array([xyz[i] for i in self.vertex_ids], dtype=float)
        self.weights = weights
        self.index = {int(v): i for i, v in enumerate(self.vertex_ids)}
        tris, quads = [], []
        for fid, loop in self.faces.items():
            if len(loop) < 3 or len(set(loop)) != len(loop):
                raise ValueError(f"Invalid loop on face {fid}")
            if len(loop) == 4:
                quads.append((fid, *loop))
            tris.extend((fid, loop[0], a, b) for a, b in itertools.pairwise(loop[1:]))
        self.quad_ids = np.array([f[0] for f in quads], dtype=int)
        self.quads = np.searchsorted(
            self.vertex_ids, np.array([f[1:] for f in quads], dtype=int).reshape(-1, 4)
        )
        self.roll = _roll(self.rest[self.quads])
        self.face_ids = np.array([t[0] for t in tris])
        self.triangles = np.searchsorted(self.vertex_ids, np.array([t[1:] for t in tris]))
        u, v, self.area, _, self.angles = _geometry(self.rest, self.triangles, self.face_ids)
        self.length = np.linalg.norm(u, axis=1)
        self.factor = _dot(u, v) / self.length**2
        self.star = self._incident_area(self.area)
        edges = np.sort(
            np.stack([self.triangles.ravel(), np.roll(self.triangles, 1, axis=1).ravel()], 1), axis=1
        )
        _, inv, count = np.unique(edges, axis=0, return_inverse=True, return_counts=True)
        if np.any(count > 2):
            raise ValueError("Non-manifold edge in selected patch")
        order = np.argsort(inv.ravel(), kind="stable")
        self.pairs = order[np.repeat(count == 2, count)].reshape(-1, 2) // 3

    def _incident_area(self, area):
        return np.bincount(self.triangles.ravel(), weights=area.repeat(3))

    def fields(self, points):
        """Return metric arrays per triangle for positions ordered by vertex_ids."""
        u, v, area, n, angles = _geometry(points, self.triangles, self.face_ids)
        # The columns of the tangent map in a rest-orthonormal basis.
        # Its singular values measure stretch along every direction, even
        # when the strongest distortion runs diagonally across a face.
        a = u / self.length[:, None]
        b = (v - self.factor[:, None] * u) * (self.length / self.area)[:, None]
        aa, bb, ab = _dot(a, a), _dot(b, b), _dot(a, b)
        maximum = np.sqrt((aa + bb + np.hypot(aa - bb, 2 * ab)) / 2)
        gain = area / self.area
        crowd = self.star / self._incident_area(area)
        i, j = self.pairs.T
        folds = np.full(len(area), np.nan)
        turn = np.degrees(np.arccos(np.clip(_dot(n[i], n[j]), -1, 1)))
        np.fmax.at(folds, i, turn)
        np.fmax.at(folds, j, turn)
        twist = np.full(len(area), np.nan)
        aspect = np.full(len(area), np.nan)
        corner = np.full(len(area), np.nan)
        bend = np.full(len(area), np.nan)
        if len(self.quads):
            quads = points[self.quads]
            delta = _roll(quads) - self.roll
            roll = np.degrees(abs(np.arctan2(np.sin(delta), np.cos(delta)))).max(1)
            # Each quad contributes two consecutive triangles.
            use = np.isin(self.face_ids, self.quad_ids)
            twist[use] = roll.repeat(2)
            # Keep the internal diagonal separate from the joint angle
            # between adjacent faces. A nearly flat quad can border a sharp seam.
            first, second = n[use].reshape(-1, 2, 3).transpose(1, 0, 2)
            bend[use] = np.degrees(np.arccos(np.clip(_dot(first, second), -1, 1))).repeat(2)
            # Condition number of the bilinear patch at its centre. The
            # diagonal basis is a scaled rotation of the usual UV basis.
            d, e = (quads[:, 2:] - quads[:, :2]).transpose(1, 0, 2)
            dd, ee = _dot(d, d), _dot(e, e)
            product = np.linalg.norm(np.cross(d, e), axis=1)
            if np.any(product <= 0):
                raise ValueError(f"Collapsed quad on face {self.quad_ids[product.argmin()]}")
            condition = (dd + ee + np.hypot(dd - ee, 2 * _dot(d, e))) / (2 * product)
            aspect[use] = condition.repeat(2)
            sides = np.roll(quads, -1, axis=1) - quads
            sides /= np.linalg.norm(sides, axis=2, keepdims=True)
            cosine = (sides * np.roll(sides, 1, axis=1)).sum(2)
            corner[use] = np.degrees(np.arcsin(np.clip((-cosine).max(1), 0, 1))).repeat(2)
        return {
            "stretch": maximum,
            "compression": maximum / gain,
            "area_loss": 1 / gain,
            "area_gain": gain,
            "crowding": crowd[self.triangles].max(1),
            "shear_deg": np.degrees(abs(angles - self.angles).max(1)),
            "fold_deg": folds,
            "twist_deg": twist,
            "aspect": aspect,
            "corner_deg": corner,
            "bend_deg": bend,
        }

    def points(self, sample):
        """Order a native reply by selected vertex IDs."""
        xyz = {v["id"]: v["position"] for v in sample["vertices"]}
        if len(xyz) != len(sample["vertices"]):
            raise ValueError("Duplicate posed vertex IDs")
        try:
            return np.array([xyz[i] for i in self.vertex_ids], dtype=float)
        except KeyError as err:
            raise ValueError(f"Missing posed vertex {err.args[0]}") from err

    def dominant_bone(self, loop):
        influences = Counter()
        for i in loop:
            for bone, weight in self.weights.get(i, ()):
                influences[bone] += weight
        return max(influences, key=influences.get) if influences else None

    def groups(self, mesh, by):
        """Group triangle indices without cutting adjacency at region boundaries."""
        labels = {}
        if by == "bone":
            for fid, loop in self.faces.items():
                labels[fid] = self.dominant_bone(loop) or "(unweighted)"
        elif by == "part":
            parts = [(p["name"], set(p["vertices"])) for p in mesh.get("parts", [])]
            for fid, loop in self.faces.items():
                names = [name for name, ids in parts if ids.issuperset(loop)]
                labels[fid] = names[0] if len(names) == 1 else ("(overlap)" if names else "(unassigned)")
        else:
            raise ValueError(f"Unknown grouping {by}")
        rows = {}
        for k, fid in enumerate(self.face_ids):
            rows.setdefault(labels[fid], []).append(k)
        return {label: np.asarray(indices) for label, indices in rows.items()}

    def measure(self, sample, limits=None, *, peaks=None, peak_times=None, time=None):
        """Report the worst locations. Optionally accumulate each triangle's maxima in a clip."""
        result = {}
        for name, field in self.fields(self.points(sample)).items():
            if peaks is not None:
                if peak_times is not None:
                    if name not in peaks:
                        peak_times[name] = np.full(len(field), time, dtype=float)
                    else:
                        improved = (field > peaks[name]) | np.isnan(peaks[name])
                        peak_times[name][improved] = time
                if name in peaks:
                    np.fmax(peaks[name], field, out=peaks[name])
                else:
                    peaks[name] = field.copy()
            valid = field[np.isfinite(field)]
            if not len(valid):
                result[name] = {"value": None}
                continue
            k = int(np.nanargmax(field))
            face = int(self.face_ids[k])
            loop = self.faces[face]
            result[name] = {
                "value": float(field[k]),
                "p95": float(np.percentile(valid, 95)),
                "face": face,
                "vertices": list(loop),
                "bone": self.dominant_bone(loop),
                "rest_center": self.rest[[self.index[i] for i in loop]].mean(0).tolist(),
            }
            if limits and name in limits:
                result[name]["faces_over_limit"] = len(np.unique(self.face_ids[field > limits[name]]))
        return result

    def group_report(self, groups, peaks, peak_times, limits):
        """Keep the worst time in each region and distinguish existing bind faults."""
        bind = self.fields(self.rest)
        report = {}
        for label, indices in groups.items():
            faces = self.face_ids[indices]
            metrics = {}
            report[label] = {"faces": len(np.unique(faces)), "metrics": metrics}
            for name, values in peaks.items():
                region = values[indices]
                if not np.isfinite(region).any():
                    metrics[name] = {"value": None}
                    continue
                k = indices[np.nanargmax(region)]
                row = metrics[name] = {
                    "value": float(values[k]),
                    "face": int(self.face_ids[k]),
                    "time": float(peak_times[name][k]) if peak_times is not None else None,
                    "bind": float(bind[name][k]),
                }
                if name in limits:
                    above = np.unique(faces[region > limits[name]])
                    existing = faces[bind[name][indices] > limits[name]]
                    row["faces_over_limit"] = len(above)
                    row["new_faces"] = len(np.setdiff1d(above, existing))
        return report
