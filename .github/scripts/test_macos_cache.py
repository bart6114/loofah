import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import macos_cache as cache


class MacCacheTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(directory.name)
        self.root = Path(directory.name)
        self.profile = self.root / cache.PROFILE
        self.profile.mkdir(parents=True)
        for file in (
            ".cargo/config.toml",
            "crates/transcribe-soniqo/swift-lib/Package.swift",
            "crates/transcribe-soniqo/swift-lib/Package.resolved",
            "crates/transcribe-soniqo/swift-lib/src/a.swift",
            "crates/transcribe-soniqo/build/native_outputs.rs",
            "crates/transcribe-soniqo/Cargo.toml",
        ):
            path = Path(file)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("test")
        (cache.SONIQO / "build.rs").write_text("native_outputs::TEXT_PROCESSING")
        Path("Cargo.lock").write_text('[[package]]\nname = "swift-rs"\nversion = "1"\n')

    def keys(self, image="1", toolchain="26.6"):
        env = {
            "ImageOS": "macos26",
            "ImageVersion": image,
            "NATIVE_TOOLCHAIN": toolchain,
            "METAL_TOOLS": "metal",
            "LEGACY_LAYOUT": "false",
            "RUNNER_TEMP": str(self.root),
            "GITHUB_ENV": "env",
            "GITHUB_OUTPUT": "output",
        }
        Path("env").write_text("")
        with patch.dict(os.environ, env):
            cache.keys()
        return dict(line.split("=", 1) for line in Path("env").read_text().splitlines())

    def test_image_rollover_and_unrelated_changes(self):
        initial = self.keys()
        Path("package.json").write_text('{"version":"2"}')
        Path("unrelated.swift").write_text("unrelated")
        with Path("Cargo.lock").open("a") as lock:
            lock.write('[[package]]\nname = "another"\n')
        self.assertEqual(self.keys(image="2"), initial)
        changed = self.keys(toolchain="27")
        for key in ("LOOFAH_RUST_ABI", "LOOFAH_SONIQO_KEY"):
            self.assertNotEqual(initial[key], changed[key])

    def test_native_changes_leave_rust_prefix_alone(self):
        previous = self.keys()
        for path in [
            "swift-lib/src/a.swift",
            "swift-lib/Package.resolved",
            "swift-lib/Package.swift",
            "build/native_outputs.rs",
            "build.rs",
            "../../Cargo.lock",
        ]:
            with (cache.SONIQO / path).open("a") as source:
                source.write("\nchanged")
            current = self.keys()
            self.assertEqual(previous["LOOFAH_RUST_ABI"], current["LOOFAH_RUST_ABI"])
            self.assertNotEqual(
                previous["LOOFAH_SONIQO_KEY"], current["LOOFAH_SONIQO_KEY"]
            )
            previous = current

    def test_legacy_sources_keep_image_isolation(self):
        (cache.SONIQO / "build.rs").write_text("old")
        self.assertNotIn("LOOFAH_SONIQO_KEY", self.keys())
        self.assertNotEqual(self.keys(), self.keys(image="2"))

    def products(self, text=True):
        names = [cache.ARCHIVE, cache.METAL]
        (self.profile / cache.TEXT).unlink(missing_ok=True)
        if text:
            names.append(cache.TEXT)
        for name in names:
            (self.profile / name).write_bytes(b"MTLB" if name == cache.METAL else b"ar")
        (self.profile / "SHA256SUMS").write_text(
            "".join(
                f"{cache.file_hash(self.profile / name)}  {name}\n" for name in names
            )
        )

    @patch("macos_cache.subprocess.run")
    def test_native_integrity(self, run):
        self.products()
        self.assertIn(cache.TEXT, cache.verify(self.profile))
        run.assert_called_with(
            ["lipo", str(self.profile / cache.TEXT), "-verify_arch", "arm64"],
            check=True,
        )
        for name in (cache.ARCHIVE, cache.TEXT, cache.METAL):
            self.products()
            (self.profile / name).write_bytes(b"MTLBmodified")
            with self.assertRaises(ValueError):
                cache.verify(self.profile)
            (self.profile / name).unlink()
            with self.assertRaises(ValueError):
                cache.verify(self.profile)
        self.products(text=False)
        self.assertNotIn(cache.TEXT, cache.verify(self.profile))
        run.side_effect = subprocess.CalledProcessError(1, "lipo")
        with self.assertRaises(subprocess.CalledProcessError):
            cache.verify(self.profile)

    def test_preserve_only_identical_checked_out_sources(self):
        file = cache.SONIQO / "build.rs"
        directory = self.root / "stamps"
        with patch(
            "macos_cache.subprocess.check_output",
            return_value=os.fsencode(file) + b"\0",
        ):
            os.utime(file, (100, 100))
            cache.workspace_stamps(directory)
            os.utime(file, (200, 200))
            cache.workspace_stamps(directory)
            self.assertEqual(file.stat().st_mtime, 100)
            file.write_text("changed")
            os.utime(file, (300, 300))
            cache.workspace_stamps(directory)
            self.assertEqual(file.stat().st_mtime, 300)
