# Polymer on Android

A feasibility investigation for Android SBC handhelds, companion to [ARCHITECTURE.md](ARCHITECTURE.md)
and [LINUX.md](LINUX.md).

> **Status: investigation; no Polymer implementation changes.** Nothing here has been built or run
> on a device. **[verified]** means checked against the tree or upstream sources; **[reasoned]** is
> a hypothesis that still needs an experiment.

## Scope and decisions

* **Target:** Android SBC handhelds (Retroid, AYN, Anbernic, AYANEO class). Linux handheld
  firmwares (ROCKNIX, Knulli, muOS) are better served by the LINUX.md direction.
* **Distribution:** sideload only.
* **Guest model:** standalone Android emulators. In-process cores (libretro or emulators rebuilt as
  libraries) are out of scope. Running Linux aarch64 emulator builds as child processes
  (Winlator/Termux style) is infeasible: since targetSdk 29 an app may not execute downloaded
  binaries **[verified]**, and Android 12+ kills child processes beyond a device-wide limit of 32
  **[verified]**.
* **Goal:** keep Polymer's frame capture and recomposition contract — Polymer owns a fixed-size
  surface per guest screen, receives frames with ready/release synchronization, and composes them.
* **User friction:** no USB debugging, Shizuku, root or Developer Options. The only user step is the
  ordinary one-time "install unknown apps" grant used to install Polymer itself.

## The core problem

An unprivileged Android app cannot reach into another app. Polymer cannot inject into an installed
emulator, mount a filesystem for it, read its private data, or capture its frames. Since Android
10, an app may launch only **its own** activities onto a virtual display it created; another app's
activity additionally needs `android:allowEmbedded` **[verified: AOSP activity launch policy]**.

The recommended route avoids the app boundary entirely: **the emulator APK is plugin content, and
Polymer runs its code inside a Polymer-owned process.** The emulator is never installed.

## Options

| # | Mechanism | User privilege needed | Frame path | Copies | Per surface | Verdict |
| --- | --- | --- | --- | --- | --- | --- |
| **1** | **Host the emulator APK as a plugin** | None | Emulator renders into Polymer's `AImageReader` | 0 | Yes | **Recommended** |
| 2 | Repack and install the emulator APK with an injected `.so` | None, but developer verification applies to each repack | Same as 1 | 0 | Yes | Fallback for emulators that cannot be hosted |
| 3 | Polymer-owned virtual display hosting an installed emulator, scrcpy-style | Shell uid (wireless debugging / Shizuku) | System compositor draws into Polymer's `AImageReader` | 1 | One composite per display | Rejected: needs debugging |
| 4 | Zygisk/LSPosed surface substitution or GPU debug layers | Root | Same as 1 | 0 | Yes | Rejected: needs root |
| 5 | MediaProjection single-app capture + overlay | Per-session consent | Screen capture of a foreground emulator | 1–2 + latency | No | Rejected |

GPU debug layers only load into debuggable apps unless the device is rooted **[verified: Android
GLES layers guide]**. Option 3 additionally faces unconfirmed reports of Android 17 denying shell
launches onto other displays.

## Option 1: hosting emulator APKs

App hosting is the technique used by app-virtualization products (VirtualApp, Parallel Space,
DroidPlugin). Polymer's version is narrower: it only hosts the emulators its plugins validate, and
it relies on public APIs.

### Packaging and updates

* An emulator plugin's `bin/` carries an Android asset (the upstream APK) alongside `win-x64`.
  `emulator-updates` downloads, verifies and stages it into the plugin cache as it does today.
  The asset key becomes an Android identifier.
* Downloading the upstream APK on the user's device, rather than redistributing it, avoids
  redistributing emulator binaries. Emulators whose licenses forbid redistribution are still
  usable when downloaded from upstream by the user's device.
* Nothing is installed, signed or verified per emulator. Only the Polymer APK is subject to
  developer verification (see [Developer verification](#developer-verification)).
* Dynamically loaded APK/dex files must be marked read-only before loading when Polymer targets
  API 34+, or loading fails with `SecurityException` **[verified]**.

### Guest processes and components

* Polymer's manifest declares a small number of guest processes (`:guest0`, `:guest1`, …), each with
  stub activities in a few theme/launch-mode/orientation variants, plus stub services and providers.
* Polymer declares `android:appComponentFactory`. Its `instantiateClassLoader` returns, in guest
  processes, a ClassLoader over the plugin APK's dex with the plugin cache's native library
  directory on its search path. `instantiateActivity` / `instantiateService` /
  `instantiateReceiver` / `instantiateProvider` return the emulator's real classes for stub
  component names, and `instantiateApplication` returns the emulator's `Application` subclass in
  guest processes **[verified: API exists and is intended for class-loader changes; mapping
  reasoned]**.
* The component map comes from parsing the plugin APK's binary `AndroidManifest.xml` when the
  plugin loads, so emulator updates that rename classes need no Polymer change.
* `dlopen` of a downloaded `.so` from app data is still permitted; only executing downloaded
  binaries is blocked **[reasoned: Termux reports enforcement covers executables only]**. JNI libs
  loaded by plugin classes resolve through the plugin ClassLoader's search path.
* `NativeActivity`-based emulators (RetroArch-style) load their library by name through the same
  ClassLoader **[reasoned]**.

### Resources, themes and identity

These are the main compatibility risks.

* **Resource IDs.** Emulator code references its own `R` IDs in package `0x7f`, but a hosted
  activity's `Resources` come from Polymer's package. `ResourcesLoader` /
  `ResourcesProvider.loadFromApk` (API 30) can add the plugin APK's resources **[verified API]**,
  but two `0x7f` tables colliding is undocumented. Build Polymer with a non-default package ID
  (`aapt2 --package-id 0x7e --allow-reserved-package-id`) so the emulator's table is the only
  `0x7f` table in a guest process **[reasoned; first experiment]**.
* **Themes and manifest attributes.** Theme, orientation and `configChanges` come from the stub's
  declaration. The guest bootstrap applies the emulator's declared theme in
  `ActivityLifecycleCallbacks.onActivityPreCreated` (API 29) before `onCreate`, and adds the
  resource loader to the activity's `Resources` there. AppCompat activities crash without an
  AppCompat-derived theme.
* **Identity.** `getPackageName()`, `getFilesDir()`, `getExternalFilesDir()`, SharedPreferences and
  FileProvider authorities resolve to Polymer. Path-based state is remapped per guest by the VFS
  (below). Code that builds content URIs from the emulator's package name needs per-emulator
  handling in its plugin.
* **Permissions.** Guests run with Polymer's permissions. Polymer declares and requests the union
  the hosted emulators need (vibration, network, Bluetooth, microphone).

### Activity placement

The emulator activity is a Polymer stub activity, so Polymer may launch it onto a **private virtual
display it owns** with `ActivityOptions.setLaunchDisplayId` — the case the launch policy explicitly
allows **[verified]**. The activity stays resumed and keeps emulating while Polymer is in the
foreground on the physical display, and the guest process shares Polymer's uid and importance, so
it is not frozen **[reasoned]**.

### Graphics: substitute the native window

Every Android rendering path — GLES, Vulkan or CPU — ends at an `ANativeWindow`, the producer end of
a `BufferQueue`. No API-specific graphics hooks are needed:

* Polymer's guest library loads first in each guest process.
* Polymer creates one `AImageReader` per guest screen with GPU-sampled usage, sized by the plugin.
* The guest library PLT-hooks `ANativeWindow_fromSurface` (exported by `libandroid.so`) and returns
  Polymer's window in place of the emulator's `SurfaceView` window. For `NativeActivity` emulators,
  the stub hands Polymer's window to `onNativeWindowCreated`.
* The emulator's EGL or Vulkan swapchain renders straight into Polymer's buffers: **zero copies**.
* Ready synchronization is the buffer's acquire fence (`AImageReader_acquireNextImageAsync`),
  imported into Vulkan as a `SYNC_FD` semaphore. Release is `AImage_deleteAsync` with Polymer's
  release fence — the sync-fd model LINUX.md already anticipates.
* `polymer-consumer-vulkan` gains an Android backend importing buffers with
  `VK_ANDROID_external_memory_android_hardware_buffer`.
* The reader's size is fixed and the guest refuses `ANativeWindow_setBuffersGeometry` changes,
  preserving "Polymer owns the swapchain and refuses to resize it".
* Each `SurfaceView` maps to its own Polymer surface, so dual-screen output (Azahar, melonDS
  `Presentation` screens on devices like the AYN Thor) arrives as independent streams.

Fallback for emulators that render unusually: intercept Vulkan dispatch by hooking `dlsym` /
`vkGetInstanceProcAddr` and reuse the `polymer-hook-vulkan-layer` swapchain virtualization with
Android handle types; hook EGL for GLES.

### Input

* **Generic:** dispatch gamepad `KeyEvent`/`MotionEvent`s to the hosted activity's
  `dispatchKeyEvent` / `dispatchGenericMotionEvent` on its UI thread, and present a "Polymer Virtual
  Gamepad" through hooked `InputManager.getInputDeviceIds` / `InputDevice.getDevice` (an
  LSPlant-style in-process ART hook; no root). Rumble goes through the virtual device's vibrator.
* **Per emulator:** most Android emulators forward Java input to native through a JNI entry point
  (Dolphin and Azahar `NativeLibrary.onGamePadEvent`, PPSSPP `NativeApp`). Plugin hook scripts call
  these directly, matching the existing `hooks.scripts` pattern.
* `polymer-hook-script` uses QuickJS through `rquickjs`, which should build for Android. Its detour
  backend needs an Android arm64 implementation (inline hooks plus PLT hooks).
* Polymer's display holds input focus, so physical controls never reach the emulator directly.
  Polymer stays the sole input source.

### Filesystem

Polymer owns the guest process, so libc `open`/`openat`/`stat`/`opendir` interposition is the
Android filesystem host for `polymer-vfs`, alongside WinFsp and FSKit. Java file I/O reaches libc
through `libjavacore`/`libopenjdk`, so it is covered too. Direct syscalls bypass it; emulators
that use them need per-plugin handling **[reasoned]**. The VFS also gives each guest its own view
of Polymer's files and external-files directories, resolving the identity collisions above.

### Isolation

Hosted emulators run as Polymer's uid. They can read Polymer's own files directly — library
database, credentials and the per-platform key store. The VFS interposition is routing, not a
security boundary. This is a weaker trust model than the guest jail on Windows: hosted emulator
code is trusted as much as Polymer. `isolatedProcess` services have their own uid but cannot host
activities, so they do not help.

### Developer verification

Google is enforcing developer verification for sideloaded apps on certified Android devices:
select regions from 2026-09-30, worldwide from January 2027 per press coverage. Apps from
unverified developers need the "advanced flow" (a Developer Options toggle, a 24-hour wait and
warnings). Under hosting this applies only to the Polymer APK: registering Polymer as a verified
developer removes the step entirely. Emulator plugins are never installed and are not subject to
it. Play Protect may still warn about an app that loads downloaded code **[reasoned]**.

## Option 2: repack and install (fallback)

For an emulator that cannot be hosted, Polymer repacks its APK:

1. Add `lib/arm64-v8a/libpolymer_guest.so` (uncompressed, 16 KB aligned).
2. Add a `classesN.dex` with an exported `PolymerGuestService` that loads the library and exposes a
   binder channel. Polymer binds to it before launching, so the hook library is loaded before
   emulator code runs and the process inherits Polymer's importance **[reasoned]**.
3. Edit the manifest: declare the service, add `android:allowEmbedded="true"` to the game activity,
   and rename the package (e.g. `gg.polymer.guest.dolphin`) so it installs alongside the official
   app.
4. Re-sign (v2/v3) with `apksig`.

Graphics, input and configuration work as in option 1, but over the binder channel. Activity
placement relies on `allowEmbedded` letting an ordinary app launch the repack onto its own private
virtual display, which is **untested** (`ActivityManager.isActivityStartAllowedOnDisplay()` answers
it). Each repack is an install: the first needs user confirmation, updates may skip it with
`setRequireUserAction(USER_ACTION_NOT_REQUIRED)` when Polymer is installer of record (full
conditions unconfirmed), and each repack is subject to developer verification — either signed
on-device by an unverified key (advanced flow once) or repacked server-side and signed with
Polymer's verified key (redistribution of modified builds; GPL emulators only, with published
changes).

## What the rest of the tree needs

| Area | Android work |
| --- | --- |
| Plugin host | `deno_core`/V8 carry over, but the `v8` crate documents Android as a source build (`V8_FROM_SOURCE=1`); no confirmed prebuilt `aarch64-linux-android` archive **[verified docs]**. |
| Pure Rust crates | `turso`, `gix`, `tokio`, rustls/aws-lc, library, scraping, `polymer-config`, `polymer-consolestorage`, `polymer-vfs` core and the `polymer-input` hub should build **[reasoned]**. |
| Themes | Blitz/stylo needs no webview. Vello needs GPU compute, which varies on Mali; keep anyrender's CPU/hybrid backend as a fallback. |
| Compositor | New `polymer-composition-android` implementing the `Compositor` trait with wgpu-hal Vulkan + vello, using `ASurfaceControl` (API 29+) as the DirectComposition analogue. |
| Consumer | `polymer-renderer-vulkan` and `polymer-consumer-vulkan` are Windows-only today (`#![cfg(windows)]`, Win32 handle types) **[verified]**; they need Android handle and sync backends. |
| Filesystem | New libc-interposition `FilesystemHost` for `polymer-vfs`; `session.rs` currently falls back to `UnsupportedFilesystemHost` off Windows/macOS **[verified]**. |
| Platform | `polymer-runtime` selects a `GuestPlatform` only for Windows and macOS (`launch.rs`, `session.rs`) **[verified]**. Android needs a backend that loads the plugin APK into a guest process, launches the stub activity on Polymer's virtual display, and maps `Guest` exit/volume/terminate onto the guest process. |
| Launch contract | `GuestLaunchRequest` expects an executable inside the mandatory VFS mount; plugins hard-code `.exe`/`.app` command paths (e.g. `plugins/dolphin/dolphin.ts`) **[verified]**. Android launches an activity class from the plugin APK with extras. |
| Polymer resources | Build Polymer's APK with a non-`0x7f` resource package ID. |
| App shell | winit with android-activity/GameActivity plus JNI: SAF picker for `rfd`, clipboard for `arboard`, Android WebView for login, PackageInstaller for velopack updates. |
| Input HALs | SDL3 on Android wants to own its `SDLActivity`, conflicting with winit; a small `polymer-input-android` HAL on GameActivity input or Paddleboat fits better. |
| Bluetooth | No raw HCI for apps. BLE through btleplug's Android backend. The external-dongle EDR path might survive via `nusb::Device::from_fd` on a `UsbManager` fd **[verified API; untested]**. |
| Lifecycle | Surface loss on pause; a foreground service keeps Polymer and its guest processes alive during sessions. |
| Packaging | arm64 only, 16 KB page alignment, minimum API 30 (`ResourcesLoader`). |

## Handheld considerations

* **GPUs:** Adreno (AYN, Retroid) is friendlier than Mali (Unisoc-based Anbernic) for vello compute
  and Vulkan external-memory import.
* **Memory:** 4–12 GB RAM shared by Polymer, V8 workers per plugin call and a hosted emulator;
  measure.
* **Home role:** Polymer should register as a HOME launcher.
* **Built-in controls** appear as one standard gamepad `InputDevice`.
* **Dual screens:** per-surface capture preserves Polymer's one-swapchain-per-screen recomposition.

## Validation order

| Experiment | Evidence needed / decision unlocked |
| --- | --- |
| Hosting, thin Java layer | Host PPSSPP in `:guest0` through `AppComponentFactory`, with Polymer built at package ID `0x7e` and the plugin APK added via `ResourcesLoader`. Reaches its menu and boots a game. |
| Hosting, heavy Java layer | Host Dolphin: AppCompat theme via `onActivityPreCreated`, its `Application` singleton, resource lookups, settings persistence. Decides how much per-emulator work hosting costs. |
| Virtual display placement | Hosted stub activity launched onto a Polymer-owned private virtual display keeps emulating while Polymer is foreground. |
| Surface substitution | Guest library swapping `ANativeWindow_fromSurface`; Dolphin (Vulkan and GLES) and PPSSPP render into a Polymer `AImageReader` at full speed with correct fences. |
| VFS interposition | Emulator config, saves and game paths resolve through `polymer-vfs`; two hosted emulators do not collide in Polymer's data directories. |
| Input | Virtual gamepad visibility and mapping in Dolphin, Azahar and PPSSPP; rumble. |
| GPU matrix | Repeat surface substitution on one Adreno and one Mali device; measure consumer import and compositor cost. |
| Dual screen | An emulator using `Presentation` on a dual-screen device produces two independent surfaces. |
| Repack fallback | Only if an emulator cannot be hosted: `allowEmbedded` + package rename, `isActivityStartAllowedOnDisplay`, install/update without user action. |

## Sources

* [AOSP activity launch policy](https://source.android.com/docs/core/display/multi_display/activity-launch)
* [ActivityTaskSupervisor source](https://android.googlesource.com/platform/frameworks/base/+/master/services/core/java/com/android/server/wm/ActivityTaskSupervisor.java)
* [AppComponentFactory reference](https://developer.android.com/reference/android/app/AppComponentFactory)
* [ResourcesProvider reference](https://developer.android.com/reference/android/content/res/loader/ResourcesProvider)
* [Chromium: Life of an Android Resource (package IDs)](https://chromium.googlesource.com/chromium/src/+/main/build/android/docs/life_of_a_resource.md)
* [Android 14 summary (read-only dynamic code)](https://developer.android.com/about/versions/14/summary)
* [Dynamic code loading risks](https://developer.android.com/privacy-and-security/risks/dynamic-code-loading)
* [Android 10 behavior changes (W^X)](https://developer.android.com/about/versions/10/behavior-changes-10)
* [Termux issue on API 29 exec enforcement](https://github.com/termux/termux-app/issues/1072)
* [Phantom process killer](https://github.com/agnostic-apollo/Android-Docs/blob/master/en/docs/apps/processes/phantom-cached-and-empty-processes.md)
* [Android GLES layers guide](https://developer.android.com/ndk/guides/rootless-debug-gles)
* [scrcpy virtual display docs](https://sources.debian.org/src/scrcpy/3.3.4-1/doc/virtual_display.md)
* [xdesk issue: Android 17 shell launch denial](https://github.com/n2ray/xdesk/issues/35)
* [OEA PR: allowEmbedded launch route](https://github.com/Emmanuel001afk/OEA/pull/126)
* [PackageInstaller.SessionParams](https://developer.android.com/reference/android/content/pm/PackageInstaller.SessionParams)
* [Android Developers Blog: developer verification](https://android-developers.googleblog.com/2026/03/android-developer-verification-rolling-out-to-all-developers.html)
* [Android Authority: advanced flow rollout](https://www.androidauthority.com/google-android-advanced-flow-sideloading-rollout-begins-3700073/)
* [Digital Trends: worldwide rollout January 2027](https://www.digitaltrends.com/phones/google-to-make-sideloading-harder-android-developer-checks-january/)
* [v8 crate docs](https://docs.rs/crate/v8/150.4.0)
* [nusb `from_fd`](https://docs.rs/crate/nusb/0.2.3/source/src/device.rs)
