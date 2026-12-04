#!/usr/bin/env python3
"""Regression tests for experiment mountpoint selection (no sudo or devices)."""
import importlib.util
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

TOOL = Path(__file__).with_name('ps5-experiments.py')
spec = importlib.util.spec_from_file_location('ps5_experiments', TOOL)
e = importlib.util.module_from_spec(spec)
spec.loader.exec_module(e)


class MountpointTests(unittest.TestCase):
    def test_sg_and_sf_restore_labels(self):
        self.assertIsNotNone(e.LABEL.fullmatch('SG20'))
        self.assertEqual(e.references('SG2'),['--previous','SG1','--baseline','SG0'])
        self.assertEqual(e.references('SF16'),['--baseline','SF1'])

    def test_new_capture_requires_explicit_mountpoint(self):
        args = SimpleNamespace(device=Path('/dev/disk/by-id/test'), mountpoint=None)
        with patch.object(e, 'completed', return_value=False), patch.object(e, 'command') as cmd:
            with self.assertRaisesRegex(ValueError, '--mountpoint is required'):
                e.capture(args, ['SB0'])
            cmd.assert_not_called()

    def test_completed_capture_needs_no_mountpoint(self):
        args = SimpleNamespace(device=None, mountpoint=None)
        with patch.object(e, 'completed', return_value=True), patch.object(e, 'command') as cmd:
            e.capture(args, ['SB0'])
            cmd.assert_not_called()


if __name__ == '__main__':
    unittest.main()
