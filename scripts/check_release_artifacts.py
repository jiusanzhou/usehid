#!/usr/bin/env python3
"""Validate the exact artifacts produced by the release workflow."""

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import tarfile
import tomllib
import zipfile


ROOT = Path(__file__).resolve().parents[1]
NATIVE_PACKAGES = {
    "usehid-linux-x64-gnu": "usehid.linux-x64-gnu.node",
    "usehid-win32-x64-msvc": "usehid.win32-x64-msvc.node",
    "usehid-darwin-x64": "usehid.darwin-x64.node",
    "usehid-darwin-arm64": "usehid.darwin-arm64.node",
}
CLI_ARTIFACTS = {
    "usehid-linux-x86_64": ("usehid", b"\x7fELF"),
    "usehid-macos-arm64": ("usehid", b"\xcf\xfa\xed\xfe"),
    "usehid-macos-x86_64": ("usehid", b"\xcf\xfa\xed\xfe"),
    "usehid-windows-x86_64": ("usehid.exe", b"MZ"),
}


def fail(message):
    raise SystemExit(f"release artifact check failed: {message}")


def files(directory, pattern):
    if not directory.is_dir():
        fail(f"missing directory {directory}")
    return sorted(directory.glob(pattern))


def exactly(directory, pattern, count):
    paths = files(directory, pattern)
    if len(paths) != count:
        fail(f"expected {count} {directory / pattern}, found {len(paths)}")
    return paths


def tar_member(tar, name):
    try:
        member = tar.getmember(name)
    except KeyError:
        fail(f"{tar.name} is missing {name}")
    if not member.isfile():
        fail(f"{tar.name}: {name} is not a regular file")
    return member


def tar_json(tar, name):
    file = tar.extractfile(tar_member(tar, name))
    return json.load(file)


def check_wheels(root, version):
    wheels = exactly(root / "wheels", "*.whl", 15)
    interpreters = Counter()
    for wheel in wheels:
        match = re.search(r"-cp(39|310|311|312|313)-", wheel.name)
        if not match:
            fail(f"unexpected Python wheel tag: {wheel.name}")
        interpreters[match.group(1)] += 1
        with zipfile.ZipFile(wheel) as archive:
            names = archive.namelist()
            metadata = [name for name in names if name.endswith(".dist-info/METADATA")]
            if len(metadata) != 1:
                fail(f"{wheel.name} must contain one dist-info/METADATA")
            if f"Version: {version}" not in archive.read(metadata[0]).decode("utf-8").splitlines():
                fail(f"{wheel.name} has the wrong package version")
            if not any(name.endswith((".so", ".pyd")) for name in names):
                fail(f"{wheel.name} has no native Python extension")
    if interpreters != Counter({"39": 3, "310": 3, "311": 3, "312": 3, "313": 3}):
        fail(f"wheel interpreter matrix is incomplete: {dict(interpreters)}")


def check_npm(root, version):
    native_dir = root / "npm" / "native"
    exactly(native_dir, "*.tgz", 4)
    for package, native_file in NATIVE_PACKAGES.items():
        path = native_dir / f"{package}-{version}.tgz"
        if not path.is_file():
            fail(f"missing native npm package {path.name}")
        with tarfile.open(path, "r:gz") as tar:
            metadata = tar_json(tar, "package/package.json")
            if metadata.get("name") != package or metadata.get("version") != version:
                fail(f"{path.name} has inconsistent npm metadata")
            if tar_member(tar, f"package/{native_file}").size == 0:
                fail(f"{path.name} contains an empty native addon")
            tar_member(tar, "package/index.js")

    main = root / "npm" / "main" / f"usehid-{version}.tgz"
    if not main.is_file() or len(files(main.parent, "*.tgz")) != 1:
        fail("expected exactly one versioned main npm tarball")
    with tarfile.open(main, "r:gz") as tar:
        metadata = tar_json(tar, "package/package.json")
        if set(metadata.get("optionalDependencies", {})) != set(NATIVE_PACKAGES):
            fail("main npm optionalDependencies do not match native packages")
        for required in ("index.js", "index.d.ts", "native-loader.js", "README.md"):
            tar_member(tar, f"package/{required}")
        if any(name.endswith(".node") for name in tar.getnames()):
            fail("main npm package must not contain a platform native addon")


def check_cli(root):
    cli_root = root / "cli"
    directories = sorted(path for path in cli_root.iterdir()) if cli_root.is_dir() else []
    if {path.name for path in directories if path.is_dir()} != set(CLI_ARTIFACTS):
        fail("CLI artifact directories do not match the four release targets")
    for artifact, (filename, magic) in CLI_ARTIFACTS.items():
        path = cli_root / artifact / filename
        if not path.is_file():
            fail(f"missing CLI executable {path}")
        with path.open("rb") as file:
            if file.read(len(magic)) != magic:
                fail(f"{path} does not have the expected executable format")


def print_checksums(root):
    artifacts = sorted(path for path in root.rglob("*") if path.is_file())
    for path in artifacts:
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        print(f"{digest}  {path.relative_to(root)}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, required=True, help="downloaded artifact root")
    args = parser.parse_args()
    with (ROOT / "Cargo.toml").open("rb") as file:
        version = tomllib.load(file)["workspace"]["package"]["version"]
    check_wheels(args.root, version)
    check_npm(args.root, version)
    check_cli(args.root)
    print_checksums(args.root)
    print(f"release artifacts OK: version {version}, 15 wheels, 5 npm tarballs, 4 CLI binaries")


if __name__ == "__main__":
    main()
