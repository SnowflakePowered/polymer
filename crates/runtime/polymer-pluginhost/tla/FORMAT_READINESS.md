# Historical model of JavaScript format discovery

The current plugin registry loads mod descriptors from TOML during registration. This model documents the earlier worker startup race.

[FormatReadiness.tla](FormatReadiness.tla) models two overlapping imports and two providers of the same format. Each provider starts once and either populates the export cache or fails. An import can invoke the elected identifier only after both outcomes are known. A failed provider is skipped. A completed empty result is valid when neither loaded.

The early-classification trace finishes an import while both providers are still queued. Checking the cache without awaiting outstanding loads can therefore discard a valid mod. Both imports may use the cached descriptor, but each gets at most one invocation.

Loader settlement and identification are weakly fair. The model abstracts a shared load generation, a fixed priority between providers and a successful identifier call. It covers neither hot reload nor a permanently hung worker.

## TLC results

The reference configuration explored 119 distinct states. Both imports finish under weak fairness, including when both providers fail.

| Configuration suffix | Expected violation |
| --- | --- |
| Early | `NoMisclassifyBeforeLoad` |
| Late | `CorrectProvider` |
| Duplicate | `IdentifyOncePerFormat` |

Run from the repository root. The first command should pass and the second should report the indicated violation.

```powershell
$spec = 'crates/runtime/polymer-pluginhost/tla/MCFormatReadiness.tla'
./scripts/tlc.ps1 -Spec $spec
./scripts/tlc.ps1 -Spec $spec -Config MCFormatReadinessEarly.cfg
```
