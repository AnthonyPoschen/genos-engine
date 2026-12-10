"""Write the soldier v2 slot list (SPEC "Slots and options") as a mesh_do step list:
one set_slot per slot, inside to outside, each optional slot defaulting to its
first option, and the materials of the kit root parts."""
import argparse
import json

POUCHES = (("pouch_front_l", "rifle_mag_pouch"), ("pouch_front_c", "rifle_mag_pouch"), ("pouch_front_r", "rifle_mag_pouch"),
           ("pouch_side_l", "ifak"), ("pouch_side_r", "radio_pouch"), ("pouch_admin", "admin_pouch"), ("pouch_dump", "dump_pouch"))


def slot(name, order, option, part, optional=False):
    d = {"command": "set_slot", "name": name, "order": order, "options": [{"name": option, "parts": [part]}]}
    if optional:
        d["optional"] = True
        d["default"] = option
    return d


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("out", help="step list to write (JSON)")
    a = ap.parse_args()
    c = [slot("body", 0, "skin", "body"), slot("hair", 1, "short", "hair", True), slot("gloves", 2, "combat_gloves", "gloves", True),
         slot("bottom", 3, "ocp_trousers", "trousers"), slot("boots", 4, "combat_boots", "boots"),
         slot("knee_pads", 5, "knee_pads", "knee_pads", True), slot("top", 6, "ocp_coat", "coat"),
         slot("belt", 7, "rigger_belt", "belt", True), slot("armour", 8, "msv", "armour", True)]
    c += [slot(s, 9, k, s, True) for s, k in POUCHES]
    c += [slot("back", 10, "hydration_carrier", "back", True), slot("eyewear", 11, "apel_clear", "eyewear", True),
          slot("helmet", 12, "ihps_cover", "helmet", True), slot("holster", 13, "drop_holster", "holster", True)]
    for part, material in (("eyewear", "polymer_black"), ("helmet", "ocp_fabric"), ("armour", "ocp_cordura")):
        c.append({"command": "set_part_material", "name": part, "material": material})
    json.dump(c, open(a.out, "w"))
    print(f"{sum(1 for x in c if x['command'] == 'set_slot')} slots")


if __name__ == "__main__":
    main()
