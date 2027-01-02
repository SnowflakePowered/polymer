# Overlay lookup and cache invalidation

[OverlayBinding.tla](OverlayBinding.tla) checks a fixed upper layer over all subsets of four lower names. One entry is replaced, one is hidden by a stub, one exists in the upper layer even without a lower tree, and one passes through. Lookup and enumeration are checked against the same visible set. A write through a leaked volume can mutate a hidden file.

A read captures the lower generation before lookup. A lower edit can invalidate the cache while that read is in flight. The late-fill trace shows that clearing existing entries alone allows the old result back into the cache. Recheck the generation at publication and retry stale lookups. Only a stable lower may be advertised as immutable.

The bound is two lower namespace edits and one outstanding cache fill. A cached snapshot represents the directory and its nodes together. Path normalization, OS callbacks, and individual open handle lifetimes are outside this model.

## TLC results

The reference configuration explored 1,344 distinct states. The HostCache configuration violates `CacheCoherentAtRest` after a host mutation. Shadow violates `ResolveSeesUnion` for a nested mount.

| Configuration suffix | Expected violation |
| --- | --- |
| Missing, Stub | `ResolveSeesUnion` |
| Volume | `NoHiddenLowerMutation` |
| Stale, LateFill | `CacheCoherentAtRest` |
| Immutable | `SafeOrigin` |

Run from the repository root. The first command should pass and the second should report the indicated violation.

```powershell
$spec = 'crates/filesystem/polymer-vfs/tla/MCOverlayBinding.tla'
./scripts/tlc.ps1 -Spec $spec
./scripts/tlc.ps1 -Spec $spec -Config MCOverlayBindingLateFill.cfg
```
