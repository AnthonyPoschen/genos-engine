#!/usr/bin/env python3
"""Query the research inventory without loading a game or opening a window."""

import argparse
import json
from pathlib import Path
import sqlite3

STATES = ("missing", "generic", "procedural", "verified")


def query(db, args):
    table = "biome_coverage" if args.biome else "coverage"
    clauses = []
    values = {}
    for field in ("biome", "family", "climate", "model", "name"):
        value = getattr(args, field)
        if value is not None:
            clauses.append(f"c.{field} = :{field} COLLATE NOCASE")
            values[field] = value
    if args.region:
        values["region"] = args.region
        eligible = "" if args.all_ranges else "AND introduced=0 AND extinct=0 AND doubtful=0"
        clauses.append(f"""c.id IN (
            SELECT d.id FROM areas a JOIN distribution d USING(code)
            WHERE :region COLLATE NOCASE IN (a.code,a.area,a.region,a.continent)
            {eligible})""")
    where = " AND ".join(clauses) or "1"
    selection = f"FROM {table} c WHERE {where}"
    totals = dict.fromkeys(STATES, 0)
    totals.update(db.execute(f"SELECT c.model, count(*) {selection} GROUP BY c.model", values))
    result = {"counts": totals}
    if args.limit:
        columns = "c.id,c.name,c.family,c.model,c.recipe_revision,c.evidence"
        if args.biome:
            columns += ",c.biome,c.enabled,c.weight,c.height_m,c.source"
        values["limit"] = args.limit
        rows = db.execute(f"SELECT {columns} {selection} ORDER BY c.name,c.id LIMIT :limit", values)
        result["species"] = [dict(r) for r in rows]
        if args.recipes:
            for row in result["species"]:
                bases = db.execute("""SELECT r.* FROM variants v JOIN recipes r USING(recipe_id)
                                      WHERE v.id=? ORDER BY recipe_id""", (row["id"],))
                row["recipes"] = [dict(r) for r in bases]
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("database", type=Path, nargs="?", default=Path("genos-debug/foliage/flora.sqlite"),
                        help="Inventory path (default ./genos-debug/foliage/flora.sqlite)")
    parser.add_argument("--biome", help="Regional profile ID, including survey-only members")
    parser.add_argument("--region", help="WCVP area code, area, region or continent name")
    parser.add_argument("--all-ranges", action="store_true",
                        help="Include introduced, extinct and doubtful records with --region")
    parser.add_argument("--family", help="Botanical family, e.g. Poaceae")
    parser.add_argument("--climate", help="WCVP climate description, e.g. temperate")
    parser.add_argument("--name", help="Exact scientific name")
    parser.add_argument("--model", choices=STATES, help="Filter by generation coverage")
    parser.add_argument("--limit", type=int, default=25, help="Maximum species to show (default 25, 0 for counts only)")
    parser.add_argument("--recipes", action="store_true", help="Include each matching species' generator inputs")
    args = parser.parse_args()
    if args.limit < 0:
        parser.error("--limit must be nonnegative")
    if args.all_ranges and not args.region:
        parser.error("--all-ranges requires --region")
    try:
        with sqlite3.connect(args.database.resolve().as_uri() + "?mode=ro", uri=True) as db:
            db.row_factory = sqlite3.Row
            print(json.dumps(query(db, args), ensure_ascii=False, indent=2))
    except sqlite3.Error as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
