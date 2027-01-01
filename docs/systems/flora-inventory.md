# Flora inventory and gaps

The [botanical valley](flora-generation.md) has **56 recipes, 4 plant forms and 0 verified species**.
The [catalogue](../../crates/foliage/src/catalogue.rs) varies the seed within each form.
A seed changes one specimen. A regional mix changes which specimens grow together.
Neither establishes a species identity.

| [Generator](../../crates/foliage/src/procedural.rs) | Original slots | What the shape provides | What a new seed cannot supply |
|---|---|---|---|
| Fir | 0–11 (12) | Boughs, sprays and needles | Distinct needle bundles, cones or deciduous needle cycles |
| Broadleaf | 12–19 (8) | A trunk, forks and leaves | Palm fronds, buttresses or exposed prop roots |
| Shrub | 20–49 (30) | Several stems from one base | Creeping mats, fleshy pads or woody cones |
| Grass | 50–55 (6) | A tuft of blades with optional seed heads | Runners between tufts, branching bamboo stems or distinct head structures |

[Painted grass](../../crates/foliage/src/grass/meadow.rs) has its own `meadow::Species` values.
`Fescue`, `Ryegrass` and `WildOat` supply the brush and terrain. They add no valley slots.

## Reuse a garden specimen

The [garden generator](../../crates/foliage/src/procedural/garden.rs) adds fifteen recipes to the 56 valley defaults. They are provisional. The Thailand records in WCVP v16 list all five species as native. The links below use the accepted names and identifiers from the local inventory checked on 28 December 2026. Placement heights are design examples. Measurements, seasonality and field comparison remain open.

| Species | Recipe IDs | Example height | Silhouette to review |
| --- | --- | --- | --- |
| [Terminalia catappa](https://powo.science.kew.org/taxon/171034-1) | 56–58 | 11 m | [Tiered almond crown](https://www.nparks.gov.sg/florafaunaweb/flora/3/1/3181), broad leaves on lateral forks |
| [Ixora coccinea](https://powo.science.kew.org/taxon/753844-1) | 66–68 | 1.2 m | [Red flowers](https://ask.ifas.ufl.edu/publication/fp291) in clusters on a rounded shrub |
| [Crinum asiaticum](https://powo.science.kew.org/taxon/63796-1) | 76–78 | 1 m | [White lily](https://www.nparks.gov.sg/florafaunaweb/flora/1/8/1881) above arching leaves |
| [Zoysia matrella](https://powo.science.kew.org/taxon/1214917-2) | 86–88 | 0.15 m | [Manila grass](https://www.nparks.gov.sg/florafaunaweb/flora/2/5/2576) with a low spread of blade fans |
| [Nephrolepis biserrata](https://powo.science.kew.org/taxon/17160710-1) | 96–98 | 0.8 m | Sword fern with arching fronds and alternating folded leaflets |

Build with `cargo build --release -p genos-foliage-view`. Try each recipe with its default seed, then vary the seed to explore more shapes.

```sh
target/release/genos-foliage-view --export-plant 56 > almond.json
target/release/genos-foliage-view --export-plant 56 --seed 410 > almond-410.json
```

Save the recipe ID and seed with each choice. The JSON also gives the name and a triangle array. Each triangle holds an sRGB byte triplet followed by three XYZ points. The root is at the origin. Scale all three axes by the desired height in metres. Use both sides of leaves. The `solid` array lists zero-based triangle indices for the almond trunk. The other garden plants have no collision surface. Share one mesh for all placements of the same specimen. Rebuild after a generator revision changes.

## Worldwide inventory

The [inventory query](flora-inventory.sql) builds a research database outside the engine.
It selects accepted names at species rank from Govaerts R (ed.), 2026.
[World Checklist of Vascular Plants, v16](https://doi.org/10.34885/egs6-cp24), Royal Botanic Gardens, Kew, 4 June 2026, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).
The extract keeps selected fields and links each distribution record to the accepted species ID.

| Filter | Count |
|---|---:|
| Accepted vascular species, including 7,700 flagged hybrids | 365,813 |
| Grass family (Poaceae), including bamboo | 12,484 |
| Growth form contains `tree` | 58,155 |
| Growth form contains `shrub`, including subshrubs | 92,715 |
| Growth form contains both terms | 19,006 |
| Missing growth form | 86,732 |
| Distribution records | 1,364,592 |

The categories overlap. A species can grow as a tree or shrub.
The inventory omits synonyms, infraspecific ranks and nonvascular plants such as mosses.
It includes 21 species without distribution records. Some records specify only a continent or region.
The first export has 21 generic species and 365,792 missing species.
The game loads only its compiled catalogue. SQLite holds a searchable snapshot for authors.

## Query coverage

Run the [query tool](../../scripts/rust-tools/src/bin/flora-coverage.rs) from the repository root after the [first build](#build-or-refresh-the-inventory).

```sh
cargo run -q -p genos-tools --bin flora-coverage -- --biome nz-short-tussock --region NZS --family Poaceae
cargo run -q -p genos-tools --bin flora-coverage -- --family Poaceae --model missing --limit 0
cargo run -q -p genos-tools --bin flora-coverage -- --name 'Poa cita' --recipes
```

The first query finds two generic grasses and one missing grass, *Poa colensoi*, in the initial inventory.
Counts cover every match. The tool prints up to 25 species in name order by default.

| Argument | Selection |
|---|---|
| Optional positional database path | Defaults to `./genos-debug/foliage/flora.sqlite`. The tool opens it read-only. |
| `--biome ID` | Regional profile members plus [survey records](flora-survey.tsv). `enabled` indicates whether the game selects the species in this profile. |
| `--region NAME` | Exact area code, area, region or continent from `areas`. A species counts once across multiple areas. |
| `--all-ranges` | Include introduced, extinct and doubtful records with `--region`. The default excludes all three. |
| `--family NAME`, `--name NAME`, `--climate NAME` | Filter by family, scientific name or Kew climate. Climate is broader than a site-specific biome. |
| `--model STATE` | Restrict the result to one state below. |
| `--limit N` | Show at most N species. Zero prints only totals. |
| `--recipes` | Return the generator inputs for each displayed species. A missing species has an empty list. |

Filters combine by intersection. A region limits the species range. It cannot establish the presence of the biome there.
A biome search covers only known members. Most species still need habitat research.
For example, the catalogue supplies a generic model for *Themeda triandra* in Boorowa.
The central veld survey also lists it, but that profile does not generate it.

## How the engine stores a model

| State | Requirement |
|---|---|
| `missing` | No generic assignment or dedicated recipe for this WCVP ID. |
| `generic` | A runtime candidate uses existing shared shapes. |
| `procedural` | A species has its own set of recipes. Review is absent or outdated. |
| `verified` | The dedicated model has a nonblank evidence reference matching both current revisions. |

[PlantRecipe::generate](../../crates/foliage/src/procedural.rs) runs the Rust algorithm for a generator kind.
A [SpeciesModel](../../crates/foliage/src/catalogue.rs) links a WCVP ID and scientific name to a revision and 3–10 base recipes.
Each base stores the generator kind, a 32-bit seed, a branch or blade count, spread, lift and two bend components.
The [biome](../../crates/foliage/src/biome.rs) supplies placement weight and height separately.
Games call `catalogue::coverage(wcvp_id)` and `catalogue::recipe(id)`. Unknown IDs return `Missing` and `None`, respectively.

Append a dedicated entry to `SPECIES`. Keep entries in order because each reserves ten IDs after the 56 original slots.
The new bases replace the generic pool in every profile that selects that species.
The [batch generator](flora-generation.md#choose-plants-by-biome) generates only occupied bases.
No mesh, executable script or per-placement algorithm goes into SQLite.

Increment `SpeciesModel.revision` when its recipe inputs change. Increment `GENERATOR_REVISION` when shared code changes the generated shape.
After [review](#add-one-species), record the current revisions and the evidence path in `Verification`.
A revision mismatch returns the model to `procedural`. A reviewer must assess the evidence. The query checks only its reference and revisions.

## Build or refresh the inventory

Download the pipe-delimited `wcvp.zip` from [Kew](https://sftp.kew.org/pub/data-repositories/WCVP/).
Use SQLite 3.47 or newer and Cargo. Use v16 for these counts. The latest release can change.
The v16 archive has SHA-256 `d32ea2b3a85e489b14e83bcc9eae7274532e1d113753f7be290d4b2dfde573fa`.
From the repository root, run the following commands with the archive in the current directory.

```sh
root=$PWD
work=$(mktemp -d)
cp docs/systems/flora-{inventory.sql,coverage.sql,survey.tsv} "$work/"
cargo run -q -p genos-foliage-view -- --catalogue > "$work/catalogue.json"
unzip wcvp.zip '*.csv' -d "$work"
cd "$work"
sed -i 's/\r$//' wcvp*.csv
sqlite3 '' < flora-inventory.sql
cd "$root"
mkdir -p genos-debug/foliage
cp "$work/flora.sqlite" genos-debug/foliage/
```

For an existing v16 database, refresh only coverage after a catalogue, verification or survey change.
The transaction preserves the previous snapshot if an ID, name or recipe link fails validation.

```sh
work=$(mktemp -d)
cp docs/systems/flora-survey.tsv "$work/"
cargo run -q -p genos-foliage-view -- --catalogue > "$work/catalogue.json"
root=$PWD
(cd "$work" && sqlite3 "$root/genos-debug/foliage/flora.sqlite" < "$root/docs/systems/flora-coverage.sql")
cargo test -p genos-tools --test flora_coverage
```

SQLite also exposes `coverage` per species, `biome_coverage` per membership, `region_coverage` per distribution and `species_recipes` per variant.

```sql
SELECT model, count(*) FROM coverage GROUP BY model;
SELECT name, model, enabled FROM biome_coverage WHERE biome='central-veld';
SELECT DISTINCT name, id FROM region_coverage
WHERE code='NZS' AND family='Poaceae' AND model='missing'
  AND introduced=0 AND extinct=0 AND doubtful=0;
SELECT * FROM species_recipes WHERE name='Poa cita';
```

Look up other codes in `areas`. Use `species.id` for joins within this release.
Recheck names and IDs before upgrading the source. Shared ranges alone cannot establish that two species grow together.

## Regional profiles

The [runtime catalogue](../../crates/foliage/src/biome.rs) uses 21 species as candidates for ten profiles.
Run `genos-foliage-view --catalogue` for the exact membership, heights, weights and shared recipe IDs.
The weights model the chance of selection per eligible site. They do not measure ground cover.
Heights and weights are game defaults. The profiles give examples of regional vegetation and omit many local species.

| Profile | Regional evidence and limits |
|---|---|
| `western-shortgrass-prairie`, `eastern-tallgrass-prairie` | [Earth@Home](https://evolution.earthathome.org/grasses/temperate-grasslands/) distinguishes short western grasses from taller eastern grasses. |
| `humid-pampas`, `kazakh-steppe` | The same survey describes Pampas and steppe grasses. Range overlap in eastern Argentina or Kazakhstan needs local confirmation. |
| `central-veld`, `western-veld` | The survey places the two lovegrasses in different rainfall zones. Each profile currently has one species. |
| `nz-short-tussock` | The survey records silver and hard tussock together on dry ground. |
| `boorowa-grassy-woodland` | [NSW vegetation survey](https://www.environment.nsw.gov.au/resources/nature/sbsnssscopeboorowa.pdf#page=14) describes kangaroo grass, redleg grass and occasional eucalypts. |
| `southern-rockies-ponderosa` | [US National Vegetation Classification](https://data.usgs.gov/usnvc-explorer/unitDetails/1225588) and [Colorado State University](https://www.nrel.colostate.edu/projects/LandCenter/vft-s/Field_trip/Ponderosa_pine.html) describe pine, Gambel oak and mountain muhly. WCVP v16 treats *Pinus ponderosa* var. *scopulorum* as *Pinus scopulorum*. The fir recipe approximates a conifer. |
| `mojave-scrub` | The [US desert scrub alliance](https://data.usgs.gov/usnvc-explorer/unitDetails/899401) groups creosote bush with white bursage. |

## Regional candidates

The [IUCN Global Ecosystem Typology](https://global-ecosystems.org/page/typology) groups habitats by ecological function.
[Kew's Plants of the World Online](https://powo.science.kew.org/) records vascular plant names, synonyms and distributions.
A habitat can contain many species. A species can occur in several habitats.

These examples span all continents. Each row proposes a visual check for a future species model.
The list is a sample. It gives no local abundance estimates.

### Grasses

[Earth@Home's temperate grasslands survey](https://evolution.earthathome.org/grasses/temperate-grasslands/) provides the regional examples from the Pampas through New Zealand.
The heights describe mature plants in that survey. Seed heads can extend above the nominal height of a grass placement.

| Region | Candidate | What to check |
|---|---|---|
| [North American prairie](https://www.nps.gov/alfl/learn/nature/grasses.htm) | Big bluestem, *Andropogon gerardi* | Separate purple branches at the tip of the stalk |
| South American Pampas | *Cortaderia selloana* | Tall plumes above a clump that reaches 2.4–3.7 m overall |
| Eurasian steppe | *Stipa krylovii* | A branched flower head on a plant 30–50 cm tall |
| South African veld | *Eragrostis curvula* | Purple-red flowers on tall stems |
| Temperate Australia | *Rytidosperma tenuius* | Red to purple flower heads in spring |
| New Zealand short tussock grassland | *Poa cita* | Brown summer flower heads above a silver tuft |
| [Southern African savanna](https://pza.sanbi.org/themeda-triandra) and [Australia](https://plantnet.rbgsyd.nsw.gov.au/cgi-bin/NSWfl.pl?lvl=sp&name=Themeda~triandra&page=nswfl) | *Themeda triandra* | Drooping clusters and a shift from green to red with age |
| [Western Antarctic Peninsula](https://legacy.bas.ac.uk/about_antarctica/wildlife/plants/index.php) | *Deschampsia antarctica* | Patches on ice-free ground without trees or shrubs |

### Trees and shrubs

| Habitat | Candidate | What to check |
|---|---|---|
| [North American boreal forest](https://plants.sc.egov.usda.gov/plant-profile/PIMA/characteristics) | Black spruce, *Picea mariana* | A single stem and dense winter foliage |
| [Australian highlands](https://www.anbg.gov.au/gnp/interns-2003/eucalyptus-pauciflora.html) | Snow gum, *Eucalyptus pauciflora* | A crooked trunk with smooth patches of gray, cream and green bark |
| [Singapore peat swamp](https://heritagetrees.nparks.gov.sg/heritagetrees/ht-2016-280/) | Kempas, *Koompassia malaccensis* | Tall plank buttresses below a clear trunk and high crown |
| [Florida tidal channels](https://www.nps.gov/ever/learn/nature/mangroves.htm) | Red mangrove, *Rhizophora mangle* | Gaps between stilt roots at the waterline |
| [Southwestern US desert](https://www.nps.gov/jotr/learn/nature/creosote.htm) | Creosote bush, *Larrea tridentata* | Space between stems and gaps between shrubs on dry ground |
| [South African fynbos](https://plantzafrica.com/plantklm/leucadendroneucalypt.html) | *Leucadendron eucalyptifolium* | Woody cones and yellow winter or spring foliage |

### Forms still outside the 4 generators

- **Grasslands and wetlands** need separate checks for broadleaf herbs, sedges, rushes and floating plants.
- **Forests** need climbers, plants that grow on branches, ferns, palms and bamboo.
- **Drylands** need rosettes, columnar succulents and jointed pads.
- **Tundra and alpine ground** need low woody mats, cushion plants and moss cover.

## Add one species

1. Choose a site, habitat and season. Find a regional flora or field survey for that site.
2. Resolve the scientific name in Kew. Save the record URL, source spelling, access date and native or introduced status.
3. Record measured height, spread, stem pattern, leaf shape, flower or cone structure and seasonal color. Mark unknown traits explicitly.
4. Choose the nearest generator. Record which traits need new geometry, material changes or placement rules.
5. Compare several fixed seeds with scaled field references. Check the diagnostic trait close up and the silhouette at each detail level.
6. Compare [nursery and cover captures](flora-generation.md#inspect-the-forest) at identical density, camera, wind and zoom. Save the settings, images and triangle counts.
7. Record the recipe revision and evidence beside the species. Keep the model provisional until the diagnostic checks pass.
8. Check local spacing and companion species against field plots before you claim that a mix represents the site.

For example, the prairie source spells big bluestem *Andropogon gerardii*.
[Kew accepts *Andropogon gerardi*](https://powo.science.kew.org/taxon/30435428-2).
Count the plant once. The original grass generator ties head presence to hue and drops heads after the finest level.
A taller tuft alone cannot reproduce the forked head. Check that fork first, then measure the change in cover at distance.
