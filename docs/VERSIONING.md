# Versioning doctrine — DataFactory

One scheme, so developers/agents know what version to set and so releases
automate cleanly. The in-app updater (`app/src/updates.rs`) and the release
automation (`.github/workflows/release.yml`, `nightly.yml`) both follow this.

## Where the version lives

All seven workspace crates share one version string (`app/`, `backend/`,
`cli/`, `compilers/`, `format/`, `mcp/`, `projections/` — `Cargo.toml` +
`Cargo.lock`, always bumped together in one PR). The app embeds
`CARGO_PKG_VERSION` at build time and `build.rs` embeds the commit SHA
(`DATAFACTORY_GIT_SHA`); the updater compares those against GitHub releases.

## The scheme

Conceptually versions are four-part `0.1.y.x` while the app is in
alpha/beta (major `0`). Cargo only stores three numeric parts, so the split is:

| Conceptual | Meaning | Cargo.toml | Published as |
|---|---|---|---|
| `0.1.y.1` | **Full release** — bump `y` (the "minor" full-release counter), `x` resets to 1 | `version = "0.1.y"` | tag `v0.1.y` → `release.yml` builds binaries and publishes the release marked **latest** (what the "Releases only" update channel polls) |
| `0.1.y.x` | **Nightly / small commits** — `x` counts commits since the last full release; no Cargo bump | stays `"0.1.y"` | every push to `main` → `nightly.yml` publishes the rolling `nightly` prerelease, **named with the short commit SHA** (what the "Per commit (nightly)" update channel compares against `DATAFACTORY_GIT_SHA`) |
| `z.1.1.1` | **Stable era** — only once out of alpha/beta: major `z >= 1` (first stable: `1.0.0`) | `version = "z.y.p"` | tag `vz.y.p` → same `release.yml` path |

Current state: alpha/beta era, so versions look like `0.1.2` (latest full
release) with nightlies on top as `nightly (<sha>)`.

## Rules

1. **Full release**: bump `y` in all seven `Cargo.toml` files (+ `Cargo.lock`)
   in a PR, merge, then `git tag v0.1.y && git push origin v0.1.y`.
   `release.yml` guards that the tag exactly matches the workspace version.
2. **Nightly**: just push to `main` — no version bump, no tag. The nightly
   release's name is the short SHA; the app treats a different SHA as an update.
3. **Never** tag a version that doesn't match the merged `Cargo.toml`, and
   never bump only some crates — the updater compares the tag against the
   embedded `CARGO_PKG_VERSION`, so a mismatch means every install nags for an
   "update" that isn't one.
4. Pre-release suffixes (`-alpha`, `-beta`, `-rc.N`) are allowed in Cargo and
   compare as *older* than the plain release (`0.1.0-alpha` < `0.1.0`), but the
   public releases since 0.1.0 use plain numbers — don't reintroduce suffixes
   on release tags.
5. **Scoop** has two packages mirroring the two channels: `datafactory`
   tracks the latest numbered release, `datafactory-nightly` tracks the rolling
   `nightly` release. The app picks the package from its update channel
   (`scoop_package` in `app/src/updates.rs`): releases-only →
   `scoop update datafactory`, per-commit → `scoop update datafactory-nightly`
   (falling back to `scoop install` if that package isn't installed yet).
   Each release publishes, per platform, the raw app binary
   (`datafactory-<os>-<arch>[.exe]`, used by the in-app updater) AND
   `datafactory-<os>-<arch>.zip` containing `dist/{datafactory,df,df-mcp}` — the
   layout the bucket manifest's `extract_dir: "dist"` expects. The bucket
   manifests live in the GitLab bucket repo
   (`gitlab.com/npid-ultimate/scoop-bucket`, `bucket/*.json`), not here — and
   they are updated AUTOMATICALLY: `release.yml` commits a bump of
   `bucket/datafactory.json` (version, url, sha256 of the zip) after each
   release, and `nightly.yml` commits `bucket/datafactory-nightly.json`
   (version = short SHA, url, sha256) after every push to main. Both steps use
   the GitLab API with the `GITLAB_BUCKET_TOKEN` repo secret — a GitLab
   personal access token with `write_repository` on `npid-ultimate/scoop-bucket`,
   added under Settings → Secrets and variables → Actions. Without the secret
   the steps skip; bump the manifests by hand in that case.

## Update channels (app side)

- **Releases only (default)**: polls `releases/latest`, compares the tag to
  `CARGO_PKG_VERSION` (semver-ish, see `is_newer` in `app/src/updates.rs`).
- **Per commit (nightly)**: polls `releases/tags/nightly`, compares the release
  name (short SHA) to the build's `DATAFACTORY_GIT_SHA`.
