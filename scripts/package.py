#!/usr/bin/env python3
"""Package the plugin for this system's target, for a release.

    python3 scripts/package.py --celesta <checkout> --targets <target>... [--out dist] [--version <v>]

Builds the plugin with the Celesta checkout's scripts/plugins/build.mts
(after `pnpm install && pnpm run build:runtime` there), adds the license
texts of every crate the program is built from under licenses/rust/, and
writes two ZIPs from the same folder:

- <out>/registry/<plugin id>/<target>.zip, the archive registry.celesta.studio
  takes: the plugin folder's contents at the root, with a celesta-plugin.json
  whose `executable` names the program of every target in --targets, so every
  target's archive carries the same manifest;
- <out>/release/celesta-plugin-inochi2d-<version>-<target>.zip (named after
  the Cargo package), a download for the GitHub release, with the plugin's
  folder, named after its id, at the root.

The archives are written as Celesta's scripts/package-media-plugins.py
writes its own: files and directories only, Unix modes kept, no symlinks.
The checkout must be the Celesta minor release the plugin's `celesta-plugin`
crate is locked to, since build.mts gives the manifest the checkout's range.
On Windows the program links the C runtime statically, so the archive needs
no Visual C++ runtime DLLs.
"""

import argparse
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent
# The Rust target each manifest target is built for.
RUST_TARGETS = {
    "linux-x86_64": "x86_64-unknown-linux-gnu",
    "macos-aarch64": "aarch64-apple-darwin",
    "windows-x86_64": "x86_64-pc-windows-msvc",
}
LICENSE_NAME = re.compile(r"LICENSE|COPYING|NOTICE", re.I)


def run(*command, env=None, capture=False):
    print("+", " ".join(str(part) for part in command), flush=True)
    result = subprocess.run([str(part) for part in command], env=env, check=True,
                            stdout=subprocess.PIPE if capture else None, text=capture)
    return result.stdout if capture else None


def target_of(system, machine):
    """The manifest target (`<os>-<arch>`) of `platform.system()` and
    `platform.machine()`."""
    os_name = {"Darwin": "macos", "Linux": "linux", "Windows": "windows"}.get(system)
    arch = {"arm64": "aarch64", "aarch64": "aarch64", "x86_64": "x86_64", "AMD64": "x86_64"}.get(machine)
    if os_name is None or arch is None or f"{os_name}-{arch}" not in RUST_TARGETS:
        raise RuntimeError(f"No release target for {system} {machine}")
    return f"{os_name}-{arch}"


def workspace_version(cargo_toml):
    """The version in a Cargo.toml's [workspace.package] table."""
    table = re.search(r"^\[workspace\.package\]\n(.*?)(?=^\[|\Z)", cargo_toml, re.M | re.S)
    version = table and re.search(r'^version = "([^"]+)"$', table.group(1), re.M)
    if not version:
        raise RuntimeError("The checkout's Cargo.toml has no [workspace.package] version")
    return version.group(1)


def locked_version(cargo_lock, name):
    """The version of the package `name` in a Cargo.lock."""
    version = re.search(rf'^name = "{re.escape(name)}"\nversion = "([^"]+)"$', cargo_lock, re.M)
    if not version:
        raise RuntimeError(f"Cargo.lock has no {name}")
    return version.group(1)


def check_same_minor(checkout, locked):
    """Fails unless the Celesta checkout and the locked `celesta-plugin` are
    the same minor release: build.mts writes the checkout's range into the
    manifest, and the program speaks the locked crate's protocol."""
    def minor(version):
        return version.split("-", 1)[0].split(".")[:2]

    if minor(checkout) != minor(locked):
        raise RuntimeError(f"The Celesta checkout is {checkout}, but Cargo.lock has celesta-plugin {locked}; "
                           "check out that Celesta minor release")


def registry_manifest(text, targets, program, *, description=None, homepage=None):
    """The celesta-plugin.json every archive carries: `text`, the one build.mts
    wrote for this system's program, with `executable` naming the program
    (`program`, `.exe` on Windows) of each of `targets` at bin/<target>/, and
    the `description` and `homepage` the registry shows (Celesta ignores
    them; build.mts does not write them)."""
    manifest = json.loads(text)
    if homepage is not None and not homepage.startswith("https://"):
        raise RuntimeError(f"The registry takes a homepage that starts with https://, not {homepage}")

    def path(target):
        return f"bin/{target}/{program}{'.exe' if target.startswith('windows-') else ''}"

    built = manifest.get("executable", {})
    own = next(iter(built), None)
    if len(built) != 1 or own not in targets or built[own] != path(own):
        raise RuntimeError(f"build.mts gave the executables {built}, not one of {sorted(targets)} at bin/<target>/")
    manifest["executable"] = {target: path(target) for target in sorted(targets)}
    if description is not None:
        manifest["description"] = description
    if homepage is not None:
        manifest["homepage"] = homepage
    return json.dumps(manifest, indent=2, ensure_ascii=False) + "\n"


def write_archive(plugin, destination, *, contents_at_root=False):
    """Keep the plugin folder at the ZIP root, or with `contents_at_root` the
    folder's contents (the registry's layout), including Unix modes."""
    base = plugin if contents_at_root else plugin.parent
    with zipfile.ZipFile(destination, "x", compression=zipfile.ZIP_DEFLATED, strict_timestamps=False) as archive:
        for path in sorted(plugin.rglob("*")):
            if path.is_symlink():
                raise RuntimeError(f"Plugin archive must not depend on symlinks: {path}")
            if path.is_file():
                archive.write(path, path.relative_to(base).as_posix())


def license_texts(directory, license_file):
    """A crate's license and notice files, by the name they are copied under:
    those in its folder, the file its manifest names, and those one folder
    down (vendored code), prefixed with that folder's name."""
    texts = {path.name: path for path in directory.iterdir() if path.is_file() and LICENSE_NAME.match(path.name)}
    if license_file:
        path = directory / license_file
        texts[path.name] = path
    for path in directory.glob("*/*"):
        if path.is_file() and path.suffix != ".rs" and LICENSE_NAME.match(path.name):
            texts[f"{path.parent.name}-{path.name}"] = path
    return texts


def shipped_packages(metadata):
    """The packages the program is built from: the root and what its normal
    and build dependencies reach, without the root itself (its licenses are
    plugin.json's `licenses`)."""
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    root = metadata["resolve"]["root"]
    reached, pending = set(), [root]
    while pending:
        package = pending.pop()
        if package not in reached:
            reached.add(package)
            pending.extend(dependency["pkg"] for dependency in nodes[package]["deps"]
                           if any(kind["kind"] != "dev" for kind in dependency["dep_kinds"]))
    return [packages[package] for package in sorted(reached - {root})]


def cargo_metadata(target):
    return json.loads(run("cargo", "metadata", "--manifest-path", ROOT / "Cargo.toml", "--locked",
                          "--format-version", "1", "--filter-platform", RUST_TARGETS[target], capture=True))


def collect_licenses(plugin, metadata):
    """Copy each shipped crate's license texts to licenses/rust/<name>-<version>/
    and list the crates in licenses/rust-packages.json."""
    licenses = plugin / "licenses"
    inventory, missing = [], []
    for package in shipped_packages(metadata):
        inventory.append({key: package.get(key) for key in ("name", "version", "license", "repository")})
        texts = license_texts(Path(package["manifest_path"]).parent, package.get("license_file"))
        if not texts:
            missing.append(f'{package["name"]} {package["version"]}')
            continue
        destination = licenses / "rust" / f'{package["name"]}-{package["version"]}'
        destination.mkdir(parents=True)
        for name, path in texts.items():
            shutil.copy2(path, destination / name)
    (licenses / "rust-packages.json").write_text(json.dumps(inventory, indent=2) + "\n", encoding="utf-8")
    if missing:
        print(f"No license file in {len(missing)} crates, listed in rust-packages.json: {', '.join(missing)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--celesta", type=Path, required=True, help="A Celesta checkout with its runtime built")
    parser.add_argument("--targets", nargs="+", required=True, choices=sorted(RUST_TARGETS),
                        help="Every target the release is built for")
    parser.add_argument("--out", type=Path, default=ROOT / "dist")
    parser.add_argument("--version", help="Fail unless plugin.json gives this version")
    args = parser.parse_args()

    source = json.loads((ROOT / "plugin.json").read_text(encoding="utf-8"))
    plugin_id, version, program = source["id"], source["version"], source["cargoPackage"]
    if args.version is not None and args.version != version:
        raise RuntimeError(f"plugin.json gives {version}, not {args.version}")
    celesta = args.celesta.resolve()
    check_same_minor(workspace_version((celesta / "Cargo.toml").read_text(encoding="utf-8")),
                     locked_version((ROOT / "Cargo.lock").read_text(encoding="utf-8"), "celesta-plugin"))
    target = target_of(platform.system(), platform.machine())
    if target not in args.targets:
        raise RuntimeError(f"This system builds {target}, which --targets leaves out")

    out = args.out.resolve()
    registry = out / "registry" / plugin_id / f"{target}.zip"
    # Named after the program (the Cargo package), not the id, whose
    # `<publisher>.` would only lengthen the file's name.
    download = out / "release" / f"{program}-{version}-{target}.zip"
    for destination in (registry, download):
        if destination.exists():
            raise RuntimeError(f"Output already exists: {destination}")
        destination.parent.mkdir(parents=True, exist_ok=True)

    env = dict(os.environ)
    if target.startswith("windows-"):
        env["RUSTFLAGS"] = f'{env.get("RUSTFLAGS", "")} -C target-feature=+crt-static'.strip()
    with tempfile.TemporaryDirectory(prefix="plugin-", dir=out) as directory:
        stage = Path(directory)
        run("node", celesta / "scripts/plugins/build.mts", ROOT, "--out", stage, env=env)
        plugin = stage / plugin_id
        metadata = cargo_metadata(target)
        collect_licenses(plugin, metadata)
        # The registry's description and homepage, from Cargo.toml.
        crate = next(package for package in metadata["packages"] if package["id"] == metadata["resolve"]["root"])
        manifest = plugin / "celesta-plugin.json"
        text = registry_manifest(manifest.read_text(encoding="utf-8"), args.targets, program,
                                 description=crate.get("description"), homepage=crate.get("repository"))
        # Bytes, so Windows writes the same `\n` line ends as the others.
        manifest.write_bytes(text.encode("utf-8"))
        # A Developer ID signature for the macOS program would go here, before
        # the archives are written (Celesta's own plugins have one).
        write_archive(plugin, registry, contents_at_root=True)
        write_archive(plugin, download)
    print(f"Registry archive: {registry}\nDownload: {download}")


if __name__ == "__main__":
    main()
