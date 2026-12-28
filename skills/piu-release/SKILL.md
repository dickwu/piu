---
name: piu-release
description: >
  Prepare and publish a Piu desktop release, monitor GitHub Actions, write
  release notes, and verify the Homebrew cask. Also use for status checks
  or notes on an existing release.
---

# Piu release

Work from the repository root. For status or notes alone, locate the existing run and tag and skip publication.

## Pre-flight and README

```bash
git status --short --branch
gh auth status
git tag --sort=-v:refname | head
previous=$(git describe --tags --match 'v*' --abbrev=0)
git log --oneline --no-merges "$previous"..HEAD
git diff --stat "$previous"..HEAD -- ':!src-tauri/Cargo.lock'
```

Confirm the intended changes are on `main`, the previous tag is correct, the new tag is unused and versions agree in `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and `package.json`. Check `README.md` for affected features, installation, stack versions and usage. Prepare any needed documentation separately. Start publication with a clean tree because the script stages broadly. Keep unrelated work out of the release.

Use a Mac with BSD `sed -i ''`, Git, authenticated GitHub CLI, Rust with rustfmt and Clippy, and Bun. Run `bun run lint` (oxlint --deny-warnings) and `bun run lint:antd` separately. CI also runs both on Ubuntu. Neither runs inside `publish.sh`.

## Publish once

Run `./publish.sh` for a patch increment or `./publish.sh 0.2.0` for an explicit version without the v prefix. The script does the following.

1. Checks for `gh` and `cargo`. In `src-tauri` it runs `cargo fmt` and `cargo clippy --all-targets --all-features -- -D warnings`. Any dirty status triggers an attempted formatting commit staging `src-tauri/src`.
2. Reads the current Cargo version, edits the three manifests above and attempts `cargo update -p piu` for the lockfile. It ignores failure of that update, so verify the result.
3. Stages all changes, commits the bump, creates an annotated `v<VERSION>` tag and pushes `main` followed by the tag to `origin`.

Record the tag and commit. On failure inspect local and remote progress before retrying so a partial push does not cause a second bump.

## Monitor CI and Release

Prefer completion notifications or a `workflow_run` webhook with action `completed`. Match repository, workflow, ref and commit SHA. Check each conclusion. For manual inspection use:

```bash
gh run list --workflow ci.yml --branch main --limit 5
gh run list --workflow release.yml --limit 5
gh run view "$RUN_ID"
gh run watch "$RUN_ID" --exit-status
```

- `.github/workflows/ci.yml` validates branch pushes and pull requests targeting main or master. Both Mac targets use GitHub-hosted `macos-latest`.
- `.github/workflows/release.yml` runs on `v*` tag pushes or manual dispatch. The `publish-tauri` matrix uses `max-parallel: 1` across all four builds and `fail-fast: false`. Linux (deb and rpm) uses GitHub-hosted `ubuntu-24.04` and Windows uses GitHub-hosted `windows-latest`.
- Both `aarch64-apple-darwin` and `x86_64-apple-darwin` run on the self-hosted MacBook Pro with labels `[self-hosted, macOS, ARM64, piu-mac]`. A `codesign` wrapper selects an isolated temporary keychain under `RUNNER_TEMP` for Developer ID signing. The user keychain search list is never modified. Tauri signs, notarizes and staples the .app, packages it for the updater and signs the .dmg. The workflow separately notarizes and staples the .dmg, checks the bundles and updater archive, replaces the uploaded disk image and cleans up temporary signing material.
- Builds upload to a draft with updater metadata. Once **all** matrix jobs succeed, `publish-release` on `ubuntu-latest` automatically publishes it. Leave publication to that job. A subsequent tap failure can leave a live release with an outdated cask.

## Notes and assets

Set `TAG` to the recorded tag. Check publication and platform assets including `latest.json`. Review commits from the previous tag, group user-facing changes into features, fixes and improvements, omit empty sections and include the comparison link. Preserve relevant existing notes. After publication, set `NOTES` to the reviewed Markdown and update only the notes.

```bash
gh release view "$TAG" --json isDraft,url,assets,body
git log --no-merges --oneline "$previous".."$TAG"
gh release edit "$TAG" --notes "$NOTES"
```

## Homebrew verification and recovery

`update-homebrew-cask` needs `publish-release` and runs on `ubuntu-latest`. It downloads both published DMGs, computes hashes with `sha256sum`, rejects identical hashes and uses `base64 -w 0` plus the GitHub Contents API to write `Casks/piu.rb` in `dickwu/homebrew-tap` with `TAP_GITHUB_TOKEN`. Signed and notarized builds need no quarantine workaround.

```bash
gh api repos/dickwu/homebrew-tap/contents/Casks/piu.rb -H 'Accept: application/vnd.github.raw+json'
```

Verify the version, URLs and both hashes. For manual recovery use an empty temporary directory and a credential with tap write access. Reproduce the workflow's download and hash steps on Linux:

```bash
VERSION=${TAG#v}
gh release download "$TAG" --repo dickwu/piu --pattern "Piu_${VERSION}_aarch64.dmg" --pattern "Piu_${VERSION}_x64.dmg"
sha256sum "Piu_${VERSION}_aarch64.dmg" "Piu_${VERSION}_x64.dmg"
```

Require distinct hashes. Set the cask version without `v`, put aarch64 under `on_arm` and x64 under `on_intel`. Use the workflow template and PUT the encoded file with a commit message and the existing file SHA for an update. Omit the SHA only for creation. On macOS use `shasum -a 256` and `base64 < file | tr -d '\n'`. Re-read the tap after recovery.

Report version, tag, commit, README changes, CI and Release conclusions, release URL, assets, notes status, cask verification and any remaining failures.
