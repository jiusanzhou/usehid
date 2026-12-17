#!/usr/bin/env python3
"""Check release version consistency without third-party dependencies."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import tomllib


ROOT = Path(__file__).resolve().parents[1]


def fail(message):
    raise SystemExit(f"version check failed: {message}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--tag", help="release tag, for example v0.2.0")
    args = parser.parse_args()

    with (ROOT / "Cargo.toml").open("rb") as file:
        workspace = tomllib.load(file)
    version = workspace["workspace"]["package"]["version"]

    with (ROOT / "usehid-python/pyproject.toml").open("rb") as file:
        python_version = tomllib.load(file)["project"]["version"]
    if python_version != version:
        fail(f"Python is {python_version}, Rust workspace is {version}")

    go_source = (ROOT / "usehid-go/usehid.go").read_text(encoding="utf-8")
    go_match = re.search(r'(?m)^\s*Version\s*=\s*"([^"]+)"', go_source)
    if not go_match or go_match.group(1) != version:
        fail("Go Version constant does not match the Rust workspace")

    metadata = json.loads(
        subprocess.check_output(
            [
                "cargo",
                "metadata",
                "--format-version",
                "1",
                "--no-deps",
                "--locked",
            ],
            cwd=ROOT,
            text=True,
        )
    )
    rust_packages = {package["name"]: package["version"] for package in metadata["packages"]}
    expected_crates = {"usehid", "usehid-cli", "usehid-python", "usehid-node", "usehid-ffi"}
    missing = expected_crates - rust_packages.keys()
    if missing:
        fail(f"missing Rust packages: {', '.join(sorted(missing))}")
    for name in sorted(expected_crates):
        if rust_packages[name] != version:
            fail(f"{name} is {rust_packages[name]}, Rust workspace is {version}")

    node_root = ROOT / "usehid-node"
    package_files = [
        path
        for path in node_root.rglob("package.json")
        if "node_modules" not in path.parts and "target" not in path.parts
    ]
    packages = {}
    for path in package_files:
        package = json.loads(path.read_text(encoding="utf-8"))
        if "name" in package:
            packages[package["name"]] = (package, path)
    if len(packages) < 5:
        fail("expected the main npm package and at least four native platform packages")

    main_package = json.loads((node_root / "package.json").read_text(encoding="utf-8"))
    main_name = main_package["name"]
    for name, (package, path) in packages.items():
        if package.get("version") != version:
            fail(f"npm package {name} at {path} is not version {version}")

    optional = main_package.get("optionalDependencies", {})
    native_names = set(packages) - {main_name}
    if set(optional) != native_names:
        fail("main npm optionalDependencies do not exactly match native platform packages")
    for name, dependency_version in optional.items():
        if dependency_version != version:
            fail(f"optional dependency {name} is {dependency_version}, expected {version}")

    if args.tag and args.tag != f"v{version}":
        fail(f"tag {args.tag} does not match version {version}")

    print(f"version consistency OK: {version} ({len(packages)} npm packages)")


if __name__ == "__main__":
    main()
