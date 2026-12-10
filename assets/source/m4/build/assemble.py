"""assemble.py DOC LOD OPTION... : import the attachment documents
(att/<option>.<lod>/doc.json) into DOC at their slot sockets, as a scratch
configuration to render. The slot is the option name's prefix."""
import json
import os
import sys

doc, lod, options = sys.argv[1], sys.argv[2], sys.argv[3:]
slot_of = {"optic": "optic", "muzzle": "muzzle", "foregrip": "foregrip", "rail": "rail_side", "sight": "rail_top", "mag": "magazine"}
cmds = []
for opt in options:
    slot = slot_of[opt.split("_")[0]]
    cmds.append({"command": "import_document", "path": os.path.abspath("att/%s.%s/doc.json" % (opt, lod)), "part": opt, "socket": slot})
json.dump(cmds, open(doc + ".import.json", "w"))
print(doc + ".import.json")
