import tempfile
from pathlib import Path
import unittest
from kontakt_catalog import build_query

class CatalogTest(unittest.TestCase):
    def test_query_is_single_argument(self):
        with tempfile.TemporaryDirectory() as root:
            Path(root, "studio.py").touch()
            q = "Violin; --fresh"
            cmd = build_query(root, q, 5)
            self.assertEqual(cmd[2:], ["library", "--query", q, "--limit", "5"])
    def test_invalid_input(self):
        with tempfile.TemporaryDirectory() as root:
            Path(root, "studio.py").touch()
            for query, limit in [("", 5), ("Violin", 101), ("Violin", 0)]:
                with self.assertRaises(ValueError):
                    build_query(root, query, limit)
    def test_missing_checkout_script(self):
        with tempfile.TemporaryDirectory() as root:
            with self.assertRaises(ValueError):
                build_query(root, "Violin", 5)
