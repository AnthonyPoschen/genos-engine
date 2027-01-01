.bail on
PRAGMA foreign_keys=ON;
BEGIN IMMEDIATE;
DROP VIEW IF EXISTS biome_coverage;
DROP VIEW IF EXISTS region_coverage;
DROP VIEW IF EXISTS species_recipes;
DROP VIEW IF EXISTS coverage;
DROP TABLE IF EXISTS survey;
DROP TABLE IF EXISTS profiles;
DROP TABLE IF EXISTS variants;
DROP TABLE IF EXISTS models;
DROP TABLE IF EXISTS recipes;

CREATE TEMP TABLE manifest(data TEXT NOT NULL CHECK ((
 json_valid(data) AND json_array_length(data,'$.bases') > 0
 AND json_array_length(data,'$.bases') = json_extract(data,'$.recipes')
 AND json_array_length(data,'$.biomes') > 0
 AND json_type(data,'$.dedicated') = 'array'
) IS TRUE));
INSERT INTO manifest VALUES (CAST(readfile('catalogue.json') AS TEXT));

CREATE TABLE recipes (
 recipe_id INTEGER PRIMARY KEY, generator TEXT NOT NULL, generator_revision INTEGER NOT NULL CHECK(generator_revision>0),
 seed INTEGER NOT NULL CHECK(seed BETWEEN 0 AND 4294967295),
 branches INTEGER NOT NULL CHECK(branches BETWEEN 2 AND 255),
 spread REAL NOT NULL CHECK(spread BETWEEN 0.25 AND 2),
 lift REAL NOT NULL CHECK(lift BETWEEN -0.5 AND 0.5),
 -- The Rust f32 limit 0.4 widens to this SQLite REAL value.
 bend_x REAL NOT NULL CHECK(abs(bend_x)<=0.4000000059604645),
 bend_z REAL NOT NULL CHECK(abs(bend_z)<=0.4000000059604645)
) STRICT;
INSERT INTO recipes
 SELECT value->>'id', value->>'generator', data->>'generator_revision', value->>'seed',
        value->>'branches', value->>'spread', value->>'lift', value->>'$.bend[0]', value->>'$.bend[1]'
 FROM manifest, json_each(data,'$.bases');

CREATE TABLE profiles (
 biome TEXT NOT NULL, id INTEGER NOT NULL REFERENCES species(id), name TEXT NOT NULL,
 kind TEXT NOT NULL, proxy_ids TEXT NOT NULL, recipe_ids TEXT NOT NULL,
 weight INTEGER NOT NULL, height_m REAL NOT NULL, PRIMARY KEY(biome,id)
) STRICT;
INSERT INTO profiles
 SELECT b.value->>'id', p.value->>'wcvp_id', p.value->>'name', p.value->>'kind',
        p.value->'proxy_ids', p.value->'recipe_ids', p.value->>'weight', p.value->>'height_m'
 FROM manifest, json_each(data,'$.biomes') b, json_each(b.value,'$.candidates') p;
CREATE INDEX by_candidate ON profiles(id);

CREATE TABLE models (
 id INTEGER PRIMARY KEY REFERENCES species(id), name TEXT NOT NULL,
 recipe_revision INTEGER CHECK(recipe_revision>0),
 evidence TEXT CHECK(evidence IS NULL OR (recipe_revision IS NOT NULL AND length(trim(evidence))>0)),
 recipe_ids TEXT NOT NULL CHECK(json_array_length(recipe_ids) BETWEEN 3 AND 10),
 model TEXT GENERATED ALWAYS AS (CASE WHEN evidence IS NOT NULL THEN 'verified'
    WHEN recipe_revision IS NOT NULL THEN 'procedural' ELSE 'generic' END) STORED
) STRICT;
INSERT INTO models(id,name,recipe_revision,evidence,recipe_ids)
 SELECT value->>'wcvp_id',value->>'name',coalesce(value->>'recipe_revision',0),value->>'evidence',value->'recipe_ids'
 FROM manifest, json_each(data,'$.dedicated');
INSERT INTO models(id,name,recipe_ids)
 SELECT DISTINCT id,name,proxy_ids FROM profiles WHERE json_array_length(proxy_ids)>0;

CREATE TABLE variants (
 id INTEGER NOT NULL REFERENCES models(id), recipe_id INTEGER NOT NULL REFERENCES recipes(recipe_id),
 PRIMARY KEY(id,recipe_id)
) STRICT;
INSERT INTO variants SELECT m.id, r.value FROM models m,json_each(m.recipe_ids) r;

CREATE TABLE survey (
 biome TEXT NOT NULL, id INTEGER NOT NULL REFERENCES species(id), name TEXT NOT NULL,
 source TEXT NOT NULL, note TEXT NOT NULL, PRIMARY KEY(biome,id)
) STRICT;
.mode ascii
.separator "\t" "\n"
.import --skip 1 flora-survey.tsv survey

CREATE TEMP TABLE invalid_catalogue(reason TEXT);
CREATE TEMP TRIGGER reject_bad_link BEFORE INSERT ON invalid_catalogue
BEGIN
 SELECT CASE NEW.reason
  WHEN 'unknown species or mismatched name' THEN RAISE(ABORT, 'unknown species or mismatched name')
  WHEN 'profile does not match recipe pool' THEN RAISE(ABORT, 'profile does not match recipe pool')
  WHEN 'inconsistent generator' THEN RAISE(ABORT, 'inconsistent generator')
  WHEN 'dedicated base shared across species' THEN RAISE(ABORT, 'dedicated base shared across species')
  ELSE RAISE(ABORT, 'invalid catalogue')
 END;
END;
INSERT INTO invalid_catalogue
 SELECT 'unknown species or mismatched name' FROM (
   SELECT id,name FROM models UNION SELECT id,name FROM survey UNION SELECT id,name FROM profiles
 ) m LEFT JOIN species s USING(id) WHERE s.id IS NULL OR s.name<>m.name
 UNION ALL
 SELECT 'profile does not match recipe pool' FROM profiles p LEFT JOIN models m USING(id)
 WHERE m.id IS NULL OR p.recipe_ids<>m.recipe_ids
 UNION ALL
 SELECT 'inconsistent generator' FROM variants v JOIN recipes r USING(recipe_id)
 LEFT JOIN profiles p USING(id) GROUP BY v.id
 HAVING count(DISTINCT r.generator)<>1 OR max(p.kind<>r.generator)
 UNION ALL
 SELECT 'dedicated base shared across species' FROM variants JOIN models USING(id)
 GROUP BY recipe_id HAVING count(*)>1 AND max(recipe_revision) IS NOT NULL;

CREATE VIEW coverage AS
 SELECT s.*, coalesce(m.model,'missing') AS model, m.recipe_revision, m.evidence
 FROM species s LEFT JOIN models m USING(id);
CREATE VIEW species_recipes AS
 SELECT c.id, c.name, c.family, c.model, c.recipe_revision, c.evidence, r.*
 FROM coverage c JOIN variants v USING(id) JOIN recipes r USING(recipe_id);
CREATE VIEW biome_coverage AS
 SELECT b.biome,c.*,p.id IS NOT NULL AS enabled,p.weight,p.height_m,t.source,t.note
 FROM (SELECT biome,id FROM profiles UNION SELECT biome,id FROM survey) b
 JOIN coverage c USING(id) LEFT JOIN profiles p USING(biome,id) LEFT JOIN survey t USING(biome,id);
CREATE VIEW region_coverage AS
 SELECT c.*,a.code,a.area,a.region,a.continent,d.introduced,d.extinct,d.doubtful
 FROM distribution d JOIN areas a USING(code) JOIN coverage c USING(id);
DROP TABLE invalid_catalogue;
DROP TABLE manifest;
COMMIT;
