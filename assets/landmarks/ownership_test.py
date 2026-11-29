"""Check the exclusion set the regional buildings receive against the mapped landmarks."""

import argparse
import json
from pathlib import Path
import unittest


def ownership(name):
    directory = "airports" if name in ("kpao", "ksql") else "landmarks"
    return json.loads(Path(f"assets/{directory}/{name}.ownership.json").read_text())


class OwnershipTest(unittest.TestCase):
    def test_buildings_and_bridge_towers(self):
        self.assertEqual(ownership("salesforce_tower")["osm_ways"], [431972186, *range(1053143796, 1053143806)])
        self.assertEqual(ownership("transamerica_pyramid")["osm_ways"], [24222973, 136615987, 451336893, 451336895, 451336898, 451336901, 451336902])
        self.assertEqual(ownership("cow_palace")["osm_ways"], [29397734])
        self.assertEqual(ownership("palace")["osm_ways"], [288371295, 288371302, 288371306, 288371310, 288371313, 288371314, 456820271, 456820274])
        self.assertEqual(ownership("alcatraz_cellhouse")["osm_ways"], [27996789, 128245373])
        self.assertEqual(ownership("west_peak"), {"osm_ways": [1017512831], "osm_relations": []})
        self.assertEqual(ownership("alcatraz_towers")["osm_ways"], [99202294, 660870452])
        self.assertEqual(ownership("pier80")["osm_ways"], [24311406, 288651147])
        self.assertEqual(ownership("coit"), {"osm_ways": [28824850, 451331530, *range(451331532, 451331536)], "osm_relations": []})
        sutro = ownership("sutro")
        self.assertEqual(sutro["osm_relations"], [3829019, *range(18290615, 18290621)])
        self.assertTrue({581120610, 1350841006, 1334229829} <= set(sutro["osm_ways"]))
        self.assertNotIn(1351020562, sutro["osm_ways"])  # neighbouring building
        self.assertEqual(ownership("kgo"), {"osm_ways": [], "osm_relations": []})
        self.assertEqual(ownership("bay_west")["osm_ways"], [236374789, *range(432712476, 432712480)])
        self.assertEqual(ownership("bay_east")["osm_ways"], [237735191])
        self.assertTrue({1329971884, 1330832681} < set(ownership("golden_gate")["osm_ways"]))
        self.assertIn(42127704, ownership("dumbarton")["osm_ways"])

    def test_free_standing_scoreboards_and_new_athletics_center(self):
        stanford = set(ownership("stanford_stadium")["osm_ways"])
        # The regional building tiles used to put two full-height buildings
        # under the black display faces beside the end zones.
        self.assertTrue({1355821547, 1355821548, 1354428606, 1354429136} <= stanford)
        self.assertIn(1077880724, ownership("cefcu_stadium")["osm_ways"])

    def test_ring_and_theater(self):
        apple = ownership("apple_park")
        self.assertEqual(apple["osm_relations"], [5281838])
        self.assertTrue({518136497, 353667615, 491340789, 521662177, 785258427} <= set(apple["osm_ways"]))
        self.assertNotIn(518045633, apple["osm_ways"])  # separate fitness centre

    def test_airports_only_claim_the_buildings_drawn(self):
        for airport in ["kpao", "ksql"]:
            plan = json.loads(Path(f"assets/airports/{airport}.plan.json").read_text())
            self.assertEqual(ownership(airport)["osm_ways"], sorted(b["way"] for b in plan["buildings"]))
        self.assertNotIn(1072910423, ownership("ksql")["osm_ways"])


if __name__ == "__main__":
    argparse.ArgumentParser(description=__doc__).parse_args()
    unittest.main()
