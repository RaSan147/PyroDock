# battray migration notes

Last updated: 2026-12-21

## Scope

PyroDock vendors battray provider code in
`src_rs/src/plugins/battray_providers/` and reuses battray history/HID utilities
in `src_rs/src/`. This file records where the vendored code came from, what was
verified, and how to update it later.

## Upstream source

- Repository: <https://github.com/MertBak/battray> (MIT)
- Working copy: `P:\LOCAL_REPO\battray`
- Commit suggested by the user: `d630089c3555f374a21d9c25dc414717bfa6b5dd`
  ("chore: sync Scoop and rustyfiles manifests for v2.12.19", 2026-12-18)
- Commit that matches the vendored tree best: `0a13387`
  ("Bound HyperX Cloud III S recovery and report protocol outcomes (#25)
  (v2.15.3)", 2026-12-19)
- Current upstream: `v2.16.4` / `131aa88` (2026-12-20)

PyroDock's import commits are `94179fd` ("Init add battray") and
`5998214` ("Logitech is working, pulled everything from battray"), both from
2026-12-20. The branch head before this commit was `12f48ac`
("Improve Battery viewer").

## Cross-check

Method: extracted each battray commit into a temporary worktree, then compared
SHA-256 hashes of every file in `src/providers/` against
`src_rs/src/plugins/battray_providers/` at PyroDock HEAD `12f48ac`.

| battray ref | identical files | result |
| --- | --- | --- |
| `d630089` (v2.12.19) | 20/24 | Ancestor of `0a13387`; `hyperx.rs` differs because PyroDock includes the later HyperX fix |
| `0a13387` (v2.15.3) | 21/24 | Best baseline; only `bluetooth.rs`, `logitech.rs`, and `mod.rs` differ |
| `v2.16.4` | 18/24 | `compx.rs`, `oem.rs`, and `razer.rs` changed upstream after `0a13387`; the rest are local patches |

The three differences at `0a13387`:

- `bluetooth.rs` — 3 insertions, 1 deletion: a local PyroDock adjustment.
- `logitech.rs` — 279 insertions, 68 deletions: local Logitech/HID++ work.
  battray has not changed this file since `0a13387`, so the diff is entirely
  local.
- `mod.rs` — a PyroDock plugin aggregator/dispatcher, not a copy of battray's
  provider registry. battray's own `mod.rs` also changed before v2.16.4, so a
  direct diff is not meaningful.

Conclusion: the vendored provider set is based on **0a13387 (v2.15.3)**, not
`d630089`. `d630089` is close but predates the HyperX Cloud III S fix in
`hyperx.rs`.

## Later upstream changes not yet merged

Against `v2.16.4`, these vendored files are behind upstream:

- `compx.rs` — upstream `6dbb5a6` (WLMouse Beast Max 8K support, v2.16.1)
- `oem.rs` — upstream `131aa88` (Gamepower Kai Titanium, v2.16.4)
- `razer.rs` — upstream `10fc686` (wired Razer false-positive Sleeping fix,
  v2.16.3)

`bluetooth.rs`, `logitech.rs`, and `mod.rs` differ for local PyroDock reasons
(see above), not because of missing upstream features.

## Current branch state

- Branch: `ImportBattray`. Before this commit it was one commit ahead of
  `origin/ImportBattray` (`12f48ac` "Improve Battery viewer"); this commit adds
  the working-tree changes and these notes.
  - `src_rs/src/battery_history.rs` — persisted 7-day sample history, JSON
    load/save, `push_sample`/`samples_for`.
  - `src_rs/src/config.rs` — `Config::path()` accessor.
  - `src_rs/src/hid_util.rs` — `HidHandle::feature_exchange` (HID++ feature
    report exchange).
  - `src_rs/src/plugins/battery.rs` — 24-hour chart window, 7-day disk history,
    and per-device sampling.
  - `src_rs/src/plugins/battray_providers/logitech.rs` — feature cache,
    open/close per receiver slot, and feature-report exchange fallback.
  - `src_rs/src/plugins/mod.rs` — passes the history path alongside config.

Build/test: not run. No Rust toolchain (`cargo`/`rustc`) is installed in this
environment, so the Rust changes are committed but not verified by compilation.
Run `cargo test --locked` in `src_rs` before merging.

## Re-syncing from upstream

1. `git -C P:\LOCAL_REPO\battray fetch origin`
2. Pick the upstream release/tag you want, e.g. `v2.16.4`.
3. Compare per-file hashes. A worktree is easiest:
   ```powershell
   git -C P:\LOCAL_REPO\battray worktree add C:\Temp\battray-new v2.16.4
   ```
   Then diff `C:\Temp\battray-new\src\providers\*.rs` against
   `src_rs/src/plugins/battray_providers/`.
4. Preserve local patches: `bluetooth.rs`, `logitech.rs`, and `mod.rs` are
   PyroDock-specific. Re-apply them deliberately instead of overwriting them.
5. Update this file with the new baseline commit and any new upstream-vs-local
   gaps.

Note that battray is a standalone taskbar app while PyroDock is a dock plugin
port. Expect adaptation points in the HID handle API, event loop, config path,
persistence, and UI; provider algorithm code is the part that transfers most
directly.