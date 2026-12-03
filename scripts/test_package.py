"""Tests for package.py: python3 -m unittest discover -s scripts"""

import importlib.util
import json
import os
from pathlib import Path
import stat
import sys
import tempfile
import unittest
import zipfile

spec = importlib.util.spec_from_file_location("package", Path(__file__).with_name("package.py"))
package = importlib.util.module_from_spec(spec)
spec.loader.exec_module(package)

TARGETS = ["linux-x86_64", "macos-aarch64", "windows-x86_64"]


def built_manifest(executable):
    return json.dumps({"id": "inochi2d", "version": "0.11.0", "executable": executable}, indent=2) + "\n"


class TargetTest(unittest.TestCase):
    def test_names_the_runners_systems_as_manifests_do(self):
        self.assertEqual(package.target_of("Darwin", "arm64"), "macos-aarch64")
        self.assertEqual(package.target_of("Linux", "x86_64"), "linux-x86_64")
        self.assertEqual(package.target_of("Windows", "AMD64"), "windows-x86_64")

    def test_refuses_a_system_it_does_not_know(self):
        with self.assertRaises(RuntimeError):
            package.target_of("FreeBSD", "amd64")


class CelestaVersionTest(unittest.TestCase):
    def test_reads_the_workspace_version(self):
        text = '[workspace]\nmembers = []\n\n[workspace.package]\nedition = "2024"\nversion = "0.11.0"\n\n[workspace.dependencies]\nversion = "9"\n'
        self.assertEqual(package.workspace_version(text), "0.11.0")

    def test_reads_the_locked_crate_version(self):
        text = ('[[package]]\nname = "celesta-plugin-inochi2d"\nversion = "0.11.0"\n\n'
                '[[package]]\nname = "celesta-plugin"\nversion = "0.11.2"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\n')
        self.assertEqual(package.locked_version(text, "celesta-plugin"), "0.11.2")

    def test_accepts_a_checkout_of_the_same_minor(self):
        package.check_same_minor("0.11.0", "0.11.2")
        package.check_same_minor("0.12.0-rc.1", "0.12.0")

    def test_refuses_a_checkout_of_another_minor(self):
        with self.assertRaises(RuntimeError):
            package.check_same_minor("0.11.0", "0.12.0")
        with self.assertRaises(RuntimeError):
            package.check_same_minor("1.11.0", "0.11.0")


class RegistryManifestTest(unittest.TestCase):
    def test_names_the_program_of_every_target(self):
        text = built_manifest({"macos-aarch64": "bin/macos-aarch64/celesta-plugin-inochi2d"})
        manifest = json.loads(package.registry_manifest(text, TARGETS, "celesta-plugin-inochi2d"))
        self.assertEqual(manifest["executable"], {
            "linux-x86_64": "bin/linux-x86_64/celesta-plugin-inochi2d",
            "macos-aarch64": "bin/macos-aarch64/celesta-plugin-inochi2d",
            "windows-x86_64": "bin/windows-x86_64/celesta-plugin-inochi2d.exe",
        })
        self.assertEqual(manifest["id"], "inochi2d")

    def test_gives_the_same_bytes_on_every_target(self):
        texts = {package.registry_manifest(built_manifest({target: f"bin/{target}/celesta-plugin-inochi2d"
                                                           + (".exe" if target.startswith("windows-") else "")}),
                                           TARGETS, "celesta-plugin-inochi2d")
                 for target in TARGETS}
        self.assertEqual(len(texts), 1)
        self.assertTrue(next(iter(texts)).endswith("}\n"))

    def test_adds_the_registrys_description_and_homepage(self):
        text = built_manifest({"macos-aarch64": "bin/macos-aarch64/celesta-plugin-inochi2d"})
        manifest = json.loads(package.registry_manifest(text, TARGETS, "celesta-plugin-inochi2d",
                                                        description="Draws puppets.",
                                                        homepage="https://example.com/plugin"))
        self.assertEqual(manifest["description"], "Draws puppets.")
        self.assertEqual(manifest["homepage"], "https://example.com/plugin")

    def test_refuses_a_homepage_the_registry_would_refuse(self):
        text = built_manifest({"macos-aarch64": "bin/macos-aarch64/celesta-plugin-inochi2d"})
        with self.assertRaises(RuntimeError):
            package.registry_manifest(text, TARGETS, "celesta-plugin-inochi2d", homepage="http://example.com")

    def test_refuses_a_build_that_is_not_one_of_the_targets(self):
        for executable in ({}, {"freebsd-x86_64": "bin/freebsd-x86_64/celesta-plugin-inochi2d"},
                           {"macos-aarch64": "celesta-plugin-inochi2d"},
                           {"macos-aarch64": "bin/macos-aarch64/celesta-plugin-inochi2d",
                            "linux-x86_64": "bin/linux-x86_64/celesta-plugin-inochi2d"}):
            with self.subTest(executable=executable), self.assertRaises(RuntimeError):
                package.registry_manifest(built_manifest(executable), TARGETS, "celesta-plugin-inochi2d")


class ArchiveTest(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.root = Path(self.directory.name)
        self.plugin = self.root / "inochi2d"
        (self.plugin / "bin/macos-aarch64").mkdir(parents=True)
        (self.plugin / "celesta-plugin.json").write_text("{}\n")
        program = self.plugin / "bin/macos-aarch64/celesta-plugin-inochi2d"
        program.write_bytes(b"\0")
        program.chmod(0o755)

    def tearDown(self):
        self.directory.cleanup()

    def test_puts_the_folders_contents_at_the_root_for_the_registry(self):
        destination = self.root / "macos-aarch64.zip"
        package.write_archive(self.plugin, destination, contents_at_root=True)
        with zipfile.ZipFile(destination) as archive:
            self.assertEqual(archive.namelist(), ["bin/macos-aarch64/celesta-plugin-inochi2d", "celesta-plugin.json"])

    def test_puts_the_folder_at_the_root_for_a_download(self):
        destination = self.root / "download.zip"
        package.write_archive(self.plugin, destination)
        with zipfile.ZipFile(destination) as archive:
            self.assertEqual(archive.namelist(),
                             ["inochi2d/bin/macos-aarch64/celesta-plugin-inochi2d", "inochi2d/celesta-plugin.json"])

    @unittest.skipIf(sys.platform == "win32", "Windows has no Unix modes")
    def test_keeps_the_programs_mode_and_file_type(self):
        destination = self.root / "macos-aarch64.zip"
        package.write_archive(self.plugin, destination, contents_at_root=True)
        with zipfile.ZipFile(destination) as archive:
            mode = archive.getinfo("bin/macos-aarch64/celesta-plugin-inochi2d").external_attr >> 16
        self.assertTrue(stat.S_ISREG(mode))
        self.assertEqual(stat.S_IMODE(mode) & 0o111, 0o111)

    @unittest.skipIf(sys.platform == "win32", "symlinks need privileges on Windows")
    def test_refuses_a_symlink(self):
        os.symlink("celesta-plugin.json", self.plugin / "link.json")
        with self.assertRaises(RuntimeError):
            package.write_archive(self.plugin, self.root / "macos-aarch64.zip", contents_at_root=True)


class LicenseTextsTest(unittest.TestCase):
    def test_finds_license_files_and_those_one_folder_down(self):
        with tempfile.TemporaryDirectory() as directory:
            crate = Path(directory)
            (crate / "LICENSE-MIT").write_text("mit")
            (crate / "COPYING").write_text("copying")
            (crate / "README.md").write_text("readme")
            (crate / "vendor").mkdir()
            (crate / "vendor/NOTICE").write_text("notice")
            (crate / "src").mkdir()
            (crate / "src/license.rs").write_text("// code")
            self.assertEqual(sorted(package.license_texts(crate, None)), ["COPYING", "LICENSE-MIT", "vendor-NOTICE"])

    def test_adds_the_file_the_package_names(self):
        with tempfile.TemporaryDirectory() as directory:
            crate = Path(directory)
            (crate / "terms.txt").write_text("terms")
            self.assertEqual(list(package.license_texts(crate, "terms.txt")), ["terms.txt"])


if __name__ == "__main__":
    unittest.main()
