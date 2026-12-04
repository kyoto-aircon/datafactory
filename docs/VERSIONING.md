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
   (`datafactory-<os>-<arch>[.exe]`, used by the in-app updater) AND a scoop
   archive containing `dist/{datafactory,df,df-mcp}` — the layout the bucket
   manifest's `extract_dir: "dist"` expects. Numbered releases publish
   `datafactory-<os>-<arch>.zip` (a tag's assets never change, so the name can
   stay fixed). The rolling `nightly` release instead publishes
   `datafactory-windows-x86_64-<sha>.zip`, because its assets are CLOBBERED on
   every push: pinning a sha256 to a fixed name races the next build, and a
   stale bucket copy then fails with "Hash check failed" — the manifest must
   point at bytes that never change under it. The two most recent sha-named
   zips are kept alongside the current one and older ones are pruned.
   Both archives are real deflated ZIPS made with python's `zipfile`: do NOT go
   back to `tar -a -c -f x.zip`, because GNU tar (Git Bash on the Windows
   runner) has no `.zip` mapping and silently writes an uncompressed tar under
   a `.zip` name — 7-Zip installs it only by sniffing the format, at roughly
   2.5× the download size.
   The bucket manifests live in the GitLab bucket repo
   (`gitlab.com/npid-ultimate/scoop-bucket`, `bucket/*.json`), not here — and
   they are updated AUTOMATICALLY: `release.yml` commits a bump of
   `bucket/datafactory.json` (version, url, sha256 of the zip) after each
   release, and `nightly.yml` commits `bucket/datafactory-nightly.json`
   (version = UTC build timestamp `YYYY.MM.DD.HHMM`, url, sha256) after every
   push to main. Both steps use
   the GitLab API with the `GITLAB_BUCKET_TOKEN` repo secret — a GitLab
   personal access token with `write_repository` on `npid-ultimate/scoop-bucket`,
   added under Settings → Secrets and variables → Actions. Without the secret
   the steps skip, and `nightly.yml` raises a workflow warning so the drift is
   visible instead of silent; bump the manifests by hand in that case.
   The nightly manifest's version is a **timestamp, not the commit SHA**:
   scoop decides whether to update with `Compare-Version`, which compares
   non-numeric parts as plain strings, and a SHA has no order — `a5b636d` sorts
   *below* `e8c7f8f`, so `scoop update` answered "latest version installed"
   while `scoop info` correctly said "Update to a5b636d available". A monotonic
   timestamp removes the ambiguity and needs no per-user `scoop config`;
   the SHA still lives in the asset name and URL, and the in-app per-commit
   channel compares the nightly release **name** (the SHA), not this field.
   The manifest carries no `checkver` for the same reason: it is written by
   `nightly.yml`, and a sha-matching `checkver` would reintroduce an unordered
   version if bucket tooling ever ran.
   If `scoop install`/`scoop update` fails with "Hash check failed", the local
   bucket copy is stale (it pins the hash of a build that has since been
   clobbered): run `scoop update` to refresh the bucket from GitLab, then
   retry. Compare the manifest's `hash` with the asset's sha256 to tell a stale
   bucket from a genuinely corrupted download.

## Update channels (app side)

- **Releases only (default)**: polls `releases/latest`, compares the tag to
  `CARGO_PKG_VERSION` (semver-ish, see `is_newer` in `app/src/updates.rs`).
- **Per commit (nightly)**: polls `releases/tags/nightly`, compares the release
  name (short SHA) to the build's `DATAFACTORY_GIT_SHA`.
