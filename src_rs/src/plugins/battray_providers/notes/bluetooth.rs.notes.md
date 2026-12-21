# bluetooth.rs — local difference notes

- File: `src_rs/src/plugins/battray_providers/bluetooth.rs`
- Upstream: Battray `v2.16.4` (`131aa88`), `src/providers/bluetooth.rs`
  (clean blob `7124529`)
- Local: commit `6c152f5` ("Sync battray providers to v2.16.4")
- Diff: 3 insertions, 1 deletion (4 changed lines)
- Patch: `patches/battray/0001-bluetooth-connected-only.patch`
- Diff snapshot: `notes/bluetooth.rs.diff` (identical to the patch)

## Dev notes

Upstream filters a Bluetooth entry only when it is neither connected nor
explicitly disconnected:

```rust
if !g.connected && !g.explicitly_disconnected {
    continue;
}
```

The local patch tightens this to a connected-only filter:

```rust
// Only include Bluetooth devices that are presently connected. A device that was
// paired or disconnected earlier has no place in the list.
if !g.connected {
    continue;
}
```

Effect: paired or explicitly disconnected devices that are not currently
connected are no longer emitted. The `explicitly_disconnected` exemption is
removed, so the function's contract becomes "presently connected only".

Why: PyroDock's battery view should not show paired-but-off Bluetooth
peripherals as live cards. Previously such devices could survive into the list
when the state machine marked them explicitly disconnected, producing entries
that do not correspond to an active radio connection. This is a UI/aggregation
policy choice, not a protocol fix.

Implementation: one condition plus a comment. No API, type, or dependency
changes. The function is still called from the local `DevicePoller` in both
`poll_all` and `poll_all_async` with an empty blocked set; `paused_hid` remains
a separate no-op placeholder.

## Diff

```diff
diff --git a/src_rs/src/plugins/battray_providers/bluetooth.rs b/src_rs/src/plugins/battray_providers/bluetooth.rs
index 7124529..e31aef7 100644
--- a/src_rs/src/plugins/battray_providers/bluetooth.rs
+++ b/src_rs/src/plugins/battray_providers/bluetooth.rs
@@ -611,7 +611,9 @@ pub fn poll_bluetooth(blocked: &std::collections::HashSet<&str>) -> Vec<DeviceBa
             g.connected = true;
         }
 
-        if !g.connected && !g.explicitly_disconnected {
+        // Only include Bluetooth devices that are presently connected. A device that was
+        // paired or disconnected earlier has no place in the list.
+        if !g.connected {
             continue;
         }
```

## Reasons and risk

- Reason: hide paired/disconnected Bluetooth devices from the live battery list.
- Risk: a connected device that has not reported yet may appear with an unknown
  or `None` battery. That is intended — it is connected. If PyroDock later wants
  paired-but-off devices visible, this condition must be extended rather than
  reverted wholesale.
- The change is small and localized, but it is still a behavior change. Re-apply
  it after any upstream `bluetooth.rs` update and re-run the Bluetooth tests.

## Verification

- The patch applies cleanly to a clean `v2.16.4` `bluetooth.rs` (blob `7124529`).
- Applying `0001` to a clean copy reproduces the local file byte-for-byte
  (`git diff --no-index` produced no output).
- `cargo check --locked`, `cargo build --locked`, and `cargo test --locked` pass;
  135/135 tests pass.
- There is no dedicated test for the connected-only filter. Existing Bluetooth
  classification tests still pass, but if this behavior is suspected of
  regressing, add a focused test with a fake connected/disconnected state.

## Re-sync

Copy the clean upstream `bluetooth.rs` over the local file, then apply
`0001` from the PyroDock root:

```powershell
Copy-Item C:\Temp\battray-new\src\providers\bluetooth.rs `
  P:\C_coding\Python\PyroDock\src_rs\src\plugins\battray_providers\bluetooth.rs -Force
git -C P:\C_coding\Python\PyroDock apply patches/battray/0001-bluetooth-connected-only.patch
```

Verify the result still matches the local file hash/behavior before committing.