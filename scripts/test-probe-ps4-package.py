#!/usr/bin/env python3
"""Synthetic tests for probe-ps4-package.py; no device required."""
import importlib.util
from pathlib import Path
import struct
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('probe', Path(__file__).with_name('probe-ps4-package.py'))
probe = importlib.util.module_from_spec(spec)
spec.loader.exec_module(probe)


class ProbeTests(unittest.TestCase):
    def test_boundary_and_limit(self):
        marker = struct.pack('<II', 1796423437, 1)
        patterns = {marker: ['native']}
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'app.pkg'
            old = probe.CHUNK
            try:
                probe.CHUNK = 16
                path.write_bytes(b'\xff'*13 + marker + b'\xff'*11 + marker)
                r = probe.probe(path, patterns, None, 32)
                self.assertEqual(r['matches'][0]['offsets'], [13, 32])
                self.assertTrue(r['complete_scan'])
                r = probe.probe(path, patterns, 20, 32)
                self.assertEqual(r['matches'], [])
                self.assertFalse(r['complete_scan'])
            finally:
                probe.CHUNK = old

    def test_patterns(self):
        p = probe.make_patterns({'native': (1796423437, 1)}, {'app': (745485, 14352)})
        self.assertIn(struct.pack('<II', 1796423437, 1), p)
        self.assertIn(struct.pack('>II', 745485, 14352), p)
        self.assertIn(b'1796423437', p)


if __name__ == '__main__':
    unittest.main()
