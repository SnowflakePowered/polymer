# Stack revisions during launch

[StackLaunch.tla](StackLaunch.tla) checks a fixed required step and two optional bindings that compete for one file. The order flips twice, so identical content can recur at different revisions. A builder captures one revision, an edit can race publication, and a launch can overlap either. Running launches retain their original snapshot.

Only publish a completed build if its revision still matches. A launch with a stale snapshot or missing index retries from preparation. Reject unsupported required steps even when all optional bindings work. The model checks safety for one outstanding builder and one launch. It does not ensure eventual launch during continual edits or check the texture key grammar.

## TLC results

The reference configuration explored 50 distinct states.

| Configuration suffix | Expected violation |
| --- | --- |
| StaleIndex | `LaunchSeesOneStackRevision` |
| NoBump, Relabel | `IndexMatchesStack` |
| DropStep | `AllRequiredStepsApplied` |

Run from the repository root. The first command should pass and the second should report the indicated violation.

```powershell
$spec = 'crates/runtime/polymer-library/tla/MCStackLaunch.tla'
./scripts/tlc.ps1 -Spec $spec
./scripts/tlc.ps1 -Spec $spec -Config MCStackLaunchRelabel.cfg
```
