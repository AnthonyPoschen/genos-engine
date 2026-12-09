# M17-class pistol dimension sheet

Sources are in [CREDITS.md](CREDITS.md). "Estimate" means the value is a best estimate from the published size class of the pistol, not measured on a matched photograph; a later pass with a licence-safe profile photograph can correct it.

## Frame

- Units are metres. +z is forward (to the muzzle), +y is up, +x is the pistol's left side.
- The bore is the line x = 0, y = 0. The muzzle is at z = 0.12. These keep the old pistol's sockets, so the soldier's grip and off-hand targets still line up.

## Sizes

| Item | mm | Model | Source |
|---|---|---|---|
| Overall length | 203 | slide z -0.083 to 0.120 | Estimate (full-size class, about 8 in) |
| Height, sights to base plate | 140 | y 0.0257 to -0.131 | Estimate (about 5.5 in) |
| Width across the controls | 35.5 | frame 31, controls 1 to 2 proud | Estimate (about 1.4 in) |
| Slide width, height | 25.5, 30 | y -0.0115 to 0.0185 | Estimate |
| Barrel | 119 | crown at z 0.12 | Estimate (4.7 in) |
| Grip angle | about 18 degrees | grip outline | Reference (structure) |
| Accessory rail | 3 slots | z 0.072 to 0.108 under the dust cover | Reference (structure) |

## Sockets

| Socket | Position (x, y, z) | Use |
|---|---|---|
| `grip_r` | 0, -0.05, -0.035 | the firing hand |
| `foregrip_l` | 0.055, -0.095, -0.045 | the support wrist: beside and under the grip, the hand wrapping the firing hand (soldier A3 round 3; it was 0.105, -0.005, -0.03, out at the bore's height) |
| `muzzle` | 0, 0, 0.12 | muzzle effects |
| `sight` | 0, 0.026, -0.062 | the rear sight, for aiming |

## Materials

The slide is `painted_steel` baked with `--param painted_steel.tint=0.42,0.33,0.22` (coyote). The frame, safeties and stippling are `polymer_tan` at its default tint (flat dark earth); the trigger and base plate `polymer_black`; small steel parts `parkerized_steel`.
