# AKM dimension sheet (draft)

Sources are in [CREDITS.md](CREDITS.md). "Photo" means measured on the primary side photograph (`references/side_akm_right_armemuseum_pd.jpg`) at 2.201 px/mm. "Estimate" means no licence-safe source gave the value. A later pass can correct it.

## Frame

- Units in this file are millimetres. The model uses metres.
- +z is forward, along the bore, to the muzzle. z = 0 is the rear face of the receiver, where the stock meets the receiver.
- +y is up. y = 0 is the bore axis.
- The primary photograph shows the right side of the rifle. The muzzle points to the right of the image.

## Scale of the primary photograph

- Scale: 2.201 px/mm. The overall length of a fixed-stock AKM is 880 mm. In the photo, the butt plate (rear-most pixel, x = 59) to the front lip of the slant brake (x = 1996) is 1937 px.
- Cross-check: the sight radius is 378 mm (published). In the photo, the rear sight notch (x = 1080) to the front sight post (x = 1903) is 823 px = 374 mm. The difference is -1.1 %. The post is hidden inside the hood, so its x is the hood centre.
- Second check (weaker): the barrel is 415 mm. With the muzzle at the brake collar (x about 1935), the breech face falls at x about 1022, which is in the ejection port. This agrees within about 20 mm, but the chamber position is not visible.
- The rifle is level in the photo: the dust cover top is at y = 100 px from x = 630 to x = 1075.
- The bore axis is at y = 175 px. This is the centre of the barrel and of the brake.
- The photograph is a museum photo, not an orthographic view. Expect up to about 2 % error from lens perspective. Parts nearer the camera (the charging handle, the selector) look a little larger.

## Whole weapon

| Item | mm | Source |
|---|---|---|
| Overall length, AKM fixed stock | 880 | Wikipedia "AKM" infobox; DIA DST-1110H-394-76 table VI |
| Overall length, AKMS stock open | 920 | Wikipedia "AKM" infobox |
| Overall length, AKMS stock folded | 655 | Wikipedia "AKM" infobox |
| Barrel length | 415 | Wikipedia "AKM" infobox; DIA table VI |
| Sight radius | 378 | Wikipedia "AKM" infobox |
| Bore / rifling | 7.62 mm, 4 grooves, right hand, 240 mm twist | Wikipedia "AKM" (Design details) |
| Weight, AKM, no magazine | 3.14 kg (DIA); 3.3 kg (Wikipedia) | DIA table VI; Wikipedia "AKM" infobox |
| Weight, AKMS, no magazine | 3.5 kg | Wikipedia "AKM" infobox |
| Muzzle velocity | 715 m/s | Wikipedia "AKM" infobox |
| Cyclic rate | 600 rds/min | Wikipedia "AKM" infobox |
| Height, front sight hood top to magazine floor plate | 244 | Photo |
| Height without magazine (hood top to grip bottom) | 182 | Photo |
| Width (receiver, without the charging handle) | about 50 | Estimate |
| Width over the charging handle and the selector | about 70 | Estimate |

## Parts measured on the photo

| Item | mm | Source |
|---|---|---|
| Stock, butt plate to receiver rear face | 236 | Photo |
| Butt plate height (heel to toe) | 92 | Photo |
| Stock height at the receiver | 43 | Photo |
| Receiver, rear face to front trunnion end | 254 | Photo |
| Receiver height, dust cover top to receiver bottom | 63 | Photo |
| Rear sight notch over the bore | 49 | Photo |
| Front sight hood top over the bore | 49 | Photo |
| Front sight post tip over the bore | about 45 | Estimate (hidden by the hood) |
| Pistol grip length (top rear to bottom rear) | 89 | Photo |
| Pistol grip depth at the top | 55 | Photo |
| Trigger guard length | 57 | Photo |
| Upper handguard length (incl. rear ring) | 105 | Photo |
| Lower handguard length | 150 | Photo |
| Gas block length (top) | 51 | Photo |
| Barrel diameter in front of the gas block | 14.5 | Photo |
| Muzzle brake length (collar to lower lip) | 32 | Photo |
| Muzzle brake diameter | 16.6 | Photo |

## Rear sight

| Item | Value | Source |
|---|---|---|
| Range settings | 100 m to 1000 m, in 100 m steps; a battle setting "П" (generic leaf marks: "П", 1 to 10) | Wikipedia "AKM" (100 to 1000 m, 100 m steps). The "П" mark is a common feature; model the leaf numbers as plain digits. |
| Leaf length (notch to hinge) | 62 | Photo |

## Magazines

No source gave magazine dimensions as numbers. Two measurements exist: the primary photo (magazine seated, so the top lugs are hidden in the magazine well), and DIA figure 90.1 (magazine loose, measured against the inch ruler in the figure, scale about 3.13 px/mm, +-3 %).

| Item | 30-round steel, primary photo | 30-round steel, DIA fig 90.1 | 40-round RPK | Source |
|---|---|---|---|---|
| Back (outer) edge chord, top to floor plate | 198 (below the receiver only) | 213 (whole magazine) | about 250 | Photo; DIA; Estimate |
| Front (inner) edge chord, top to floor plate | 138 (below the receiver only) | 177 (whole magazine, incl. the front lug) | about 215 | Photo; DIA; Estimate |
| Floor plate length | 59 | 62 | about 62 | Photo; DIA; Estimate |
| Depth at mid length | about 58 | 57 | about 57 | Photo; DIA; Estimate |
| Depth at the top, with lugs | 60 (at the receiver bottom) | 68 | about 68 | Photo; DIA; Estimate |
| Drop below the receiver bottom (lowest corner) | 168 | - | about 215 | Photo; Estimate |
| Body width | - | - | - | Estimate: about 26 for both |
| Weight, empty | 0.33 kg (steel); 0.24 kg ("bakelite") | - | not found | Wikipedia "AKM" |

The front chord in the photo (138 mm) and in the DIA figure (177 mm) do not agree well, even with about 20 mm hidden in the well. Use the photo for the seated shape (it is the primary), and the DIA figure for the hidden top end and the lugs. The magazine curves forward. The back edge is nearly straight for the top 60 mm, then it bends forward. See the `mag_back_*` and `mag_front_*` points in the landmark table.

The RPK 40-round values are estimates only: the 40-round magazine is a longer version of the 30-round magazine with the same top end. The DIA figure 126 shows it, but at an oblique angle that cannot be measured.

## 7.62x39 mm cartridge

| Item | mm | Source |
|---|---|---|
| Bullet diameter | 7.92 (CIP); 7.85 to 7.9 (SAAMI) | Wikipedia "7.62×39mm" infobox |
| Neck diameter | 8.60 | Wikipedia "7.62×39mm" |
| Shoulder diameter | 10.07 | Wikipedia "7.62×39mm" |
| Base diameter | 11.35 | Wikipedia "7.62×39mm" |
| Rim diameter | 11.35 | Wikipedia "7.62×39mm" |
| Rim thickness | 1.50 | Wikipedia "7.62×39mm" |
| Case length | 38.70 | Wikipedia "7.62×39mm" (the brief gave 38.6; the source gives 38.70) |
| Overall length | 56.00 | Wikipedia "7.62×39mm" |

## PSO-1 optical sight

| Item | Value | Source |
|---|---|---|
| Magnification | 4x | Wikipedia "PSO-1" |
| Objective diameter | 24 mm | Wikipedia "PSO-1" |
| Field of view | 6 degrees | Wikipedia "PSO-1" |
| Exit pupil | 6 mm | Wikipedia "PSO-1" |
| Eye relief | 80 mm (the brief said about 68 mm; the source gives 80 mm) | Wikipedia "PSO-1" |
| Length x width x height | 375 x 70 x 132 mm | Wikipedia "PSO-1" |
| Weight | 0.6 kg | Wikipedia "PSO-1" |
| Mount | Side-rail clamp, offset to the left of the receiver centre line | Wikipedia "PSO-1"; DIA figure 120 shows it |

The AKM needs a left-side scope rail (the "N" night-sight variants, AKMN) to take the PSO-1. A plain AKM has no rail.

## Photo landmarks

Measured on `references/side_akm_right_armemuseum_pd.jpg` (2050 x 650 px). px_per_mm = 2.2011. origin_px = (579, 175): z = (x - 579) / 2.2011, y = (175 - y_px) / 2.2011. The same data is in `references/landmarks.json`. Each point was placed by eye on zoomed, gridded crops. The expected error is 2 to 3 px (about 1 mm), except where the note says otherwise.

| Landmark | px (x, y) | z mm | y mm | Note |
|---|---|---|---|---|
| butt_plate_rear_top | 72, 184 | -230.3 | -4.1 |  |
| butt_plate_rear_bottom | 61, 385 | -235.3 | -95.4 |  |
| butt_plate_rear_extreme | 59, 370 | -236.2 | -88.6 | OAL reference end |
| stock_top_at_receiver | 579, 162 | 0.0 | 5.9 |  |
| stock_bottom_at_receiver | 579, 257 | 0.0 | -37.3 |  |
| stock_sling_swivel_rear | 150, 352 | -194.9 | -80.4 | stock bottom swivel plate, rear end |
| stock_sling_swivel_front | 228, 352 | -159.5 | -80.4 | stock bottom swivel plate, front end |
| stock_sling_swivel_loop_centre | 195, 360 | -174.5 | -84.0 |  |
| receiver_rear_top | 579, 160 | 0.0 | 6.8 | receiver side wall top at the rear (below the cover) |
| receiver_rear_bottom | 579, 242 | 0.0 | -30.4 |  |
| receiver_rear_tang_bottom | 595, 262 | 7.3 | -39.5 | lower tang under the stock |
| receiver_front_top | 1138, 140 | 254.0 | 15.9 | front trunnion end, at lower handguard rear |
| receiver_front_bottom | 1138, 238 | 254.0 | -28.6 |  |
| receiver_bottom_line_mid | 850, 240 | 123.1 | -29.5 | bottom line between grip and magwell |
| dust_cover_rear_curve | 610, 118 | 14.1 | 25.9 | rear end of the cover where it turns down |
| dust_cover_top_rear | 630, 100 | 23.2 | 34.1 |  |
| dust_cover_top_front | 1075, 100 | 225.3 | 34.1 | cover ends at the rear sight block |
| rear_sight_block_rear | 1075, 100 | 225.3 | 34.1 |  |
| rear_sight_block_front | 1238, 100 | 299.4 | 34.1 | front of block, at the upper handguard ring |
| rear_sight_base_top | 1200, 75 | 282.1 | 45.4 |  |
| rear_sight_leaf_hinge | 1217, 87 | 289.9 | 40.0 | leaf pivot (front of leaf) |
| rear_sight_slider | 1189, 77 | 277.1 | 44.5 | slider with catch, as photographed |
| rear_sight_notch_top | 1080, 68 | 227.6 | 48.6 | rear end of leaf; notch |
| ejection_port_rear | 930, 136 | 159.5 | 17.7 |  |
| ejection_port_front | 1072, 136 | 224.0 | 17.7 |  |
| ejection_port_top | 1000, 115 | 191.3 | 27.3 |  |
| ejection_port_bottom | 1000, 157 | 191.3 | 8.2 |  |
| charging_handle_centre | 1085, 133 | 229.9 | 19.1 | knob seen end-on; knob extends 1072-1095 x, 117-155 y |
| selector_pivot | 712, 182 | 60.4 | -3.2 |  |
| selector_tip | 925, 145 | 157.2 | 13.6 | lever fully up (safe); +-5 px |
| magwell_rear | 900, 236 | 145.8 | -27.7 | mag catch housing behind it at x 850-890 |
| magwell_front | 1036, 236 | 207.6 | -27.7 |  |
| mag_catch_paddle_tip | 872, 327 | 133.1 | -69.1 |  |
| mag_back_top | 902, 236 | 146.7 | -27.7 |  |
| mag_back_260 | 910, 260 | 150.4 | -38.6 |  |
| mag_back_310 | 922, 310 | 155.8 | -61.3 |  |
| mag_back_360 | 932, 360 | 160.4 | -84.0 |  |
| mag_back_410 | 952, 410 | 169.5 | -106.8 |  |
| mag_back_460 | 980, 460 | 182.2 | -129.5 |  |
| mag_back_510 | 1010, 510 | 195.8 | -152.2 |  |
| mag_back_550 | 1040, 550 | 209.4 | -170.4 |  |
| mag_back_585 | 1080, 585 | 227.6 | -186.3 |  |
| mag_bottom_back | 1132, 605 | 251.2 | -195.4 | floor plate rear corner |
| mag_front_top | 1035, 236 | 207.2 | -27.7 |  |
| mag_front_260 | 1025, 260 | 202.6 | -38.6 | front lug step |
| mag_front_310 | 1050, 310 | 214.0 | -61.3 |  |
| mag_front_360 | 1075, 360 | 225.3 | -84.0 |  |
| mag_front_410 | 1110, 410 | 241.2 | -106.8 |  |
| mag_front_450 | 1145, 450 | 257.1 | -124.9 |  |
| mag_front_480 | 1180, 480 | 273.0 | -138.6 |  |
| mag_bottom_front | 1210, 500 | 286.7 | -147.7 | floor plate front corner |
| grip_top_back | 610, 252 | 14.1 | -35.0 |  |
| grip_top_front | 730, 245 | 68.6 | -31.8 |  |
| grip_back_mid | 585, 405 | 2.7 | -104.5 |  |
| grip_bottom_back | 582, 445 | 1.4 | -122.7 |  |
| grip_bottom_lowest | 645, 470 | 30.0 | -134.0 |  |
| grip_bottom_front | 665, 465 | 39.1 | -131.8 |  |
| trigger_guard_rear_top | 727, 242 | 67.2 | -30.4 |  |
| trigger_guard_rear_bottom | 750, 322 | 77.7 | -66.8 |  |
| trigger_guard_front_bottom | 845, 322 | 120.8 | -66.8 |  |
| trigger_guard_front_top | 852, 252 | 124.0 | -35.0 | meets the mag catch housing |
| trigger_top | 777, 251 | 90.0 | -34.5 |  |
| trigger_face_mid | 766, 275 | 85.0 | -45.4 |  |
| trigger_tip | 792, 302 | 96.8 | -57.7 |  |
| lower_handguard_rear_top | 1140, 140 | 254.9 | 15.9 |  |
| lower_handguard_rear_bottom | 1140, 240 | 254.9 | -29.5 |  |
| lower_handguard_bottom_lowest | 1200, 247 | 282.1 | -32.7 |  |
| lower_handguard_front_top | 1470, 142 | 404.8 | 15.0 |  |
| lower_handguard_front_bottom | 1470, 220 | 404.8 | -20.4 |  |
| handguard_front_band_front | 1485, 181 | 411.6 | -2.7 | front retainer band 1470-1485 |
| upper_handguard_rear | 1238, 117 | 299.4 | 26.4 | metal ring; wood starts at x 1252 |
| upper_handguard_front | 1470, 117 | 404.8 | 26.4 | wood ends; band to 1485 |
| upper_handguard_top | 1360, 91 | 354.8 | 38.2 |  |
| upper_handguard_bottom | 1360, 142 | 354.8 | 15.0 |  |
| gas_tube_top | 1540, 105 | 436.6 | 31.8 | exposed tube with vent slots x 1500-1581 |
| gas_block_rear_top | 1601, 104 | 464.3 | 32.3 |  |
| gas_block_front_top | 1653, 104 | 487.9 | 32.3 |  |
| gas_block_front_face_top | 1714, 157 | 515.6 | 8.2 | front face slopes down 1653,104 -> 1714,157 |
| gas_block_bottom_front | 1714, 211 | 515.6 | -16.4 | incl. the lug / front sling loop under the block |
| gas_block_bottom_rear | 1655, 211 | 488.8 | -16.4 |  |
| barrel_top_mid | 1800, 158 | 554.7 | 7.7 |  |
| barrel_bottom_mid | 1800, 190 | 554.7 | -6.8 |  |
| cleaning_rod_mid | 1800, 202 | 554.7 | -12.3 | under the barrel, y 198-207 |
| cleaning_rod_tip | 1915, 205 | 607.0 | -13.6 | ends in the front sight base |
| front_sight_base_rear_bottom | 1872, 200 | 587.4 | -11.4 |  |
| front_sight_base_front | 1925, 175 | 611.5 | 0.0 |  |
| front_sight_hood_rear_top | 1890, 68 | 595.6 | 48.6 |  |
| front_sight_hood_front_top | 1919, 68 | 608.8 | 48.6 |  |
| front_sight_hood_top | 1903, 67 | 601.5 | 49.1 |  |
| front_sight_post_tip | 1903, 76 | 601.5 | 45.0 | ESTIMATE: post hidden by the hood |
| front_sight_side_window | 1899, 134 | 599.7 | 18.6 | access hole x 1884-1914, y 122-146 |
| muzzle_brake_rear | 1925, 175 | 611.5 | 0.0 | collar ring 1925-1935 |
| muzzle_brake_top_front | 1963, 159 | 628.8 | 7.3 | slant cut begins |
| muzzle_brake_end | 1996, 189 | 643.8 | -6.4 | lower lip, foremost point |
