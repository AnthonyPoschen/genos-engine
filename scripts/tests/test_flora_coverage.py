"""Exercise a complete inventory build and query it through the public CLI."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SYSTEMS = ROOT / "docs" / "systems"


class FloraCoverage(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        shutil.copy(SYSTEMS / "flora-coverage.sql", self.work)
        (self.work / "wcvp_names.csv").write_text(
            "plant_name_id|taxon_name|family|taxon_status|taxon_rank|powo_id|taxon_authors|"
            "lifeform_description|climate_description|geographic_area|genus_hybrid|species_hybrid\n"
            + "".join(f"{i}|Plant {i}|{family}|Accepted|Species|||perennial|temperate|Test||\n"
                      for i, family in enumerate(["Poaceae"] * 4 + ["Rosaceae"], 1)))
        (self.work / "wcvp_distribution.csv").write_text(
            "plant_name_id|area_code_l3|region_code_l2|continent_code_l1|area|region|continent|"
            "introduced|extinct|location_doubtful\n"
            + "".join(f"{i}|AAA|10|1|North|Islands|Test|0|0|0\n" for i in [1, 2, 3, 5])
            + "2|BBB|10|1|South|Islands|Test|0|0|0\n4|BBB|10|1|South|Islands|Test|1|0|0\n")
        (self.work / "flora-survey.tsv").write_text(
            "biome\tid\tname\tsource\tnote\n"
            + "".join(f"meadow\t{i}\tPlant {i}\tSurvey\tLocal\n" for i in [1, 3, 5]))
        bases = [dict(id=i, generator="grass", seed=100+i, branches=36,
                      spread=1.25, lift=0.1, bend=[0.1, -0.2]) for i in range(9)]
        self.manifest = dict(
            recipes=9, bases=bases, generator_revision=2,
            biomes=[dict(id="meadow", candidates=[
                dict(wcvp_id=2, name="Plant 2", kind="grass", recipe_ids=[0, 1, 2],
                     proxy_ids=[0, 1, 2], weight=100, height_m=0.7)])],
            dedicated=[
                dict(wcvp_id=3, name="Plant 3", recipe_revision=7, recipe_ids=[3, 4, 5], evidence=None),
                dict(wcvp_id=4, name="Plant 4", recipe_revision=3, recipe_ids=[6, 7, 8], evidence="review.md")])
        self.load("flora-inventory.sql")

    def load(self, script, check=True):
        (self.work / "catalogue.json").write_text(json.dumps(self.manifest))
        return subprocess.run(["sqlite3", "" if script == "flora-inventory.sql" else "flora.sqlite"],
                              input=(SYSTEMS / script).read_text(), cwd=self.work,
                              capture_output=True, text=True, check=check)

    def query(self, *args):
        return json.loads(subprocess.check_output(
            [sys.executable, ROOT / "scripts/flora-coverage.py", self.work / "flora.sqlite", *args]))

    def test_membership_and_generation_are_independent(self):
        self.assertEqual(self.query("--family", "Poaceae")["counts"],
                         dict(missing=1, generic=1, procedural=1, verified=1))
        matches = self.query("--region", "Islands", "--family", "poaceae",
                             "--biome", "meadow", "--recipes")
        self.assertEqual(matches["counts"], dict(missing=1, generic=1, procedural=1, verified=0))
        missing, generic, procedural = matches["species"]
        self.assertEqual(missing["recipes"], [])
        self.assertEqual(generic["enabled"], 1)
        self.assertEqual(procedural["enabled"], 0)
        self.assertEqual([r["seed"] for r in procedural["recipes"]], [103, 104, 105])
        self.assertEqual(procedural["recipes"][0]["bend_z"], -0.2)
        self.assertFalse(self.query("--region", "BBB", "--model", "verified")["species"])
        reviewed = self.query("--region", "BBB", "--all-ranges", "--model", "verified")
        self.assertEqual(reviewed["species"][0]["evidence"], "review.md")

    def test_failed_refresh_preserves_prior_coverage(self):
        self.manifest["dedicated"][0]["recipe_ids"] = [3, 4, 999]
        self.assertNotEqual(self.load("flora-coverage.sql", check=False).returncode, 0)
        self.assertEqual(self.query("--name", "Plant 3")["counts"]["procedural"], 1)
