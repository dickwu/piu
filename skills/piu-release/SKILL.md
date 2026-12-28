---
name: piu-release
description: >
  Publish a new release of the PIU desktop API client and monitor CI.
  Use when the user asks to "publish a release", "cut a release", "bump the version",
  "release a new version", "check ci" after changes are committed, or
  "write release notes" / "publish release notes".
  Delegates the ENTIRE release process (pre-flight, README update, commit, publish,
  CI monitoring, release notes) to a Sonnet sub-agent for autonomous execution.
---

# PIU Release Workflow

## Execution Model

**Delegate everything to a Sonnet sub-agent.** The Lead spawns a single `general-purpose`
agent with `model: "sonnet"` and `mode: "bypassPermissions"` that handles the entire
release pipeline autonomously. The Lead does NOT run any commands itself — it only
reviews the sub-agent's final report.

## Sub-Agent Prompt Template

Spawn the agent with this prompt (fill in `<VERSION>` if the user specified one,
otherwise omit the version arg so `publish.sh` auto-increments patch):

````
You are the PIU release agent. Execute the FULL release pipeline for the PIU desktop
API client. Work autonomously — do not ask questions. Report results at the end.

## Step 1: Pre-flight

```bash
git status --short
```

If there are uncommitted changes:
1. Read every modified file to understand the changes
2. Stage and commit with an appropriate conventional commit message (feat/fix/refactor)
3. If changes span multiple concerns, create separate commits
4. NEVER use `git add -A` — stage specific files

## Step 2: Analyze diff for README update

```bash
git tag --sort=-v:refname | head -2
git log --oneline <prev-tag>..HEAD --no-merges
git diff --stat <prev-tag>..HEAD -- ':!src-tauri/Cargo.lock'
```

Read `README.md` and check if it needs updating based on what changed:
- **Features list** — add entries for new user-facing features
- **Tech stack table** — verify framework versions match package.json / Cargo.toml
- **Project structure** — update if new directories or key files were added
- **Installation table** — verify all platforms listed
- **"How it works" sections** — update if new concepts were added (e.g. hooks, targeted variables)

If README needs changes:
1. Read the full README
2. Edit it with accurate, concise additions matching the existing voice/style
3. Commit separately: `docs: update README for v<next-version>`

## Step 3: Run publish.sh

```bash
./publish.sh <VERSION_IF_SPECIFIED>
```

If it fails (e.g. clippy error), fix the issue and retry (max 2 retries).
After success, extract the new version from the script output.

## Step 4: Monitor CI

```bash
gh run list --limit 5
```

Two workflows trigger per release:
- **CI** (branch push) — cross-platform build validation (~8 min)
- **Release** (tag push `v*`) — builds + signs artifacts + publishes draft release (~15-17 min)

Poll every 2 minutes with `gh run list --limit 4`. Do NOT proceed to release notes
until the **Release** workflow shows `completed success`.

**CRITICAL**: The Release workflow creates a DRAFT release. Each matrix job uploads
artifacts to this draft. Publishing before all jobs complete causes missing binaries.

## Step 5: Generate and publish release notes

```bash
git tag --sort=-v:refname | head -2
git log --oneline <prev-tag>..<new-tag> --no-merges
```

Categorize commits:
- **feat:** → "New Features"
- **fix:** → "Bug Fixes"
- **refactor/perf:** → "Improvements"
- **chore/ci/docs:** → "Maintenance"

Omit empty sections. Keep bullets concise. Use this template:

```markdown
## What's Changed

### New Features
- <description>

### Bug Fixes
- <description>

### Improvements / Maintenance
- <description>

**Full Changelog**: https://github.com/dickwu/piu/compare/v<prev>...v<new>
```

Publish (ONLY after Release workflow is `completed success`):

```bash
gh release edit v<version> --draft=false --notes "$(cat <<'EOF'
<generated notes>
EOF
)"
```

## Step 6: Final report

Report back with:
- Version released
- README changes made (if any)
- CI status (both workflows)
- Release URL
- Release notes published (yes/no)
````

## Homebrew Cask Update

The Release workflow has an `update-homebrew-cask` job that automatically updates
`dickwu/homebrew-tap` after all platform builds succeed. It:
1. Downloads the arm64 + x64 `.dmg` files from the new release
2. Computes SHA256 hashes
3. Updates `Casks/piu.rb` in the tap repo via GitHub API

**Requires:** A `TAP_GITHUB_TOKEN` secret in the PIU repo with `repo` scope for
`dickwu/homebrew-tap`. If the secret is missing, the cask update step will fail
silently — manually run the update:

```bash
VERSION=<new-version>
SHA_ARM64=$(curl -sL "https://github.com/dickwu/piu/releases/download/v${VERSION}/Piu_${VERSION}_aarch64.dmg" | shasum -a 256 | cut -d' ' -f1)
SHA_X64=$(curl -sL "https://github.com/dickwu/piu/releases/download/v${VERSION}/Piu_${VERSION}_x64.dmg" | shasum -a 256 | cut -d' ' -f1)
# Then update Casks/piu.rb in dickwu/homebrew-tap with new version + SHAs
```

### Verifying Brew Install

```bash
brew tap dickwu/tap
brew install --cask piu
# or upgrade existing
brew upgrade --cask piu
```

macOS builds are Developer ID signed and notarized, so no quarantine workaround is needed.
