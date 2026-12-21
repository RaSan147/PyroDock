# battray migration notes

Last updated: 2026-12-21

## Scope

PyroDock vendors battray provider code in
`src_rs/src/plugins/battray_providers/` and reuses battray history/HID utilities
in `src_rs/src/`. This file records the upstream baseline, the migration
commit, and build/test status. Per-file development notes, diffs, patch
references, and reasons live in
`src_rs/src/plugins/battray_providers/notes/`.

## Upstream source

- Repository: <https://github.com/MertBak/battray> (MIT)
- Working copy: `P:\LOCAL_REPO\battray`
- Original best baseline: `0a13387`
  ("Bound HyperX Cloud III S recovery and report protocol outcomes (#25)
  (v2.15.3)", 2026-12-19)
- Vendored baseline after migration: `v2.16.4` / `131aa88`
  ("Add Gamepower Kai Titanium Ultra (4C4A:4558) JieLi 2.4G headset support
  (v2.16.4)", 2026-12-20)
- Migration commit: `6c152f5` ("Sync battray providers to v2.16.4")
- Upstream HEAD `e95a3d4` only syncs Scoop/rustyfiles manifests; providers are
  unchanged, so `v2.16.4` remains the provider baseline.

PyroDock's import commits are `94179fd` ("Init add battray") and
`5998214` ("Logitech is working, pulled everything from battray"), both from
2026-12-20. The migration sits on `12f48ac` ("Improve Battery viewer")
with `ac5f00b` (notes + persistent battery history) and `6c152f5`
(provider sync).

## Migration summary

Commit `6c152f5` replaced `compx.rs`, `oem.rs`, and `razer.rs` with upstream
`v2.16.4` versions, added `custom_profiles.rs`, wired custom profiles into
`mod.rs` between Bluetooth and `standard_hid` in both poll paths, added
`config_path()` to `config.rs`, and applied two saved patches.

Result: **22/25** provider files match `v2.16.4` byte-for-byte. The three
intentional local differences are documented under `notes/`.

## Per-file details (plugin folder)

All files below live in
`src_rs/src/plugins/battray_providers/notes/`:

- `README.md` — folder index and the exact re-sync pipeline
- `bluetooth.rs.notes.md` — connected-only Bluetooth filter (patch `0001`)
- `logitech.rs.notes.md` — HID++ hardening (patch `0002`)
- `mod.rs.notes.md` — local PyroDock aggregator (no patch; intentional)

Patch files are at `patches/battray/0001-bluetooth-connected-only.patch` and
`patches/battray/0002-logitech-hidpp-hardening.patch`.

## Branch and build/test status

- Branch: `ImportBattray`. HEAD `e454a05`
  ("Document Battray v2.16.4 migration pipeline"), on top of `6c152f5`
  (providers) and `ac5f00b` (notes + persistent battery history), then
  `12f48ac` ("Improve Battery viewer"). Not pushed.
- Verified: `cargo check --locked`, `cargo build --locked`, and
  `cargo test --locked` pass in `src_rs`; 135 passed, 0 failed (about 86s;
  one hardware probe test runs over a minute).
- Remaining warnings are pre-existing dead-code/unused-item warnings plus the
  local sync `poll_all`/`assign_physical_ids` parity helpers. They are not
  build errors.

## Re-sync summary

Baseline: `v2.16.4` (`131aa88`):

1. `git -C P:\LOCAL_REPO\battray fetch origin`, then worktree a new tag
   (e.g. `git -C P:\LOCAL_REPO\battray worktree add C:\Temp\battray-new v2.16.4`)
2. Copy providers except `bluetooth.rs`/`logitech.rs`/`mod.rs` into
   `src_rs/src/plugins/battray_providers/` (this also replaces/adds
   `custom_profiles.rs`)
3. Restore `bluetooth.rs`/`logitech.rs` to clean upstream and apply
   `0001` then `0002` from the PyroDock root
4. Keep `mod.rs` local; re-add the `custom_profiles` hook and `config_path()`
   if lost
5. Verify: `git diff --check`, `cargo check --locked`, `cargo test --locked`,
   and 22/25 provider hash match

Exact commands and patch-blob notes: `notes/README.md`.

Note: battray is a standalone taskbar app while PyroDock is a dock plugin port;
expect adaptation points in the HID handle API, event loop, config path,
persistence, and UI. Provider algorithm code is the part that transfers most
directly.