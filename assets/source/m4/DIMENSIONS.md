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
| `magazine` | 0, 0.0129, 0.09 (top of the magazine well) | -y down |
| `grip_r`, `foregrip_l` | 0, -0.055, -0.05 and 0, -0.045, 0.255 | hand targets for IK |

| Attachment | Size (mm) | Key placement | Source |
|---|---|---|---|
| ACOG TA31 (M150 RCO) on a flat-top mount | body 148 long, bell 49 dia | optical axis 34 mm over the rail (64 mm over the bore) | FM 3-22.9 table 2-7 (5.8 in); axis height is an estimate |
| Red dot (Aimpoint CompM2, M68 CCO) | 129 long, 38 dia bells, 30 mm tube | axis 29 mm over the rail (61 mm over the bore), z 0.008 to 0.137 | Photo; FM table 2-7 (4.9 in, 2.5 in) |
| Holographic (EOTech 553 style) | 124 x 49 x 71, window 33 x 26 | hood at the rear | Retail specification (4.9 x 1.8 x 2.8 in) |
| Iron sights (rear BUIS, raised) | base 32 long | aperture 34 mm over the rail (66 mm over the bore), at z -0.05 | Iron sight line from the photo |
| A2 flash hider | 22.4 dia, 46.5 long, 5 slots over the top | bottom closed | Photo |
| Suppressor (QDSS-NT4 style) | 38.1 dia, 165 long | starts 10 mm behind the crown shoulder | Retail specification (1.5 x 6.5 in) |
| Vertical grip | 32 dia, 106 long | clamp 43 long | Estimate from the SOPMOD poster |
| Angled grip (AFG style) | 104 long, 32 deep at the rear | | Estimate |
| Flashlight with offset mount | 32 bezel, 126 long | light axis 30 mm out from the rail | Estimate from the SOPMOD poster |
| Laser box (AN/PEQ-2A style) | 163 x 50 x 30 | on the left rail; 30 mm out from the rail | FM table 2-7 (6.4 in, 1.2 in); the 50 mm width is an estimate |
| 30-round STANAG magazine | 22.5 wide, about 66 front to back | 147 below the top of the well | Photo |
| 40-round PMAG-style magazine | 24.5 wide | 54 longer than the 30-round, more curve | Magpul MAG233 (2-1/8 in longer) |

## Detail on the master

The high master carries the detail the game mesh bakes: bevels on every machined edge, the receiver rail's 20 teeth and the RAS rails' 4 x 16, seven real vents on each RAS diagonal, the open front sight window, the stock's side flutes (gaps between skin panels), A2 grip checkering, the takedown, pivot, hammer and trigger pins with heads, a grooved magazine release, the selector and bolt catch, castle nut lugs, delta ring ribs, and stamped markings: `PROPERTY OF U.S. GOVT`, `M4A1 CARBINE`, `CAL. 5.56 MM`, `SAFE` / `SEMI` / `AUTO`, `M4` and the rail numbers `R14` to `R28`. No maker's name or logo is stamped.

## Not modelled in this pass

- The rear BUIS folded behind the optic, as the photograph shows it. Only the iron sights option has a rear sight. It is the largest part of the silhouette miss (about 1600 px of the photograph).
- The stock's sling slot is solid.

## Silhouette score

`build/iou.py`, photograph configuration (red dot, A2 flash hider, 30-round magazine, the stock one position in): IoU 0.843 with real openings kept (the trigger guard, the front sight window), 0.860 with openings filled in both.
