.bail on
.mode ascii
.separator "|" "\n"
.import wcvp_names.csv names
.import wcvp_distribution.csv records
ATTACH 'flora.sqlite' AS flora;
CREATE TABLE flora.source AS SELECT
 'Govaerts R (ed.). 2026. WCVP: World Checklist of Vascular Plants. Facilitated by the Royal Botanic Gardens, Kew. v16, 4 June 2026.' AS citation,
 'https://doi.org/10.34885/egs6-cp24' AS doi,
 'https://creativecommons.org/licenses/by/3.0/' AS license,
 'Genos subset: accepted species, selected fields and linked regional records. Includes hybrids. No inference of local co-occurrence.' AS changes;
CREATE TABLE flora.species AS
 SELECT CAST(plant_name_id AS INTEGER) AS id, powo_id, family, taxon_name AS name,
 taxon_authors AS authors, lifeform_description AS form, climate_description AS climate,
 geographic_area AS range_summary, genus_hybrid <> '' OR species_hybrid <> '' AS hybrid
 FROM names WHERE taxon_rank='Species' AND taxon_status='Accepted';
CREATE UNIQUE INDEX flora.by_id ON species(id);
CREATE INDEX flora.by_name ON species(name);
CREATE INDEX flora.by_family ON species(family);
CREATE TABLE flora.areas AS
 SELECT DISTINCT coalesce(nullif(area_code_l3,''),nullif(region_code_l2,''),continent_code_l1) AS code, area, region, continent FROM records;
CREATE UNIQUE INDEX flora.by_code ON areas(code);
CREATE TABLE flora.distribution AS
 SELECT s.id, coalesce(nullif(area_code_l3,''),nullif(region_code_l2,''),continent_code_l1) AS code, CAST(introduced AS INTEGER) AS introduced,
 CAST(extinct AS INTEGER) AS extinct, CAST(location_doubtful AS INTEGER) AS doubtful
 FROM records r JOIN flora.species s ON s.id=r.plant_name_id;
CREATE INDEX flora.by_area ON distribution(code,id);
CREATE INDEX flora.by_species ON distribution(id);

CREATE TABLE flora.profiles (
 biome TEXT, id INTEGER, name TEXT, kind TEXT, proxy_ids TEXT,
 weight INTEGER, height_m REAL, PRIMARY KEY (biome, id)
);
INSERT INTO flora.profiles
 SELECT b.value ->> 'id', p.value ->> 'wcvp_id', p.value ->> 'name',
        p.value ->> 'kind', p.value -> 'proxy_ids', p.value ->> 'weight', p.value ->> 'height_m'
 FROM json_each(CAST(readfile('catalogue.json') AS TEXT), '$.biomes') b,
      json_each(b.value, '$.candidates') p;
CREATE INDEX flora.by_candidate ON profiles(id);
CREATE VIEW flora.coverage AS
 SELECT s.*, CASE WHEN EXISTS (SELECT 1 FROM profiles p WHERE p.id=s.id)
                  THEN 'generic proxy' ELSE 'missing' END AS model
 FROM species s;
