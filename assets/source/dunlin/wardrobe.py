"""Dunlin's native slot options, layer ownership and default export."""

import numpy as np

# One parent per piece of kit. Each item can be baked without the gear
# above it and removed without leaving behind a strap, stud or button.
groups = {
    "wearer": "face ear_l ear_r eye_l eye_r undershirt forearms hands shorts legs socks",
    "undershirt": "tee tee_collar",
    "hands": "hand_l hand_r",
    "legs": "leg_l leg_r",
    "socks": "sock_l sock_r",
    "field_coat": "coat placket shirt_collar breast_pockets",
    "long_sleeves": "sleeve_l sleeve_r cuff_l cuff_r button flag",
    "field_trousers": "trousers cargo_l cargo_r cargo_flap gusset",
    "leather_gloves": "glove_l glove_r",
    "desert_boots": "boot_l boot_r",
    "field_belt": "belt keepers buckle",
    "utility": "belt_pocket belt_flap belt_snap",
    "woodland_vest": "vest collar shoulder straps side_band tape loops",
    "left_pouch": "pocket_l flap_l tab_l snap_l",
    "right_pouch": "pocket_r flap_r tab_r snap_r",
    "water_pack": "pack pack_lid pack_strap hose hose_clip",
    "covered_helmet": "cover binding marker chin_strap nape slider chin_cup",
    "dust_goggles": "goggles goggle_band clasp",
    "patrol_cap": "crown bill cap_band cap_seams",
}


def option(name, parts, hides=""):
    return {"name": name, "parts": parts.split(), "hides": hides.split()}


def slot(name, order, *choices, without="", shapes=None):
    layer = {
        "name": name,
        "order": order,
        "optional": name != "body",
        "default": choices[0]["name"],
        "options": list(choices),
    }
    if without:
        layer["none"] = {"hides": without.split()}
    if shapes:
        layer.setdefault("none", {})["shapes"] = shapes
    return layer


def wardrobe(parts):
    slots = [
        slot("body", 0, option("base", "wearer")),
        slot("bottom", 1, option("desert", "field_trousers", "shorts legs")),
        slot("gloves", 1, option("leather", "leather_gloves", "hands")),
        slot("boots", 2, option("tan", "desert_boots", "socks")),
        slot(
            "top",
            2,
            option(
                "blouse",
                "field_coat long_sleeves",
                "undershirt forearms under_shirt",
            ),
            option(
                "rolled",
                "field_coat short_sleeves",
                "undershirt under_shirt",
            ),
            shapes={"pads_on_tee": 1.0},
        ),
        slot("belt", 3, option("webbing", "field_belt"), without="utility"),
        slot(
            "armour",
            4,
            option(
                "woodland",
                "woodland_vest",
                "breast_pockets shirt_collar under_collar under_vest",
            ),
            without="left_pouch right_pouch water_pack",
        ),
        slot("pouch_l", 5, option("general", "left_pouch")),
        slot("pouch_r", 5, option("general", "right_pouch")),
        slot("belt_bag", 5, option("utility", "utility")),
        slot("back", 5, option("hydration", "water_pack")),
        slot(
            "helmet",
            6,
            option("covered", "covered_helmet"),
            option("cap", "patrol_cap", "dust_goggles"),
            without="dust_goggles",
        ),
        slot(
            "eyewear",
            7,
            option("raised", "dust_goggles"),
            option("shades", "shades"),
        ),
    ]
    for name in groups:
        if name in parts:
            raise ValueError(f"Conflicting garment root {name}")
        parts[name] = {
            "name": name,
            "parent": None,
            "relation": {"kind": "unique"},
            "vertices": [],
        }
    for parent, children in groups.items():
        for child in children.split():
            if parts[child]["parent"] is not None:
                raise ValueError(f"Multiple parents for {child}")
            parts[child]["parent"] = parent
    owners = {}
    for layer in slots:
        for choice in layer["options"]:
            for name in choice["parts"]:
                if owners.setdefault(name, layer["name"]) != layer["name"]:
                    raise ValueError(f"Multiple slots claim {name}")
    roots = {k for k, v in parts.items() if v["parent"] is None}
    if owners.keys() != roots:
        raise ValueError(f"Unresolved parts: {owners.keys() ^ roots}")
    return slots


def worn_parts(slots, choices=None):
    """Expand the selected roots and their hides for the static GLB."""

    def expand(part):
        yield part
        for child in groups.get(part, "").split():
            yield from expand(child)

    shown = set()
    hidden = set()
    for layer in slots:
        active = (choices or {}).get(layer["name"], layer["default"])
        selected = (
            layer.get("none", {})
            if active == "none"
            else next(o for o in layer["options"] if o["name"] == active)
        )
        for part in selected.get("parts", []):
            shown.update(expand(part))
        for part in selected.get("hides", []):
            hidden.update(expand(part))
    return shown - hidden, hidden


def visible_faces(mesh, faces, choices=None):
    shown, hidden = worn_parts(mesh["slots"], choices)
    selected = np.zeros(len(mesh["vertices"]), dtype=bool)
    visible = np.ones(len(faces), dtype=bool)
    for part in mesh["parts"]:
        if not part["vertices"]:
            continue
        ids = np.array(part["vertices"]) - 1
        if part["name"] in shown:
            selected[ids] = True
        if part["name"] in hidden:
            # Each region hides its own whole faces. A shared boundary
            # between regions must never suppress a bridging triangle.
            excluded = np.zeros_like(selected)
            excluded[ids] = True
            visible &= ~excluded[faces].all(axis=1)
    return visible & selected[faces].all(axis=1)
