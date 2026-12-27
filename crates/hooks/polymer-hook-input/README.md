# Android script input

Android plugins keep native input bindings in `hooks/android/input.toml` and
the hook implementation in `hooks/android/android.ts`. These definitions are
independent of configuration serialization; existing `config/input.toml` files
continue to describe emulator configuration.

Import the TOML in the plugin module and attach it to the script registration:

```ts
import { android } from "pkg:hooks/android/android.ts";
import input from "pkg:hooks/android/input.toml";

// Inside the launch result's hooks:
scripts: [{ script: android, channel, input }]
```

The channel is optional. Registration collects all properties except `script`
and `channel` into a JSON-compatible object and passes it as the third argument.
Hooks destructure these keyword arguments by name. TOML imports are already
JavaScript objects; registration does not interpret their contents. The hook
passes its input definition directly to `Hook.input`:

```ts
export function android(hook: HookApi, channel: HookChannel | undefined, { input }: { input: HookInputDefinition }) {
    hook.input!((event) => {
        if (event.kind === "control") deliver(event);
    }, input);
}
```

The Rust input bridge validates and compiles the object when subscribing.

## Binding definitions

`mapping` names controls on Polymer's standard pad, after controller remapping.
Each child table is a hook-defined output group. Multiple groups can consume the
same control, for example an analog trigger and its digital click:

```toml
[mapping.button]
"button.a" = 14

[mapping.axis]
"analog.stick.left.x+" = { id = 0, signed = true }
"analog.stick.left.y+" = { id = 1, signed = true, scale = -1 }
"trigger.left" = 12

[mapping.click]
"trigger.left" = { id = 10, threshold = 1.0 }

[mapping.stick]
"analog.stick.right.x+" = { id = 713, component = "x", signed = true }
"analog.stick.right.y+" = { id = 713, component = "y", signed = true }
```

Integer targets are shorthand for `{ id = ... }`. IDs are signed 32-bit native
identifiers; `component` is an optional string distinguishing components of one
native control. Group names have no built-in behavior.

Buttons produce zero or one. Stick X/Y report axes run right/down positive,
matching the existing Android input stream; pointer X/Y run right/up positive.
Triggers run from zero to one. A signed axis retains its negative half;
otherwise the named direction is clamped to zero when pointing the other way.
Use both `x-` and `x+` with different destinations for native half-axis APIs.

`threshold` produces a digital value when the value exceeds the supplied
zero-to-one threshold. A threshold of one means full travel, inclusively.
`scale` accepts one or minus one and applies after thresholding. Native integer
scaling and packing remain in the hook.

`layouts` supplies overrides for a controller layout. Its keys name that
console's logical controls and are resolved through the shared controller
projection. An override replaces the default binding for the same projected
source and output group; other defaults remain active:

```toml
[layouts.N64_CONTROLLER.axis]
"button.z" = 6
```

The active layout comes from each player's input topology. Definitions can
contain only `layouts` when the native API varies by emulated controller.
Unknown layouts, unsupported sources, and invalid transforms are rejected when
the hook subscribes.

## Delivery

A registered mapping replaces controller button/axis events with:

```ts
{
    kind: "control",
    player: 0,
    group: "stick",
    id: 713,
    component: "x",
    value: 0.75,
    down: true,
}
```

`component` is omitted when unspecified. `down` means `value > 0`; signed axes
should use `value`. Touch, pointer, keyboard hotkey events, and the separate
sensor API retain their existing delivery paths. Scripts without an input
definition retain Android keycode/axis events.

The mapper combines contributions to each destination and clamps the sum to
minus one through one. It emits changed values, sending releases before new
presses. Layout changes release the previous layout's outputs before applying
the new layout; disconnected or removed players release their outputs too.
State is independent for each subscription and player.

Hooks retain responsibility for native calls, readiness, controller indices,
paired-stick state, bitfields, and touch-coordinate conversion.
