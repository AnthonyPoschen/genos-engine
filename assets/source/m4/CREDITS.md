# M4A1 carbine: references and credits

The rifle body is `assets/meshes/m4_rifle.json`. The attachments are `assets/meshes/m4/*.json`. All geometry is new work, modelled for this project from the references below. No game asset, no copyrighted blueprint and no manufacturer drawing was used.

The dimension sheet is [DIMENSIONS.md](DIMENSIONS.md). The review renders in `review/` show the model against the primary reference.

A later change can put the high-detail master here as `master.gmesh`, beside these references, for `genos-mesh-build m4`.

## Primary set

The side view is one photograph of one rifle. It is the primary reference for all gross form (see the `mesh-references` skill). Its scale is 1.256 px/mm, measured from the 10 mm slot pitch of the rail in the photograph. Two other values agree with that scale: the front sight is 66 mm (2.6 in) over the bore, and the overall length is 779 mm, which is the second of the four stock positions (29.75 in closed to 33.0 in open).

| File | Shows | Source | Licence | Author / credit |
|---|---|---|---|---|
| `references/side_m4a1_peo_soldier.jpg` | M4A1 flat-top, right side: KAC M4 RAS, M68 CCO (Aimpoint CompM2), folded rear BUIS, A2 flash hider, 30-round magazine | https://commons.wikimedia.org/wiki/File:M4_PEO_Soldier.jpg (file https://upload.wikimedia.org/wikipedia/commons/8/8a/M4_PEO_Soldier.jpg) | Public domain (PD-USGov-Military-Army) | Photo courtesy of PEO Soldier, U.S. Army |

## Secondary references (structure only)

These references give the form of the attachments and the parts that the primary photograph does not show. Their surface wear is not copied.

| File | Shows | Source | Licence | Author / credit |
|---|---|---|---|---|
| `references/fm3-22-9_fig2-3_m4a1_top_and_rails.png` | Top view of the M4A1, the M4 adapter rail sections, the vertical forward grip | FM 3-22.9, *Rifle Marksmanship M16-/M4-Series Weapons*, 12 Aug 2008, figure 2-3, page 2-3. https://commons.wikimedia.org/wiki/File:FM_3-22.9_Rifle_Marksmanship_M16-_(and)_M4-Series_Weapons_August_2008.pdf | Public domain (U.S. Army field manual, "Approved for public release; distribution is unlimited") | Department of the Army. Cropped from a 200 dpi render of the page. |
| `references/fm3-22-9_fig2-15_rail_slots.png` | Side rail with the slot numbers R14 to R28 | Same manual, figure 2-15, page 2-11 | Public domain | Department of the Army. Cropped from a 200 dpi render of the page. |
| `references/sopmod_block1_kit.jpg` | SOPMOD Block I accessories: ACOG (4X day optical scope), ECOS-N (Aimpoint), backup iron sight, AN/PEQ-2, forward handgrip, sound suppressor, Visible Bright Light II | https://commons.wikimedia.org/wiki/File:SOPMOD_2-2005.jpg | Public domain (U.S. government work) | U.S. Special Operations Command poster, Feb 2005 |
| `references/sopmod_block2_phased.png` | SU-231/PEQ (EOTech 553 holographic sight), SU-237/PVS, gun lights | https://commons.wikimedia.org/wiki/File:SOPMOD_Block_I_Phased_replacements.png | Public domain ("Distribution Statement A - Approved for public release; distribution unlimited") | NSWC Crane slide, NDIA Small Arms Symposium 2007 (Lucius A. Taylor IV, Barry Gatewood) |
| `references/acog_m150_rco_peo.jpg` | M150 RCO (Trijicon TA31RCO ACOG) with mount, three-quarter view | https://commons.wikimedia.org/wiki/File:PEO_Trijicon_M150_RCO.jpg | Public domain (PD-USGov) | Photo courtesy of PEO Soldier |
| `references/acog_m150_rco_side_usmc.jpg` | M150 RCO, side view | https://commons.wikimedia.org/wiki/File:M150_RCO_ACOG.jpg | Public domain (PD-USGov) | U.S. Marine Corps Training Command |
| `references/an_peq2a.jpg` | AN/PEQ-2A infrared aiming light | https://commons.wikimedia.org/wiki/File:AN-PEQ-2A-aiminglight.jpg | Public domain | U.S. government |
| `references/pmag_cereghino_2000.jpg` | Magpul PMAG 30, side view | https://commons.wikimedia.org/wiki/File:Magpul_PMAG.jpg | CC BY 2.0 (https://creativecommons.org/licenses/by/2.0) | Joe Cereghino (Flickr: IMG_0531). Resized to 2000 px from the 5616 px original. |

## Dimension sources

| Value | Source |
|---|---|
| Barrel 14.5 in for the M4 and M4A1 | TC 3-22.9, *Rifle and Carbine*, 13 May 2016, table 2-1. Approved for public release; distribution is unlimited. https://www.armywriter.com/board/references/TC3-22x9.pdf |
| Overall length 29.75 in (buttstock closed), 33.0 in (open); four stock positions | FM 3-22.9 (2008), table 2-1 and paragraph 2-2 |
| M68 CCO 4.9 in long, 2.5 in high; ACOG 5.8 in long, 2.17 in high; AN/PEQ-2A 6.4 in long, 1.2 in high | FM 3-22.9 (2008), table 2-7 |
| Rail slot pitch 0.394 in (10 mm), slot width 0.206 in (5.23 mm), top width 0.835 in (21.2 mm) | MIL-STD-1913 (public U.S. military standard). The pitch is also measured on the photograph (12.56 px per slot). |
| EOTech 553: 4.9 x 1.8 x 2.8 in, window 1.20 x 0.85 in | Retail specification listings (for example https://www.cheaperthandirt.com/eotech-553-holographic-weapon-sight-65-moa-circle-with-1-moa-dot-quick-detach-lever-cr123-battery-picatinny-tan-553tan/FC-672294536512.html). Facts only; no image used. |
| KAC QDSS-NT4 suppressor: 6.5 in long, 1.5 in diameter | Retail specification listings (for example https://capitolarmory.com/knights-armament-556qdss-nt4-suppressor.html). Facts only. |
| PMAG 40 is 2-1/8 in longer than the PMAG 30; PMAG 40 maximum length 9.7 in | Magpul product information sheet MAG233 (https://magpul.com/media/wysiwyg/GIS/MAG233_PMAG_40_AR_M4_GEN_M3_GIS_01.pdf). Facts only. |

Every other value is measured on the primary photograph (see DIMENSIONS.md), or is an estimate that DIMENSIONS.md marks as one.
