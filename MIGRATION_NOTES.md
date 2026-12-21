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
- Commit that matched the original vendored tree best: `0a13387`
  ("Bound HyperX Cloud III S recovery and report protocol outcomes (#25)
  (v2.15.3)", 2026-12-19)
- Vendored baseline after the 2026-12-21 migration: `v2.16.4` / `131aa88`
  ("Add Gamepower Kai Titanium Ultra (4C4A:4558) JieLi 2.4G headset support
  (v2.16.4)", 2026-12-20)
- Migration commit: `6c152f5` ("Sync battray providers to v2.16.4")

Upstream HEAD `e95a3d4` only syncs Scoop/rustyfiles manifests and does not
change providers, so `v2.16.4` is the provider baseline.

PyroDock's import commits are `94179fd` ("Init add battray") and
`5998214` ("Logitech is working, pulled everything from battray"), both from
2026-12-20. The migration sits on `12f48ac` ("Improve Battery viewer") with
two commits: `ac5f00b` (notes + persistent battery history) and `6c152f5`
(provider sync).

## Cross-check

Method: extracted each battray commit into a temporary worktree, then compared
SHA-256 hashes of every file in `src/providers/` against
`src_rs/src/plugins/battray_providers/` at PyroDock HEAD `12f48ac`.

| battray ref | identical files | result |
| --- | --- | --- |
| `d630089` (v2.12.19) | 20/24 | Ancestor of `0a13387`; `hyperx.rs` differs because PyroDock includes the later HyperX fix |
| `0a13387` (v2.15.3) | 21/24 | Best baseline; only `bluetooth.rs`, `logitech.rs`, and `mod.rs` differ |
| `v2.16.4` | 18/24 before migration | `compx.rs`, `oem.rs`, and `razer.rs` changed upstream after `0a13387`; the rest were local patches |

After the migration (`6c152f5`) the directory has 25 files and **22/25**
match `v2.16.4` byte-for-byte. The three intentional differences are
`bluetooth.rs` and `logitech.rs` (saved local patches) and `mod.rs` (the local
PyroDock aggregator; upstream has no equivalent single aggregator file).

At `0a13387`, before the v2.16.4 sync, the differences were:

- `bluetooth.rs` — 3 insertions, 1 deletion: a local PyroDock adjustment.
- `logitech.rs` — 279 insertions, 68 deletions: local Logitech/HID++ work.
  battray has not changed this file since `0a13387`, so the diff is entirely
  local.
- `mod.rs` — a PyroDock plugin aggregator/dispatcher, not a copy of battray's
  provider registry. battray's own `mod.rs` also changed before v2.16.4, so a
  direct diff is not meaningful.

Conclusion: the original vendored set was based on **0a13387 (v2.15.3)**, not
`d630089`; `d630089` is close but predates the HyperX Cloud III S fix in
`hyperx.rs`. The v2.16.4 sync replaced the three stale providers and added the
new custom-profile provider, so the base is now `131aa88`.

## Merged in the v2.16.4 migration

Commit `6c152f5` ("Sync battray providers to v2.16.4") vendors:

- `compx.rs` — upstream `6dbb5a6` (WLMouse Beast Max 8K support, v2.16.1)
- `razer.rs` — upstream `10fc686` (wired Razer false-positive Sleeping fix,
  v2.16.3)
- `oem.rs` — upstream `131aa88` (Gamepower Kai Titanium, v2.16.4)
- `custom_profiles.rs` — the upstream v2.16.4 custom-profile provider, wired
  into `mod.rs` between Bluetooth and `standard_hid` in both poll paths.

`bluetooth.rs`, `logitech.rs`, and `mod.rs` still differ from upstream for
local PyroDock reasons (see above), not because of missing upstream features.

## Current branch state

- Branch: `ImportBattray`. HEAD is `6c152f5` ("Sync battray providers to
  v2.16.4"), on top of `ac5f00b` (notes + persistent battery history) and
  `12f48ac` ("Improve Battery viewer"). Not pushed.
  - `src_rs/src/battery_history.rs` — persisted 7-day sample history, JSON
    load/save, `push_sample`/`samples_for`.
  - `src_rs/src/config.rs` — `Config::path()` accessor plus free
    `config_path()` for `custom_profiles.rs`.
  - `src_rs/src/hid_util.rs` — `HidHandle::feature_exchange` (HID++ feature
    report exchange).
  - `src_rs/src/plugins/battery.rs` — 24-hour chart window, 7-day disk history,
    and per-device sampling.
  - `src_rs/src/plugins/battray_providers/logitech.rs` — feature cache,
    open/close per receiver slot, and feature-report exchange fallback.
  - `src_rs/src/plugins/mod.rs` — passes the history path alongside config.

Build/test: verified. `cargo check --locked`, `cargo build --locked`, and
`cargo test --locked` in `src_rs` all pass. The test run reports 135 passed,
0 failed (about 86s; one hardware probe test runs over a minute). Remaining
warnings are pre-existing dead-code/unused-item warnings; the new code compiles
without new errors. Re-run `cargo test --locked` after any future provider
change.

## Re-syncing from upstream

Baseline: `v2.16.4` (`131aa88`). The patches use PyroDock-relative paths
(`a/src_rs/...`), so apply them from the PyroDock root, not inside the Battray
worktree.

1. Fetch and create a clean worktree:
   ```powershell
   git -C P:\LOCAL_REPO\battray fetch origin
   git -C P:\LOCAL_REPO\battray worktree add C:\Temp\battray-new v2.16.4
   ```
2. Copy every provider except the three local adapters. This also replaces or
   adds `custom_profiles.rs`:
   ```powershell
   $src = 'C:\Temp\battray-new\src\providers'
   $dst = 'P:\C_coding\Python\PyroDock\src_rs\src\plugins\battray_providers'
   Get-ChildItem $src -Filter *.rs |
     Where-Object { $_.Name -notin 'bluetooth.rs','logitech.rs','mod.rs' } |
     Copy-Item -Destination $dst -Force
   ```
3. Restore the two patched files to their clean upstream state, then apply the
   saved patches in order (`0001` then `0002`; they touch different files, but
   keep the numeric order):
   ```powershell
   Copy-Item $src\bluetooth.rs $dst\bluetooth.rs -Force
   Copy-Item $src\logitech.rs $dst\logitech.rs -Force
   git -C P:\C_coding\Python\PyroDock apply patches/battray/0001-bluetooth-connected-only.patch
   git -C P:\C_coding\Python\PyroDock apply patches/battray/0002-logitech-hidpp-hardening.patch
   ```
   This step is only valid while the local bluetooth/logitech changes are fully
   captured by those patches. Their clean blobs are `7124529` (bluetooth) and
   `50aa01a` (logitech). If a newer local change exists that is not patched,
   re-apply it manually instead.
4. Keep `mod.rs` local. If the custom-profiles hook was lost, re-add
   `pub mod custom_profiles;` after `pub mod corsair;` and call
   `custom_profiles::poll_custom_profiles(&hid_devices, &devices)` between the
   Bluetooth poll and `standard_hid::poll` in both `poll_all` and
   `poll_all_async`, with `poll_stopped()` checks. Upstream uses the same
   ordering.
5. If upstream still expects it, add
   `pub fn config_path() -> Option<PathBuf>` in `src_rs/src/config.rs` returning
   `Some(Config::default_path())`; `custom_profiles.rs` uses it to locate
   `custom-devices.ini` beside the active config.
6. Verify before committing:
   ```powershell
   git -C P:\C_coding\Python\PyroDock diff --check
   cargo check --locked   # in src_rs
   cargo test --locked    # in src_rs
   ```
   Compare hashes: 22/25 provider files should equal v2.16.4, with only the
   three intentional differences. Confirm the patches reproduce the local
   bluetooth/logitech files by applying them to clean copies and diffing with
   `git diff --no-index` (no output means identical).
7. Update this file with the new baseline/tag and any remaining upstream-vs-local
   gaps.

Note that battray is a standalone taskbar app while PyroDock is a dock plugin
port. Expect adaptation points in the HID handle API, event loop, config path,
persistence, and UI; provider algorithm code is the part that transfers most
directly.