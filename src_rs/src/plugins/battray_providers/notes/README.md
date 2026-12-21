# Battray provider sync — per-file details

Baseline: Battray `v2.16.4` (`131aa88`, 2026-12-20).
Migration commit: `6c152f5` ("Sync battray providers to v2.16.4").
Result: **22/25** provider files match `v2.16.4` byte-for-byte. Three files are
intentionally local:

| File | Local difference | Diff vs `v2.16.4` | Patch / diff snapshot |
| --- | --- | --- | --- |
| `bluetooth.rs` | Only presently connected Bluetooth devices are emitted | 3+/1- | `patches/battray/0001-bluetooth-connected-only.patch`, `notes/bluetooth.rs.diff` |
| `logitech.rs` | HID++ hardening: feature cache, per-slot open/close, feature-exchange fallback, error states, ADC `0x1F20`, flexible report sizes | 279+/68- | `patches/battray/0002-logitech-hidpp-hardening.patch`, `notes/logitech.rs.diff` |
| `mod.rs` | Local PyroDock aggregator (not upstream Battray `mod.rs`): sync/async poll, dedupe by id/name, 5-minute resurrection, history/ETA; no pause/stats/wake/legacy-id storage | 259+/473- | `notes/mod.rs.diff` (intentional, not applied as a patch) |

See the matching `*.notes.md` file for development context, the full diff,
reasons, verification, and re-sync steps for each file.

## Exact re-sync pipeline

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
   This step is valid while the local bluetooth/logitech changes are fully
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
7. Update these notes and the root `MIGRATION_NOTES.md` with the new
   baseline/tag and any remaining upstream-vs-local gaps.

## Verification status (2026-12-21)

- `cargo check --locked`, `cargo build --locked`, and `cargo test --locked`
  pass in `src_rs`; the test run reports 135 passed, 0 failed (about 86s; one
  hardware probe test runs over a minute).
- Both patches apply cleanly to clean `v2.16.4` copies and reproduce the local
  `bluetooth.rs`/`logitech.rs` byte-for-byte (`git diff --no-index` empty).
- 22/25 provider files hash-match `v2.16.4`; the three differences are the
  intentional local files above.
- Remaining warnings are pre-existing dead-code/unused-item warnings plus the
  local sync `poll_all`/`assign_physical_ids` parity helpers; they are not
  build errors.