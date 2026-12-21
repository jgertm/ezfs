"""The treemap of a made-up disk cache: each entry gets its action and status."""

import json
import os
import subprocess
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))


def put(cache, kind, digest, size, mtime):
    path = os.path.join(cache, kind, digest[:2], digest)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(b"x" * size)
    os.utime(path, (mtime, mtime))


class CacheTreemapTest(unittest.TestCase):
    def test_log_across_chunks(self):
        sys.path.insert(0, HERE)
        import cache_treemap

        objects = [{"mnemonic": "A", "n": i, "text": "{ } \" ]"} for i in range(5)]
        text = "".join(json.dumps(o, indent=2) + "\n" for o in objects)
        chunks = [text[i:i + 7] for i in range(0, len(text), 7)]
        self.assertEqual(list(cache_treemap.spawns(chunks)), objects)
        with self.assertRaises(ValueError):
            list(cache_treemap.spawns([text[:-10]]))

    def test_page(self):
        with tempfile.TemporaryDirectory() as tmp:
            cache = os.path.join(tmp, "disk")
            mark = os.path.join(tmp, "started")
            open(mark, "w").close()
            then = time.time() - 3600
            os.utime(mark, (then, then))
            put(cache, "cas", "aa11", 300, then + 10)  # read: a cache hit
            put(cache, "cas", "bb22", 200, then + 10)  # written: run
            put(cache, "cas", "cc33", 100, then + 10)  # used, no action
            put(cache, "cas", "dd44", 50, then - 10)   # not used
            put(cache, "ac", "ee55", 7, then + 10)
            spawns = [
                {"targetLabel": "//terrain:world", "mnemonic": "TerrainBlock", "cacheHit": True, "metrics": {"totalTime": "0.25s"},
                 "actualOutputs": [{"path": "bazel-out/k8-opt/bin/terrain/world.tar", "digest": {"hash": "aa11", "sizeBytes": "300"}}]},
                {"targetLabel": "//terrain:world", "mnemonic": "TerrainIndex", "cacheHit": False, "walltime": "12s"},
                {"targetLabel": "@@rules_rust+//util:tool", "mnemonic": "Rustc", "cacheHit": False,
                 "actualOutputs": [{"path": "bazel-out/k8-opt/bin/util/tool", "digest": {"hash": "bb22", "sizeBytes": "200"}}]},
            ]
            log = os.path.join(tmp, "exec.json")
            with open(log, "w") as f:
                # As Bazel writes it: objects one after another, each over
                # many lines.
                f.write("".join(json.dumps(s, indent=2) + "\n" for s in spawns))
            out = os.path.join(tmp, "treemap.html")
            printed = subprocess.run(
                [sys.executable, "-I", os.path.join(HERE, "cache_treemap.py"), "--cache", cache, "--log", log, "--since", mark, "--out", out, "--title", "Test cache"],
                check=True, capture_output=True, text=True,
            ).stdout
            page = open(out).read()

        lines = {line.split()[0]: line.split()[-2] for line in printed.splitlines()}
        self.assertEqual(lines, {"read": "1", "written": "1", "unknown": "2", "unused": "1"})
        data = json.loads(page.split("const DATA = ", 1)[1].split(";\n", 1)[0])
        packages = data["packages"]
        self.assertEqual(packages["//terrain"]["//terrain:world"], [["TerrainBlock", "read", 300, 1, "bazel-out/k8-opt/bin/terrain/world.tar"]])
        self.assertEqual(packages["(external repositories)"]["@@rules_rust+//util:tool"][0][:3], ["Rustc", "written", 200])
        self.assertEqual(sorted(l[1] for l in packages["(no action)"]["outputs no action named"]), ["unknown", "unused"])
        self.assertEqual(data["times"]["//terrain:world"], [12.25, 2, 1])
        self.assertEqual(data["times"]["@@rules_rust+//util:tool"], [0.0, 1, 0])
        self.assertIn("<title>Test cache</title>", page)
        self.assertIn("0.00 GB", page)


if __name__ == "__main__":
    unittest.main()
