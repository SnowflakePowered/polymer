# Launch content and resume isolation

[ContentLaunch.tla](ContentLaunch.tla) uses the existing official selection and stack ordering operators. A launch pins update 2. Its source can disappear, DLC can change, two profiles can be selected and the two required steps can swap twice. A stale preparation retries. The running game must retain its original lease even as the catalog changes. Reordering back to the original chain permits resuming the same content across revision numbers.

Run `scripts/tlc.ps1 -Spec crates/runtime/polymer-library/tla/ContentLaunch.tla`. The reference run explored 3,160 states. Supply the corresponding config filename with `-Config` to reproduce the failures.

| Suffix | Fault | Violated invariant |
|---|---|---|
| Sorted | Treat ordered steps as a set | Compatible |
| Profile | Omit the profile from the resume identity | Compatible |
| Stale | Accept stale preparation | Fresh |
| Lease | Drop a live lease during an edit | Pinned |

The bound is one outstanding preparation, one running game and one suspended state. This checks snapshot selection and resume equivalence. Stack index publication and underlying file lifetime are checked in StackLaunch and ModStore separately.
