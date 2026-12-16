# Mounted titles with mod layers

[MountedTitles.tla](MountedTitles.tla) retains the title selection and catalog checks. For every session, first-claim routing checks representative keys, saves, replacements, original files and a writable path. The test external layer deliberately competes for every path when visible. Key and save owners must win. The mod takes the replacement and must never claim writable paths. The unchanged title view supplies the lower content.

The existing bound allows three environment changes and three storage operations. Exhausting both budgets with no launchable and no pending work is a terminal state. An explicit stuttering step handles only that case. The layer checks abstract path classes and do not execute platform-specific claim implementations.

## TLC results

The separate-path configuration explored 15,810 distinct states and the PS3 configuration explored 17,113. Both passed. The PS3 update counterexample remains an existing limitation for externally mounted bases.

| Configuration suffix | Expected violation |
| --- | --- |
| BelowExternal | `BelowExternal` |
| ExternalFirst | `ExternalFirst` |
| WritableClaim | `WritableClaim` |
| ComposeOnly, ReconcileOnly | `NoDuplicateLaunchable` |
| Ps3Updates | `UpdatesInstallable` |

Run from the repository root. The first command should pass and the second should report the indicated violation.

```powershell
$spec = 'crates/filesystem/polymer-consolestorage/tla/MCMountedTitles.tla'
./scripts/tlc.ps1 -Spec $spec
./scripts/tlc.ps1 -Spec $spec -Config MCMountedTitlesBelowExternal.cfg
```
