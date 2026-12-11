# M4A1 dimension sheet

Sources are in [CREDITS.md](CREDITS.md). "Photo" means measured on the primary side photograph at 1.256 px/mm. "Estimate" means no licence-safe source gave the value; it is a best estimate and a later pass can correct it.

## Frame

- Units are metres. +z is forward (to the muzzle), +y is up, +x is the rifle's left side. The ejection port is on the right (-x).
- The bore axis is the line x = 0, y = 0.044.
- The rear face of the upper receiver is at z = -0.068. These anchors keep the old blockout's frame, so the soldier's copy of the rifle still lines up.
- The stock is modelled fully open (33.0 in).

## Whole weapon

| Item | Inches | mm | Model | Source |
|---|---|---|---|---|
| Overall length, stock open | 33.0 | 838 | butt z -0.312 to muzzle z 0.526 | FM 3-22.9 table 2-1 |
| Overall length, stock closed | 29.75 | 756 | (open length minus 82 mm) | FM 3-22.9 table 2-1 |
| Stock travel, four positions | 3.25 | 82 | 27 mm per position | FM 3-22.9; photo is position 2 (779 mm) |
| Barrel, bolt face to crown | 14.5 | 368 | crown at z 0.4795 | TC 3-22.9 table 2-1 |
| Muzzle device past the crown (A2) | 1.85 | 47 | z 0.4795 to 0.526 | Photo |
| Front sight post over the bore | 2.6 | 66 | post tip y 0.110 | Photo; also the iron sight line |

## Receivers

| Item | mm | Model | Source |
|---|---|---|---|
| Upper receiver, rear face to front face | 206 | z -0.068 to 0.138 | Photo |
| Upper receiver height (parting line to rail base) | 38 | y 0.032 to 0.070 | Photo |
| Upper receiver width | 27 | x ±0.0135 | Estimate |
| Top rail top over the bore | 31.8 | y 0.0758 | Photo |
| Rail slot pitch, slot width, top width | 10.0, 5.23, 21.2 | 20 teeth on the receiver | MIL-STD-1913; photo pitch 12.56 px |
| Ejection port | 80 x 21.5 | z 0.045 to 0.125 | Photo |
| Lower receiver width (fire control area) | 25 | x ±0.0125 | Estimate |
| Magazine well width | 31 | x ±0.0155 | Estimate (magazine 22.5 mm plus walls) |
| Magazine well front, flare | — | z 0.127 to 0.131, bottom y -0.024 | Photo |
| Trigger guard opening | 47 x 23 | z 0.001 to 0.048 | Photo |
| Pistol grip (A2), length down the back strap | 112 | bottom y -0.107 | Photo; width 29 mm is an estimate |

## Barrel and front end

| Item | mm | Model | Source |
|---|---|---|---|
| Barrel diameter under the handguard | 19 | r 0.0095 | Estimate |
| Barrel diameter, gas block to muzzle | 16.6 | r 0.0083 | Photo (21 px) |
| M203 mounting cut | 12.8 dia, 21 long | z 0.4045 to 0.4255 | Photo |
| Front sight base | 48 long | z 0.325 to 0.3755 | Photo |
| KAC M4 RAS | 165 long, 64 across the rails | z 0.1605 to 0.3253 | Photo |
| RAS vent holes | 7 per diagonal face, 22 mm pitch | 15 mm cell, about 10 x 16 mm after the inset | Photo |
| Delta ring | 49 dia | z 0.138 to 0.1605 | Estimate |

## Stock

| Item | mm | Model | Source |
|---|---|---|---|
| Receiver extension (buffer tube) | 29.2 dia | r 0.0146, to z -0.262 | Estimate (1.148 in carbine tube) |
| Castle nut | 35.6 dia | z -0.0835 to -0.0725 | Photo |
| Stock height, top to toe | 136 | y 0.067 to -0.069 | Photo |
| Stock width | 36 | x ±0.018 | Estimate |

## Attachments

Each attachment is its own mesh document. Its origin is the rifle socket of the same name as its slot.

| Socket | Rifle position (x, y, z) | Attachment frame |
|---|---|---|
| `optic` | 0, 0.0758, 0.05 (top of the receiver rail) | +y up from the rail top |
| `muzzle` | 0, 0.044, 0.4795 (bore, at the crown shoulder) | +z forward along the bore |
| `foregrip` | 0, 0.0122, 0.255 (face of the bottom rail) | -y down from the rail |
| `rail_side` | 0.0318, 0.044, 0.27 (face of the left rail) | +x out from the rail |
| `rail_top` | 0, 0.0758, 0.232 (face of the top RAS rail), rotation 0, 0, 90 | the rail-item frame turned so +x is up |
| `rail_side_r` | -0.0318, 0.044, 0.27 (face of the right rail), rotation 0, 0, 180 | the rail-item frame turned half round the bore |
| `magazine` | 0, 0.0129, 0.09 (top of the magazine well) | -y down |
| `grip_r`, `foregrip_l` | 0, -0.055, -0.05 and 0, -0.045, 0.255 | hand targets for IK |

| Attachment | Size (mm) | Key placement | Source |
|---|---|---|---|
| ACOG TA31 (M150 RCO) on a flat-top mount | body 148 long, bell 49 dia | optical axis 34 mm over the rail (64 mm over the bore) | FM 3-22.9 table 2-7 (5.8 in); axis height is an estimate |
| Red dot (Aimpoint CompM2, M68 CCO) | 129 long, 38 dia bells, 30 mm tube | axis 29 mm over the rail (61 mm over the bore), z 0.008 to 0.137 | Photo; FM table 2-7 (4.9 in, 2.5 in) |
| Holographic (EOTech 553 style) | 124 x 49 x 71, window 33 x 26 | hood at the rear | Retail specification (4.9 x 1.8 x 2.8 in) |
| Front sight, folding (rail_top) | base 32 long, folded 12 high | at the front of the top rail, z 0.284 to 0.316, 3 mm behind the front sight base; folded under every sight line | Estimate |
| Iron sights (rear BUIS, raised) | base 32 long | aperture 34 mm over the rail (66 mm over the bore), at z -0.05 | Iron sight line from the photo |
| A2 flash hider | 22.4 dia, 46.5 long, 5 slots over the top | bottom closed | Photo |
| Suppressor (QDSS-NT4 style) | 38.1 dia, 165 long | starts 10 mm behind the crown shoulder | Retail specification (1.5 x 6.5 in) |
| Vertical grip | 32 dia, 106 long | clamp 43 long | Estimate from the SOPMOD poster |
| Angled grip (AFG style) | 104 long, 32 deep at the rear | | Estimate |
| Flashlight with offset mount | 32 bezel, 126 long | light axis 20 mm out from the rail face and 32 mm to its side (below a side rail; beside the sight lines on the top rail) | Estimate from the SOPMOD poster |
| Compact laser (generic, rail_top) | 85 x 42 x 22 with its clamp | top rail, clamp on rail slots 8 to 11, body z 0.232 to 0.317 (5 mm behind the front sight base). The 45 degree offset mount holds rail slots 0 to 4 (z 0.164 to 0.208, at the receiver end), so both fit at the same time with rail slot 5 free between them | Estimate. The full size laser box needs the whole top rail |
| Laser box (AN/PEQ-2A style) | 165 x 50 x 26.5 with its clamp | left or right rail | FM table 2-7 (6.4 in, 1.2 in); the 50 mm width is an estimate. The box is 3.5 mm lower than the FM height, so on the top rail it stays 3 mm under the red dot's axis (y 0.1048). |
| 30-round STANAG magazine | 22.5 wide, about 66 front to back | 147 below the top of the well; two side ribs at 0.33 and 0.61 of the panel width from the front at the top, 0.37 and 0.67 at the bottom, 6.5 wide, 0.9 proud | Photo; ribs measured on `references/usgi_30rd_left_side.jpg` |
| 40-round PMAG-style magazine | 24.5 wide | 54 longer than the 30-round below the magwell's mouth, more curve; round-count window at 0.83 of the panel width from the front, four square panels at 0.52, grip bars at 0.13 | Magpul MAG233 (2-1/8 in longer); the side detail from `references/pmag_cereghino_2000.jpg` (a PMAG 30). Which edge the window is near is an estimate from that photograph. |
| Magazine seat (every magazine) | top y 0.0251, 3 mm under the magwell's top | the magazine runs up inside the well; the catch notch (left side) is z 0.049 to 0.057, y 0.007 to 0.011, round the mag catch's axis | Photo: the magazine release button centre is (407, 176) px, z 0.0503, y 0.0092 |

## Detail on the master

The high master carries the detail the game mesh bakes: bevels on every machined edge, the receiver rail's 20 teeth and the RAS rails' 4 x 16, seven real vents on each RAS diagonal, the open front sight window, the stock's side flutes (gaps between skin panels), A2 grip checkering, the takedown, pivot, hammer and trigger pins with heads, a grooved magazine release, the selector and bolt catch, castle nut lugs, delta ring ribs, and stamped markings: `PROPERTY OF U.S. GOVT`, `M4A1 CARBINE`, `CAL. 5.56 MM`, `SAFE` / `SEMI` / `AUTO`, `M4` and the rail numbers `R14` to `R28`. No maker's name or logo is stamped.

## Lower receiver controls

| Item | Model | Source |
|---|---|---|
| Magazine release (right side) | button r 4.9 mm at z 0.0503, y 0.0092, in a pocket with a fence round its top, front and bottom | Photo (the button and fence at 393 to 441 px) |
| Bolt catch (left side) | lever with a serrated paddle on a boss at the rear of the magwell, z 0.043 to 0.059 | Estimate: the left side is not on the photograph |
| Fire selector markings (left side) | SAFE forward of the selector hub, SEMI over it, AUTO behind it, each with a pointer tick toward the hub; recessed 0.3 mm with a paint fill | M4A1: SAFE, SEMI, AUTO. The M4's BURST is not on an M4A1, so it is not modelled. |
| Trigger | the blade hangs from the receiver and curves forward; the finger face (front) is concave | Photo, and the AR-15 trigger form |

## Not modelled in this pass

- The rear BUIS folded behind the optic, as the photograph shows it. Only the iron sights option has a rear sight. It is the largest part of the silhouette miss (about 1600 px of the photograph).
- The stock's sling slot is solid.

## Silhouette score

`build/iou.py`, photograph configuration (red dot, A2 flash hider, 30-round magazine, the stock one position in): IoU 0.843 with real openings kept (the trigger guard, the front sight window), 0.863 with openings filled in both (0.860 before the magazine seat and trigger changes).
