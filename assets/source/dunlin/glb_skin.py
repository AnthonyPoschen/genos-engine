"""Attach Dunlin's native joints, vertex weights and clips to a trimesh GLB."""

import numpy as np
from scipy.spatial.transform import Rotation


def influences(mesh, vertices, joints):
    shape = (len(mesh["vertices"]) + 1, 4)
    indices = np.zeros(shape, dtype="<u2")
    weights = np.zeros(shape, dtype="<f4")
    for vertex, row in mesh["weights"]:
        if len(row) > 4:
            raise ValueError(f"Vertex {vertex} has more than four influences")
        for slot, (bone, weight) in enumerate(row):
            indices[vertex, slot] = joints[bone]
            weights[vertex, slot] = weight
    weights = weights[vertices]
    totals = weights.sum(axis=1, keepdims=True)
    if not np.isfinite(totals).all() or (weights < 0).any() or (totals <= 0).any():
        raise ValueError(
            "Each visible vertex needs nonnegative weights with a positive sum"
        )
    return indices[vertices], weights / totals


def samples(keys, duration):
    """Limit each Euler step to one degree before glTF interpolates quaternions."""
    times = np.array([key["time"] for key in keys])
    angles = np.array([key["rotation"] for key in keys])
    offsets = np.array([key.get("offset", [0, 0, 0]) for key in keys])
    changes = np.abs(np.diff(angles, axis=0)).max(axis=1)
    frames = [
        np.linspace(start, end, max(1, int(np.ceil(change))), endpoint=False)
        for start, end, change in zip(times[:-1], times[1:], changes, strict=True)
    ]
    frames.append([0, times[-1], duration])
    seconds = np.unique(np.concatenate(frames).clip(0, duration).astype("<f4"))

    def interpolate(values):
        return np.column_stack([np.interp(seconds, times, axis) for axis in values.T])

    turns = Rotation.from_euler("xyz", interpolate(angles), degrees=True)
    return seconds, turns.as_quat(), interpolate(offsets)


def animation(clip, nodes, rest, accessor):
    channels, samplers = [], []
    duration = clip["duration"] or max(t["keys"][-1]["time"] for t in clip["tracks"])
    for track in clip["tracks"]:
        name = track["bone"]
        seconds, turns, offsets = samples(track["keys"], duration)
        time = accessor("SCALAR", seconds)
        paths = {"rotation": turns}
        if offsets.any():
            paths["translation"] = rest[name] + offsets
        for path, values in paths.items():
            target = {"node": nodes[name], "path": path}
            channels.append({"sampler": len(samplers), "target": target})
            output = accessor(f"VEC{values.shape[1]}", values)
            samplers.append(
                {"input": time, "output": output, "interpolation": "LINEAR"}
            )
    return {"name": clip["name"], "channels": channels, "samplers": samplers}


def add_skin(mesh, vertices, buffers, tree):
    """Use trimesh's buffer postprocessor before it packs the final buffer views."""
    accessors = tree["accessors"]

    def accessor(kind, values):
        integer = values.dtype == np.dtype("<u2")
        data = values.astype("<u2" if integer else "<f4", copy=False)
        index = len(accessors)
        key = ("skin", index)
        entry = {
            "bufferView": len(buffers),
            "componentType": 5123 if integer else 5126,
            "type": kind,
            "count": len(data),
        }
        if kind == "SCALAR":
            entry.update(min=[float(data.min())], max=[float(data.max())])
        buffers[key] = data.tobytes()
        accessors[key] = entry
        return index

    bones = mesh["bones"]
    joints = {bone["name"]: i for i, bone in enumerate(bones)}
    indices, weights = influences(mesh, vertices, joints)
    attrs = tree["meshes"][0]["primitives"][0]["attributes"]
    attrs["JOINTS_0"] = accessor("VEC4", indices)
    attrs["WEIGHTS_0"] = accessor("VEC4", weights)

    nodes = tree["nodes"]
    roots = tree["scenes"][tree["scene"]]["nodes"]
    (anchor,) = roots
    (surface,) = nodes[anchor].pop("children")
    roots.append(surface)
    nodes[surface]["skin"] = 0
    positions = np.array([bone["position"] for bone in bones])
    inverse = np.tile(np.eye(4), (len(bones), 1, 1))
    inverse[:, 3, :3] = -positions
    node_ids = {name: len(nodes) + i for name, i in joints.items()}
    tree["skins"] = [
        {
            "skeleton": anchor,
            "joints": list(node_ids.values()),
            "inverseBindMatrices": accessor("MAT4", inverse),
        }
    ]
    nodes.extend({"name": name} for name in node_ids)
    rest = {}
    for bone in bones:
        name, parent = bone["name"], bone["parent"]
        rest[name] = positions[joints[name]]
        if parent is not None:
            rest[name] = rest[name] - positions[joints[parent]]
        nodes[node_ids[name]]["translation"] = rest[name].tolist()
        ancestor = anchor if parent is None else node_ids[parent]
        nodes[ancestor].setdefault("children", []).append(node_ids[name])

    if mesh.get("clips"):
        tree["animations"] = [
            animation(clip, node_ids, rest, accessor) for clip in mesh["clips"]
        ]
