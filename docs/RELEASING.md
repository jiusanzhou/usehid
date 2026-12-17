# Release Engineering

The release workflow builds and tests artifacts on every version tag, but external uploads remain disabled unless all of the following are true:

1. The tag is `v<version>` and matches the Rust workspace version.
2. `scripts/check_versions.py` confirms the Rust crates, Python project, main npm package, native npm packages, and optional dependency versions agree.
3. Rust/CLI contract tests, installed Python wheel tests, native Node tests, and Go/CGO contract tests have passed for the release artifacts.
4. The repository variable `USEHID_RELEASE_READY` is explicitly set to `true`.
5. The protected GitHub environment named `release` grants manual approval.

The `release` environment must have required reviewers configured in the repository settings. Creating the workflow alone does not configure those reviewers. No registry credentials or repository settings are changed by the source tree.

## Local preflight

Run from the repository root with Python 3.11 or newer:

```bash
python scripts/check_versions.py --tag v0.2.0
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p usehid --features desktop-acceptance --test desktop_acceptance
```

Then perform the binding-specific preflights documented in `usehid-python`, `usehid-node`, and `usehid-go`. Installation tests must use the built artifacts, not source-tree fallbacks. Real input and desktop-changing smoke tests are separate, explicitly authorized acceptance activities and are not part of the automated contract suite.

## Dry run

A `test-*` tag or manual `workflow_dispatch` builds the distributable artifacts and runs their tests but does not publish them. Before any release approval, `validate-artifacts` requires exactly 15 wheels, four native npm tarballs plus one main tarball, and four CLI executables. `scripts/check_release_artifacts.py` also inspects wheel metadata and native extensions, npm package contents, executable formats, and SHA-256 checksums. The dry-run jobs have no registry upload credentials.

Windows Go/CGO coverage uses a CI-only `x86_64-pc-windows-gnu` Rust target to match the MinGW linker. This is not an additional distributed package target.

## Desktop acceptance

Normal contract tests and release dry runs do not capture or mutate a desktop. Their `validate` cases cover mutating actions, screenshots, windows, images, and waits without executing them; wait timing tests use an injected fake clock. `.github/workflows/desktop-acceptance.yml` is manual-only and additionally requires the protected `desktop-acceptance` environment, a provisioned runner, the exact authorization token, and explicit selection of the ignored feature-gated test. It starts only the test-owned fixture window and never selects a pre-existing user window. Fixture input is accepted only when the fixture's independent event log contains the event; an Agent success response alone is insufficient. Screenshots remain local by default. Linux Xvfb acceptance covers display/capture/matching/window infrastructure only; it does not prove `/dev/uhid` input injection. macOS and Windows require unlocked interactive runners with the relevant permissions already provisioned. Multi-display acceptance requires an explicit negative-origin topology profile and must be reported as unverified when that topology is unavailable.

## External uploads

PyPI, npm, and GitHub Release uploads run only for `v*` tags after the build/test jobs and the protected `release` environment approval. PyPI uses OIDC trusted publishing. npm uses `NPM_TOKEN` when that secret is configured; otherwise it installs a current npm CLI and attempts OIDC trusted publishing, which must also be configured for each npm package. The npm job publishes the four tested native platform tarballs first and the main package last, so the main package never precedes its required optional dependencies. Go is currently distributed as source with a separately built Rust static library; the workflow does not upload a Go module, native static libraries, or the Rust crate automatically.

If only the npm upload fails after a release run has passed `validate-artifacts`, a manual `workflow_dispatch` with `npm_artifacts_run_id` set to that run ID runs only the protected npm recovery job. It downloads the exact tested tarballs from the original run and does not rebuild packages, move the release tag, or repeat PyPI/GitHub uploads. An empty input retains the normal non-publishing dry-run behavior.

Implementation work and local verification do not authorize tagging, pushing, approving the environment, or publishing packages.
