"""Exercise the distribution command with a real, dependency-free Cargo game."""

import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from zipfile import ZipFile

TOOL = Path(__file__).resolve().parents[1] / "package-game"


class PackageGame(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.project = self.work / "game project"
        self.assets = self.project / "assets"
        self.assets.mkdir(parents=True)
        (self.assets / "intro").write_text("Ready")
        (self.project / "rules").write_text("Start")
        (self.project / "Cargo.toml").write_text("""
[package]
name = "sample"
version = "0.1.0"
edition = "2021"
[features]
player = []
[[bin]]
name = "client"
path = "main.rs"
required-features = ["player"]
""")
        (self.project / "main.rs").write_text("""
fn main() {
    println!("{}", std::fs::read_to_string("assets/intro").unwrap());
}
""")
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.project, check=True)
        self.target = next(line.split()[1] for line in
                           subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
                           if line.startswith("host: "))

    def package(self, *args, success=True):
        result = subprocess.run(
            [sys.executable, TOOL, "--manifest-path", self.project / "Cargo.toml",
             "--bin", "client", "--name", "Sample", "--features", "player", *args],
            cwd=self.work, env=dict(os.environ, CARGO_TARGET_DIR=str(self.work / "build")),
            text=True, capture_output=True,
        )
        self.assertEqual(result.returncode == 0, success, result.stderr or result.stdout)
        return result.stderr

    def test_play_extracted_game(self):
        self.package("--target", self.target, "--out", "dist",
                     "--include", "assets", "--include", "rules")
        archive = self.work / "dist" / f"Sample-{self.target}.zip"
        filename = "Sample.exe" if os.name == "nt" else "Sample"
        with ZipFile(archive) as bundle:
            self.assertCountEqual(bundle.namelist(),
                                  [f"Sample/{filename}", "Sample/assets/intro", "Sample/rules"])
            self.assertEqual(bundle.read("Sample/rules"), b"Start")
            self.assertTrue((bundle.getinfo(f"Sample/{filename}").external_attr >> 16) & 0o111)
            if os.name == "nt" or not shutil.which("unzip"):
                bundle.extractall(self.work)
                (self.work / "Sample" / filename).chmod(0o755)
            else:
                subprocess.run(["unzip", "-q", archive], cwd=self.work, check=True)
        game = self.work / "Sample"
        player = game / filename
        self.assertEqual(subprocess.check_output([player], cwd=game, text=True).strip(), "Ready")

    def test_failed_build_keeps_previous_game(self):
        self.package()
        archive = self.work / "genos-debug/packages" / f"Sample-{self.target}.zip"
        previous = archive.read_bytes()
        with ZipFile(archive) as bundle:
            self.assertEqual(bundle.read("Sample/assets/intro"), b"Ready")
            self.assertNotIn("Sample/rules", bundle.namelist())
        (self.assets / "intro").write_text("Invalid build")
        (self.project / "main.rs").write_text('compile_error!("Broken client");')
        self.assertIn("Broken client", self.package(success=False))
        self.assertEqual(archive.read_bytes(), previous)

    def test_incomplete_or_external_files(self):
        (self.assets / "pointer").write_text("version https://git-lfs.github.com/spec/v1\n")
        self.assertIn("Git LFS pointer", self.package(success=False))
        for path, reason in [("missing", "missing"), ("../private", "relative path")]:
            with self.subTest(path=path):
                self.assertIn(reason, self.package("--include", path, success=False))
        if os.name != "nt":
            (self.project / "link").symlink_to(self.assets, target_is_directory=True)
            for path in ["link", "link/intro"]:
                self.assertIn("symbolic link", self.package("--include", path, success=False))


if __name__ == "__main__":
    unittest.main()
