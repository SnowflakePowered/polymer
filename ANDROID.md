# Polymer on Android

An architecture design for Android SBC handhelds, companion to [ARCHITECTURE.md](ARCHITECTURE.md) and
[LINUX.md](LINUX.md). It maps each part of ARCHITECTURE.md onto Android.

> **Status: implemented for PPSSPP, Dolphin, DuckStation and Azahar, with parts still designs.** The app
> in [`android/`](android) runs `polymer-gui` on the Rust tree: the shell, the plugin host, the VFS
> server and the compositor run in the main process, and each hosted emulator runs in a guest slot
> process with `libpolymer_guest.so`, whose hooks route its files through the VFS (see
> [Experiment results](#experiment-results)). Setup objects reach the guest through its boot record and
> content-provider calls; there is no `GuestService` binder, and input reaches emulators through plugin
> hook scripts rather than an `IInputManager` proxy. **[verified]** means checked against the tree or
> upstream sources; **[device]** means observed on hardware; **[reasoned]** is a design or hypothesis
> that still needs an experiment.

## Scope and decisions

* **Target:** Android SBC handhelds (Retroid, AYN, Anbernic, AYANEO class). Linux handheld firmwares
  (ROCKNIX, Knulli, muOS) are better served by the LINUX.md direction.
* **Distribution:** sideload only.
* **Guest model:** standalone Android emulators, **hosted**. Polymer runs the upstream emulator APK's
  code inside a Polymer-owned process. The emulator is never installed. In-process cores (libretro, or
  emulators rebuilt as libraries) are out of scope. Linux binaries as child processes are infeasible:
  since targetSdk 29 an app may not execute downloaded binaries **[verified]**, and Android 12+ kills
  child processes beyond a device-wide limit of 32 **[verified]**.
* **Contract kept:** Polymer owns a fixed-size surface per guest screen, receives frames with
  ready/release synchronization and composes them. It is the sole input source. The guest sees only
  the filesystem its plugin declares.
* **User friction:** no USB debugging, Shizuku, root or Developer Options. The only user steps are the
  one-time "install unknown apps" grant for Polymer itself and the system folder picker for ROM
  folders.

### Why hosting

An unprivileged app cannot reach into another app. It cannot inject into an installed emulator,
mount a filesystem for it, read its private data or capture its frames. Nor can it place another app's
activity on a virtual display: an untrusted display admits only `allowEmbedded` activities, and only
from a caller holding the signature permission `ACTIVITY_EMBEDDING` or already present on that display
**[verified: AOSP 10–15; device]**. Hosting removes the app boundary: the emulator's code runs in a Polymer process, as Polymer.

| Rejected alternative | Why |
| --- | --- |
| Shell-uid virtual display hosting an installed emulator (scrcpy-style) | Needs wireless debugging or Shizuku; one composite per display; reports of Android 17 denying shell launches onto other displays |
| Zygisk/LSPosed surface substitution, GPU debug layers | Root; layers load only into debuggable apps |
| MediaProjection capture + overlay | Per-session consent, copies and latency, no per-screen surfaces |
| Kernel filesystem (FUSE) for the VFS | `/dev/fuse` is `root:root 0600` (`fuse_device`) and the app has no capabilities **[device]**. The `polymer-vfs-fuse` backend cannot mount on Android |

Repacking and installing an emulator remains a fallback for an emulator that cannot be hosted (see
[Repack fallback](#repack-fallback)).

## Overview

```
 physical display 0: library task              physical display 0: session task
┌───────────────────────────────────────┐       ┌──────────────────────────────────┐
│ gg.polymer.frontend (main process)    │       │ gg.polymer.frontend:guestN       │
│  shell activity (winit/GameActivity)  │       │  stub activity → emulator class  │
│  session UI (SurfaceControlViewHost) ─┼──────►│   embeds main's SurfacePackage   │
│  polymer-runtime, plugin host (V8)    │ binder│  guest runtime (Java)            │
│  compositor (ASurfaceControl, wgpu)   │◄─────►│  libpolymer_guest.so             │
│  input hub + Android HAL              │ unix  │   VFS client, window substitution│
│  VFS server, consolestorage, library  │ socket│   input listener, audio, scripts │
│  foreground service                   │       │  emulator dex + native libraries │
└───────────────────────────────────────┘       └──────────────────────────────────┘
        ▲ AImageReader consumers  ◄──── BufferQueue ────  emulator EGL/Vulkan producer
```

Two kinds of process share Polymer's uid:

* **The main process** runs everything that runs in `polymer-gui` today. It owns the window on the
  physical display, the compositor, the input hub, the plugin host, the library, `consolestorage` and
  the VFS server.
* **Guest processes** `:guest0`…`:guestN` each run exactly one emulator session. The process is
  started for the session and killed when it ends: an emulator's statics, JNI singletons and class
  loader cannot be unloaded. A guest process contains the emulator, the Java guest runtime, and
  `libpolymer_guest.so`, the Android counterpart of the injected hook libraries.

The `GuestPlatform` / `Guest` contract in `polymer-platform` stays. Android adds a
`polymer-platform-android` backend.

## Guest runtime

### Boot record and launch sequence

A guest process must know its emulator before any of its code runs:
`AppComponentFactory.instantiateClassLoader` is the first hook and receives no intent. The main
process therefore writes a **boot record** for the slot before starting it. The prototype's
`files/guests/guestN.json`, written atomically, is the seed of it. The record holds:

* the plugin package source: the staged APK and its native-library path, or an installed package;
* the emulator `Application` class;
* the session id, the VFS endpoint and its socket, the host's IPC directory and the hello socket;
* the graphics hook class and the hook scripts directory.

The sequence for `GuestPlatform::launch`:

1. Bind the session's hello socket and write the hook scripts.
2. Kill any process still holding the slot, and write the boot record.
3. Start the stub activity in its own task with the plugin's intent
   ([Launch contract](#launch-contract)). Starting it starts the process, which runs:
   * `instantiateClassLoader`: return the emulator's class loader **[device: class loader]**.
   * `instantiateApplication`: return the emulator's `Application` **[device]**.
   * `GuestInstrumentation.callApplicationOnCreate`: load `libpolymer_guest.so`, install the VFS
     hooks, join the host (its IPC directory and hello socket), adopt identity
     and resources, and start the hook scripts before the emulator's `onCreate` **[device]**.
4. Accept the guest's hello. Once created, the activity embeds Polymer's session UI
   ([Activity placement](#activity-placement)), and the guest asks `OverlayProvider` for the windows of
   its screens as it renders to them.

`Guest` maps onto the process: `id` is the guest pid, which the host reads with `SO_PEERCRED` when
`libpolymer_guest.so` connects to the session's hello socket; `subscribe_exit` polls a pidfd of the
process and reads its `ApplicationExitInfo`; and `terminate_tree_and_wait` sends `SIGKILL` through the
pidfd and waits for the exit. Guest exit ends the session as process exit does on desktop.

### Components

Polymer's manifest declares a fixed number of slots. Each slot declares:

* stub activities for the four launch modes (more variants only if an emulator needs a fixed
  orientation), each with `process=":guestN"`, `taskAffinity=":guestN"`, every `configChanges` flag
  and a fullscreen stub theme **[device]**;
* `gg.polymer.frontend.vfs.guestN`, Polymer's VFS content provider for the slot ([Content URIs](#content-uris)).

The `AppComponentFactory` maps stub names to the emulator's classes. `instantiateActivity` uses an
intent extra **[device]**. Emulator services and receivers that a plugin needs map onto stub
services and receivers the same way **[reasoned]**.

### Framework shims

The guest runtime adjusts the framework only where an emulator observes that it is not its own app.
It uses two mechanisms, both in-process and without native ART hooks:

* **`Instrumentation` replacement** (`ActivityThread.mInstrumentation`). It reroutes the emulator's
  own `startActivity` calls to stubs and adopts identity before `Application.onCreate` **[device:
  Dolphin settings and emulation activities]**.
* **Binder proxies.** These are `java.lang.reflect.Proxy` objects over framework service interfaces,
  installed in the guest's service caches:
  * `IPackageManager`: answers `getActivityInfo`/`getPackageInfo` for stubs and for Polymer's own
    package with the emulator's declared info. That fixes AppCompat's `configChanges` lookup and
    emulators that read their own version or metadata **[reasoned]**.
  * `IInputManager`: publishes the virtual gamepads ([Input IPC](#input-ipc)) **[reasoned]**.
  * `IActivityManager`: routes `getContentProvider` for the emulator's own authorities (androidx
    `FileProvider`, `InitializationProvider`) to instances created in-process, since their
    authorities cannot be declared without colliding with an installed copy of the emulator
    **[reasoned]**.

Each shim is added when a hosted emulator needs it, not up front. Both mechanisms use non-SDK members;
Android 13 allows them as "unsupported, reflection" **[device]**. Each Android release needs a check.

### Resources and identity

* Polymer is built at resource package ID `0x7e`, so the emulator's table is the only `0x7f` table in
  a guest process **[device]**.
* A `ResourcesLoader` over the emulator APK is added to the application's and every activity's
  `Resources`, and the emulator's theme is applied in `onActivityPreCreated` **[device]**.
* `ApplicationInfo.sourceDir`, `splitSourceDirs` and `nativeLibraryDir` are rewritten to the emulator's
  files **[device]**.
* AppCompat builds a `Theme.AppCompat.Empty` wrapper before `onActivityPreCreated`, so that one lookup
  misses **[device]**. A fix is to give the activity's base context the loader in
  `Instrumentation.newActivity`, before `Activity.attach` **[reasoned]**.
* `getPackageName()` stays `gg.polymer.frontend`. Directory identity is resolved by the VFS
  ([Identity directories](#identity-directories)). Per-guest directories are named after the
  emulator's package **[device]**.

### Native hooks

`libpolymer_guest.so` is loaded before any emulator library. It patches imports in the PLT/GOT of
every library loaded into the guest, except the linker, libc and ART. It intercepts
`android_dlopen_ext`/`dlopen` so that libraries loaded later are patched as they load
(bytehook-style) **[reasoned]**. These are the import-table hooks `polymer-hook` already uses on
Windows, applied to ELF.

| Hook | Imports | Purpose |
| --- | --- | --- |
| VFS client | libc path calls, in the emulator's libraries and in `libjavacore`/`libopenjdk` (Java file I/O) | [Filesystem](#filesystem) |
| Window substitution | `ANativeWindow_fromSurface`, `ANativeWindow_setBuffersGeometry`, `android_view_Surface_getNativeWindow` in the framework | [Graphics IPC](#graphics-ipc) |
| Audio | AAudio and OpenSL ES stream creation | Volume and mute for `Guest::set_volume`/`set_muted` |
| Input listeners | SDL, when an emulator bundles it | [Input IPC](#input-ipc) |
| Scripts | — | `polymer-hook-script` (QuickJS) |

Java's file I/O reaches libc through `libjavacore`/`libopenjdk` imports, so hooking those covers
`java.io`, `java.nio` and SharedPreferences **[reasoned]**. Direct `svc` syscalls bypass all of this;
emulators that use them need per-plugin handling.

`polymer-hook-script` needs an arm64 inline-detour backend for its `Hook` API. On Android it also
gains a JNI bridge: most emulator actions (pause, save state, disc change, Dolphin's Wii Remote
sources) are static Java or JNI methods, such as Dolphin's `NativeLibrary`. Calling them directly
replaces UI automation, which Android does not have.

## Activity placement

**A private virtual display is not available.** Starting the stub on a virtual display created by the
main process, with `ActivityOptions.setLaunchDisplayId`, is denied with
`SecurityException: Permission Denial … with launchDisplayId=N`, even for an activity of Polymer's own
uid marked `android:allowEmbedded="true"`, and even when sent as Polymer's own `PendingIntent`
**[device]**. `ActivityTaskSupervisor.isCallerAllowedToLaunchOnDisplay` checks untrusted displays
before ownership: the activity must be `allowEmbedded`, **and** the caller must hold
`ACTIVITY_EMBEDDING` (signature|privileged) or already have an activity on that display. The owner
check that follows is never reached, and no ordinary app can be first onto the display. A trusted
display needs `ADD_TRUSTED_DISPLAY` (signature). The rule is the same in Android 10, 12, 13, 14 and 15
**[verified: AOSP]**.

The stub therefore runs on display 0 in its own task, and **the session window is the guest's**.
Polymer's UI for the session (theme, compositor output, overlays) is embedded into that window from
the main process with `SurfaceControlViewHost`: the guest adds a full-window `SurfaceView` and sends
its `getHostToken()` to the main process, which returns a `SurfacePackage` for
`setChildSurfacePackage` **[device]**. Embedded windows are the public cross-process API for this
and need no permission; the `SurfaceControlViewHost` constructor without a host token is refused with
`Requires INTERNAL_SYSTEM_WINDOW permission` **[device]**.

* **Size and density** follow display 0. The emulator lays out its `SurfaceView` beneath Polymer's,
  at the size Polymer will refuse to change.
* **The emulator's own UI** (menus, dialogs, on-screen controls) draws in the same window under
  Polymer's surface. Showing it means lowering or hiding Polymer's `SurfaceView`, not copying a
  display composite.
* **Lifecycle.** The guest task is the foreground task while a session is shown, so its activity is
  resumed. Returning to Polymer's library moves Polymer's task to the front and stops the guest
  activity. An emulator must survive that: Dolphin crashes in its own `onSaveInstanceState`
  (`NativeLibrary.SaveStateAs`, null dereference) when stopped seconds after start **[device]**.
  Polymer pauses emulation itself through the plugin's
  `onPauseResume`. It does not rely on the emulator's lifecycle: Dolphin's `onPause` blocks the main
  thread until its core acknowledges, which ANRs when the guest has hung **[device]**.
* **Focus.** Physical controls go to the focused window, which is now the guest's. Polymer takes
  them back in one of two ways:
  * **Embedded focus (preferred).** The guest calls `requestFocus()` on the `SurfaceView` that holds
    Polymer's `SurfacePackage`, which hands key focus to the main process's embedded window. The
    request must be repeated each time the stub's window gains window focus (an
    `OnWindowFocusChangeListener` that clears and requests focus), and once the transaction that
    attaches the package has committed: before then the embedded window does not exist to the input
    system, which drops the request ("reason: NO_WINDOW") **[device]**. The system also ignores an
    embedded focus request made while the host window is not yet focused ("focusedToken … is not focused")
    **[device]**. Like any `ViewRootImpl`, the embedded window drops the first navigation key that
    takes it out of touch mode, so the first DPAD press after a touch is lost **[device]**. The
    production input HAL must avoid this, either with `FLAG_KEEP_TOUCH_MODE` semantics or by reading
    the input channel without view dispatch. Keys and
    joystick-source motion then reach the input hub directly, as on desktop **[device]**.
  * **Forwarding (fallback).** The guest wraps the activity's `Window.Callback`, takes key and
    generic-motion events before the emulator and sends them to the hub.

  Either way the emulator sees only Polymer's virtual pads. They are delivered by calling the
  emulator's own input entry points from the hook script (Dolphin's
  `ControllerInterface.dispatchKeyEvent`/`dispatchGenericMotionEvent`, PPSSPP's `NativeApp`), or
  else by dispatching into the activity on its UI thread. `injectInputEvent` would go to the focused
  window. Touches inside the embedded surface go to the main process directly. Neither emulator uses
  SDL on Android.

## Graphics IPC

Android's own cross-process frame transport is `BufferQueue`, and an `AImageReader` is its consumer
end. Polymer needs no producer crate: it hands the emulator the producer end of a queue it consumes.

### Surfaces

* For each guest screen, the main process creates
  `AImageReader_newWithUsage(width, height, AIMAGE_FORMAT_PRIVATE, GPU_SAMPLED_IMAGE |
  GPU_COLOR_OUTPUT | COMPOSER_OVERLAY, maxImages)`. The format must be `PRIVATE`: the producer
  chooses its own format, and a reader created for a fixed format rejects every buffer of any other.
  Dolphin's GLES config produces `RGBX_8888`, which an `RGBA_8888` reader refuses **[device]**.
* It converts the reader's window to a `Surface` (`ANativeWindow_toSurface`) and sends it to the guest
  over binder. `Surface` is `Parcelable`, which is how camera and media pipelines hand producers to
  other processes **[verified API]**.
* In the guest, the hooked `ANativeWindow_fromSurface` sees the emulator's `SurfaceView` surface. It
  returns `ANativeWindow_fromSurface(env, polymerSurface)` in its place **[device]**. The hook rewrites
  the `JUMP_SLOT`/`GLOB_DAT` entries of the emulator's own libraries, found with `dl_iterate_phdr`
  under the plugin's canonical library path (the loader reports `/data/data/…`, not
  `/data/user/0/…`). Dolphin's `libmain.so` and PPSSPP's `libppsspp_jni.so` import both functions
  directly and are loaded by `onActivityPostCreated`, before the emulator's surface exists. Order or the plugin's hook
  script decides which emulator surface is which Polymer screen. Each `SurfaceView`, including a
  `Presentation` on a second screen, maps to its own reader.
* `ANativeWindow_setBuffersGeometry` changes are refused, preserving "Polymer owns the swapchain and
  refuses to resize it". The reader's size is also the size that **Input IPC** uses for pointer
  mapping.
* The emulator's EGL or Vulkan swapchain (`eglCreateWindowSurface`, `vkCreateAndroidSurfaceKHR`)
  renders straight into Polymer's buffers. That means zero copies for GLES as well; the desktop GL
  exception does not apply.
* `NativeActivity` and Java EGL (`GLSurfaceView`) emulators get their window from framework code, not
  their own library. The guest hooks `android_view_Surface_getNativeWindow`, through which the
  framework converts every `Surface` **[device: Snes9x EX+]**.

### Synchronization

ARCHITECTURE.md's ready and release timelines become per-buffer sync fences:

* **Ready:** the producer's `queueBuffer` fence, received with `AImageReader_acquireNextImageAsync`.
* **Release:** the fence passed to `AImage_deleteAsync` once the consumer has finished reading.

This is the binary sync-fd model LINUX.md already anticipates for Mesa. A slow consumer back-pressures
the producer through `maxImages`, as the release timeline does today. How emulators pace against an
`AImageReader` (vsync versus queue depth) needs measuring **[reasoned; experiment]**.

### Consumption and composition

`polymer-composition-android` implements `Compositor` on the main window with `ASurfaceControl`
(API 29), Android's DirectComposition analogue. Each guest surface is presented in one of two modes:

* **Direct.** The image's `AHardwareBuffer` (`AImage_getHardwareBuffer`) and its acquire fence go to a
  child `ASurfaceControl` with `ASurfaceTransaction_setBuffer`. Placement uses `setGeometry`. The
  hardware composer can scan it out as an overlay, so the game frame is never copied by the GPU. The
  release fence from the transaction's completion callback goes to `AImage_deleteAsync`.
* **Composed.** When a theme applies shaders, `polymer-consumer-vulkan` imports the buffer with
  `VK_ANDROID_external_memory_android_hardware_buffer`, the fences as `SYNC_FD` semaphores, and
  composes with wgpu/vello. Imports are cached per buffer (`AHardwareBuffer_getId`, API 31), because a
  reader recycles a fixed set.

Theme UI renders into its own surface control layered with the guest layers. `consumer_preference`
selects the mode per surface.

## Input IPC

### HALs in the main process

* `polymer-input-android` reads the shell window's input (GameActivity's input buffer) and enumerates
  `InputDevice`s. Built-in handheld controls appear as one standard gamepad. Rumble, lights and
  motion come from `InputDevice`'s vibrator, light and sensor managers where the device exposes them.
  SDL3 is not used on Android: it wants to own its `SDLActivity`, which conflicts with winit.
* `polymer-input-bluetooth`:
  * BLE devices (Joy-Con 2, the NSO GameCube controller) through the system stack (btleplug's
    Android backend).
  * Apps cannot open classic L2CAP HID channels, so the EDR path (Wii Remotes, DualShock 3) keeps
    ARCHITECTURE.md's external-dongle model. `UsbManager` grants the dongle (one dialog, rememberable),
    and `polymer-bluetooth` drives it through `nusb::Device::from_fd` **[verified API; untested]**.

### Listener in the guest

The low-latency ring buffer is an `ASharedMemory` region whose fd is passed at bind. The topology,
feedback and raw HID streams use the control socket, as the transport does today. The guest listener
turns ring state into Android input events for the "Polymer Virtual Gamepad":

* **Device.** The `IInputManager` proxy adds the virtual gamepads to `getInputDeviceIds` and
  `getInputDevice`, with a vendor/product of a pad the emulator already auto-maps. It answers their
  vibrator calls by sending rumble feedback to the hub **[reasoned]**.
* **Delivery.** Events are injected with `InputManager.injectInputEvent`, targeting the guest's window
  on display 0, which has focus while the session is shown. Injection into windows of the caller's own uid needs no permission
  (the mechanism behind `Instrumentation.sendKeySync`). Injected events take the full input pipeline,
  including `NativeActivity` queues **[reasoned; experiment]**. If injection proves slow, events are
  dispatched to the stub's decor view on its UI thread instead. That path misses native input queues.
* **Native listeners.** An emulator that reads input through a bundled SDL gets the existing SDL
  listener hook, patched through the PLT.
* **Touch.** The compositor maps touches on a guest surface, such as a DS or 3DS bottom screen, into
  virtual-display coordinates and injects them as `MotionEvent`s. Emulators' on-screen controls are
  turned off in their configuration.

Plugin input mappings name Android keycodes and axes, the emulator-native pad vocabulary on Android.

## Filesystem

### Constraint

No mounting is available to an app. FUSE needs `/dev/fuse` and `CAP_SYS_ADMIN` **[device]**. The
system's appfuse exposes only single files, through `StorageManager.openProxyFileDescriptor`
**[verified API]**. The guest's file access is intercepted in-process instead, which is possible
because Polymer owns the guest process.

### Server and client

The VFS **server** runs in the main process. It is the macOS FSKit server: a path-based
request/response protocol (`Stat`, `List`, `Open`, `Create`, `Remove`, `Rename`, `SetAttributes`, …)
over `PreparedFilesystem`, whose `Open` answers `Direct` with the binding's host fd when
`OpenFile::host_file` has one **[verified tree]**. Its server and wire move from
`polymer-vfs-fskit` into a shared crate with two transports: XPC on macOS, and on Android the
`polymer-ipc` Unix socket transport, which passes fds with `SCM_RIGHTS`. The Linux FUSE backend maps the same
`polymer-vfs` operations onto kernel requests, so all three hosts share one operation layer.

The **client** is the VFS hook in `libpolymer_guest.so`. On Android, `FilesystemEndpoint` projects to
`/data/user/0/gg.polymer.frontend/vfs/<nonce>`, an empty real directory. The client intercepts:

* path calls under the endpoint: `open`/`openat`/`__open_2`/`creat`, `fopen`/`freopen`, the `stat`
  family including `statx`, `access`/`faccessat`, `mkdir(at)`, `unlink(at)`, `rmdir`, `rename(at)`,
  `truncate`, `readlink(at)`, `realpath`, `utimensat`, `chdir`/`getcwd`;
* directory streams: `opendir`/`fdopendir`/`readdir`/`rewinddir`/`closedir`/`scandir`, synthesized from
  `List` replies;
* `*at` calls whose dirfd is a VFS directory. VFS directories are returned as tracked placeholder fds
  (an `O_PATH` fd on the endpoint), because a real host directory fd would let `openat` bypass the
  bindings beneath it.

Every `open` returns a **real fd**, so reads, writes, `mmap` and `fstat` never cross the process
boundary:

* **Host-backed bindings** (ROMs, disc images, plugin caches, scratch trees): the server's `Direct`
  reply carries the host file's fd. I/O is native.
* **Virtual files** (rendered configuration, synthesized memory cards, NAND, channel mailboxes): the
  main process creates the fd with `StorageManager.openProxyFileDescriptor` and serves its
  `onRead`/`onWrite`/`onFsync` callbacks from the `OpenFile`. Every guest write reaches
  `consolestorage`, as on WinFsp and FSKit. Appfuse gave about 49 MiB/s writing and 92 MiB/s
  reading with 64 KiB writes **[device]**. That is enough for memory cards and NAND, not for disc images,
  which are host-backed anyway.

### Identity directories

Android gives the emulator directories by package name: `/data/user/0/gg.polymer.frontend/{files,cache,
shared_prefs,databases,no_backup}` and `/storage/emulated/0/Android/data/gg.polymer.frontend/{files,cache}`,
plus their `/data/data`, `/sdcard` and `/storage/self/primary` aliases. In a guest process, the
client maps these prefixes into the VFS:

| Guest path | VFS path |
| --- | --- |
| `/data/user/0/gg.polymer.frontend/<dir>` | `/android/data/<dir>` |
| `/storage/emulated/0/Android/data/gg.polymer.frontend/<dir>` | `/android/external/<dir>` |

Plugins mount into `/android/...` as they mount portable directories on Windows. Dolphin's user
directory becomes `/android/external/files`; Dolphin's `sysDirectoryVersion` becomes
`/android/data/shared_prefs/gg.polymer.frontend_preferences.xml`. The collisions seen in the experiments
disappear, and two guests no longer share a directory. The main process is not hooked, so Polymer's
own data under the same paths is not visible to guests through these calls. Reserved guest-runtime
paths (boot records, staged APKs) are excluded from the mapping. ART opens dex and native libraries
through the linker and its own I/O, not through the hooked imports. A library the emulator itself
opens from the VFS with `dlopen`, `android_dlopen_ext` or `System.load` is loaded from the file
behind it, and its imports are then hooked like the emulator's own.

The hooks cover the emulator's libraries plus `libjavacore.so`, `libopenjdk.so` and `libsqlite.so`.
Together these carry `java.io`, `java.nio` and `Libcore.os`, SharedPreferences and SQLite
**[device]**. They are installed in `GuestInstrumentation.callApplicationOnCreate`, before the
emulator's `onCreate`. Libraries loaded later are patched by wrapping `android_dlopen_ext` in
`libnativeloader.so`, so an emulator library is hooked before its `JNI_OnLoad`. The wrapper calls
`android_dlopen_ext` itself: `__loader_android_dlopen_ext` is not reachable through `dlsym`, and
`libnativeloader` always passes its namespace in `extinfo`, so the changed caller address does not
matter **[device]**. `GuestStorageContext` stays: it is what makes the guest's own `Context`
directories carry the emulator's package name, which DuckStation checks.

SharedPreferences are XML files, so they become **configuration targets** with an Android
SharedPreferences XML output format alongside INI and JSON. The `preferences` format writes numbers
as `<int>` and `<float>`. An option's `int_style` or `float_style` makes it a `<string>` instead.

### Content URIs

Some emulators accept games only as `content://` URIs from the system picker. Each slot's
`gg.polymer.frontend.vfs.guestN` provider serves VFS paths through the same server. Its
`openFile`/`openAssetFile` return the same `Direct` or proxy fds. `mount` can return
`content://gg.polymer.frontend.vfs.guestN/<nonce>/<path>` as the natural entrypoint, and a `DocumentsProvider`
view serves emulators that persist a folder grant **[reasoned]**.

### Library storage

The Android shell uses `/storage/emulated/0/Polymer` as its home and working directory.
Persistent library data, settings and saves live under `.polymer/storage`; unpacked plugins
and development packages live in `plugins` and `packages`. The launcher requests all-files
access before starting the shell. Cache data, executable guest APKs and libraries, and IPC
runtime files stay in app-private internal storage. Android does not acquire an instance lock.

`MANAGE_EXTERNAL_STORAGE` is required for this shared directory. Storage Access Framework tree
grants alone do not grant direct filesystem access to it.

## Plugin host and launch contract

### Packaging and updates

* An emulator plugin's `bin/` gains an `android` asset: the upstream APK's URL and hash.
  `emulator-updates` downloads, verifies and stages it into the plugin cache, marked read-only before
  loading. Polymer targets API 34+, where loading a writable dex fails **[verified]**.
* Native libraries are extracted next to the APK when compressed (PPSSPP), or loaded in place from
  `base.apk!/lib/arm64-v8a` when stored uncompressed and page-aligned **[device]**.
* An installed copy of an emulator may be used in place of a download (`getApplicationInfo`, base APK
  and splits, libraries in place) **[device]**. This needs `QUERY_ALL_PACKAGES` and ties the emulator
  version to the store's. It is a per-plugin option, not the default.
* Downloading on the user's device avoids redistributing emulator binaries.

### Launch contract

`onLaunch` keeps its shape. The command is a VFS path: the plugin mounts the staged APK (a
`Cache`-origin, executable binding) and returns it. `polymer-platform-android` resolves the binding
back to its host file for the class loader, keeping "launch from the mandatory VFS mount". Command-line
arguments become an **intent**, an Android field on `EmulatorLaunchConfig`:

```ts
return {
  command: emulatorApk,              // mounted APK in the VFS
  intent: {
    activity: "org.dolphinemu.dolphinemu.activities.EmulationActivity",
    data: undefined,                 // a projected path or VFS content URI
    extras: { SelectedGames: [game] }, // `game` is the path `mount` returned
  },
  ...
};
```

PPSSPP takes its game as `ACTION_VIEW` data, and Dolphin takes it as a string-array extra
**[device]**. Hook scripts, configuration targets, the controller topology and render configuration
carry over unchanged. Each plugin also records the stub theme, launch mode and surface count its
emulator needs.

### Plugin host

`deno_core`/V8 carries over **[device]**. Upstream publishes no `aarch64-linux-android` archive, so
the SnowflakePowered/rusty_v8 fork builds one in CI with NDK r30 and the NDK's libc++
(`use_custom_libcxx=false`, tag `v158.1.0-ndk`). The app links it with `CXXSTDLIB=c++_static`, so
V8 and the Rust and Java NDK code share one C++ runtime. Two link details:

* **Compiler runtime.** V8 calls `__clear_cache` from compiler-rt, which rustc's
  `-nodefaultlibs` link leaves out, so the build links the NDK's
  `libclang_rt.builtins-aarch64-android.a`. `--no-undefined` turns any symbol like this into a
  link error rather than a load failure on the device.
* **Extension sources.** `include_js_files!` records build-machine paths and reads them when a
  `JsRuntime` starts; Deno expects them in a startup snapshot. A snapshot cannot be made while
  cross-compiling, so `polymer-deno`'s build script embeds the sources of every crate that declares
  extensions, and the runtime swaps each path for its embedded copy. This also removes desktop
  builds' dependency on the build machine's cargo registry.

## IPC

| Desktop | Android |
| --- | --- |
| Transport handshake (Unix socket on Windows, NSXPC on macOS) | The boot record and `OverlayProvider` calls for setup objects (`Surface`s); the Linux `polymer-ipc` Unix socket transport for messages and VFS |
| Input ring in a mapped file | `ASharedMemory` fd |
| Shared textures + ready/release timelines | `BufferQueue` via `AImageReader`; per-buffer sync fences |
| FSKit requests over the transport | VFS requests over the session socket, fds by `SCM_RIGHTS` |

The transport is the Linux `polymer-ipc` control channel: a `UnixStream` with
length-framed messages and `SCM_RIGHTS` descriptor passing through `rustix`. Android builds the same
`control/linux.rs` under `cfg(any(target_os = "linux", target_os = "android"))`, rather than keeping a
second implementation. Its socket path is `POLYMER_IPC_DIRECTORY/<name>.sock`. On Android,
`std::env::temp_dir()` is `/data/local/tmp`, which the app cannot write to, so the main process sets
`POLYMER_IPC_DIRECTORY` to its cache directory before binding, and the boot record carries it to the
guest **[device]**. Both processes see that directory
because they share a uid. The session name comes from the boot record, and the guest authenticates
with the record's token. Because both processes share a uid, the token separates sessions; it is not
a trust boundary. Raw HID passthrough stays unsupported, as on Linux.

## App shell and lifecycle

* **Shell.** `polymer-gui` runs on winit's `android-activity` backend (GameActivity). JNI provides the
  SAF picker for `rfd`, the clipboard for `arboard`, an Android WebView for logins, and
  `PackageInstaller` for Polymer's own updates (velopack's role).
* **Home.** Polymer registers as a HOME launcher.
* **Foreground service.** It runs while any session is active, with type `specialUse` (sideloaded, so
  no store review applies). It keeps the main process and its bound guests at foreground priority.
* **Guest death.** A crash or kill reaches `subscribe_exit` through binder death, and the session ends
  with `launch.error`.
* **Pause.** Leaving Polymer pauses sessions through the plugin. Polymer does not wait on the
  emulator's main thread.

## Isolation

Hosted emulators run as Polymer's uid. They can read Polymer's files with direct syscalls: the
library database, credentials and the per-platform key store. VFS interception routes the guest; it is
not a security boundary. Android Keystore does not change that, since keys are bound to the uid the
guest shares. Hosted emulator code is trusted as much as Polymer, which is weaker than the guest jail
on Windows. `isolatedProcess` services have their own uid but cannot host activities.

## Developer verification

Google is enforcing developer verification for sideloaded apps on certified Android devices: select
regions from 2026-09-30, worldwide from January 2027 per press coverage. Under hosting this applies
only to the Polymer APK. Registering Polymer as a verified developer removes the step entirely, and
emulator plugins are never installed. Play Protect may still warn about an app that loads downloaded
code **[reasoned]**.

## Repack fallback

For an emulator that cannot be hosted, Polymer repacks its APK:

1. Add `libpolymer_guest.so` and a `classesN.dex` with an exported `PolymerGuestService` that loads it
   and exposes the binder channel.
2. Edit the manifest: declare the service, add `android:allowEmbedded="true"` to the game activity,
   and rename the package (e.g. `gg.polymer.frontend.guest.dolphin`).
3. Re-sign with `apksig` and install.

Everything above works over the binder channel, except identity: the repack is a different package and
uid, so the VFS client still applies but isolation improves. An ordinary app cannot launch the repack's
`allowEmbedded` activity onto its own virtual display (see [Activity placement](#activity-placement)),
so a repack is placed like a hosted guest. Each repack is an install subject to user
confirmation and developer verification.

## Crate map

| Crate or module | Role |
| --- | --- |
| `android/` (Gradle) | The one app, `gg.polymer.frontend`: `GameActivity` running `libpolymer_gui.so`, the theme picker in `:picker`, slot stubs, Java guest runtime (`gg.polymer.frontend.guest`), `OverlayProvider`, VFS proxy files. Guest class loaders see only `gg.polymer.frontend.*` from the host, so the shell's AndroidX never shadows an emulator's |
| `polymer-platform-android` | `GuestPlatform`/`Guest`: slots, boot records, session embedding, the hello handshake, supervision |
| `polymer-guest-android` | `libpolymer_guest.so`: ELF import hooks, VFS client, window substitution, input listener, audio |
| VFS server crate (from `polymer-vfs-fskit`) | Shared server and wire; XPC and Unix transports |
| `polymer-composition-android` | `Compositor` over `ASurfaceControl` with wgpu/vello theme layers |
| `polymer-consumer-vulkan` | Android backend: `AHardwareBuffer` and `SYNC_FD` imports |
| `polymer-input-android` | Input HAL over GameActivity input and `InputDevice` |
| `polymer-ipc` | Seqpacket transport with fd passing; `ASharedMemory` rings |
| `polymer-hook-script` | arm64 detours and a JNI bridge |
| `polymer-runtime` | Select the Android `GuestPlatform` and `FilesystemHost` **[device]** (through `android/harness` until `polymer-gui` runs in `gg.polymer.frontend`) |

Pure Rust crates (`turso`, `gix`, `tokio`, rustls/aws-lc, library, scraping, `polymer-config`,
`polymer-consolestorage`, `polymer-vfs` core, the `polymer-input` hub) should build for
`aarch64-linux-android` **[reasoned]**.

## Handheld considerations

* **GPUs:** Adreno (AYN, Retroid) is friendlier than Mali (Unisoc-based Anbernic) for vello compute,
  overlays and `AHardwareBuffer` import.
* **Memory:** 4–12 GB RAM is shared by Polymer, V8 workers and one hosted emulator. Measure.
* **Dual screens:** one reader per `SurfaceView` preserves Polymer's one-swapchain-per-screen
  recomposition.
* **Packaging:** arm64 only, 16 KB page alignment, minimum API 30 (`ResourcesLoader`).

## Validation order

| Experiment | Evidence needed / decision unlocked |
| --- | --- |
| Hosting, thin Java layer (**passed**) | PPSSPP hosted through `AppComponentFactory` at package ID `0x7e`; menu and game. |
| Hosting, heavy Java layer (**passed**) | Dolphin hosted with activity redirection and identity before `Application.onCreate`; a Wii homebrew game runs. |
| Virtual display placement (**failed**) | Denied without `ACTIVITY_EMBEDDING`; see [Activity placement](#activity-placement). |
| Embedded session UI (**passed**) | A main-process `SurfacePackage` shown over a running emulator in the guest window; it updates and takes touches. |
| Surface substitution (**passed**: Dolphin GLES and Vulkan, PPSSPP GLES; PPSSPP Vulkan pending) | A cross-process `AImageReader` `Surface` replaces `ANativeWindow_fromSurface` for Dolphin (GLES and Vulkan) and PPSSPP at full speed; fences honoured; pacing measured. |
| Direct presentation | Guest buffers shown through `ASurfaceControl` as overlays; latency against the emulator's own window. |
| VFS client (**passed**; the Rust server and client also serve the identity directories) | Dolphin's user directory, PPSSPP's memstick and SharedPreferences resolve through the server; `Direct` fds for ROMs; proxy fds for a memory card with every write observed; two guests do not collide. |
| Input (**passed** for buttons and sticks from the hub through emulator entry points; rumble pending) | Virtual gamepad through the `IInputManager` proxy and injection onto the guest display in Dolphin and PPSSPP; rumble. |
| Rust shell (**passed** to the library screen) | `polymer-gui` on `android-activity` with the Mica theme on the prebuilt NDK V8; a game launched from the shell through direct composition. |
| Retail device | Repeat everything on an SELinux-enforcing device: the test device is permissive. |
| GPU matrix | Repeat substitution and presentation on one Mali device. |
| Dual screen | A `Presentation` emulator yields two independent surfaces. |
| Repack fallback | Only if an emulator cannot be hosted. |

## Experiment results

### Hosting, thin Java layer: PPSSPP 2.0.1 — passed **[device]**

Retroid Pocket (Snapdragon 8 Gen 2, Adreno 740), Android 13 / API 33. The unmodified upstream
`ppsspp.apk` is staged by Polymer, hosted in `gg.polymer:guest0`, reaches its first-run and main
menus, and boots `cube.iso` from `pspautotests` rendering through Vulkan.

How the prototype in [`android/`](android) does it:

* Polymer is built with `--package-id 0x7e --allow-reserved-package-id` (`androidResources.additionalParameters`).
* `PluginPackage` copies the APK into `files/plugins/<id>/base.apk`, marks it read-only and extracts
  `lib/arm64-v8a/*.so` (PPSSPP ships compressed libraries). Component metadata comes from
  `PackageManager.getPackageArchiveInfo`; no hand-written manifest parser is needed.
* `GuestLauncher.launch` takes the launch as one JSON document. `GuestSlot` writes it, resolved, to
  `files/guests/guestN.json` as the slot's `GuestAssignment`, kills a guest process
  holding a different plugin, and starts the stub matching the target's launch mode with the real
  class and theme as extras. A content URI becomes `ACTION_VIEW` data, which is how PPSSPP takes a
  game path.
* `GuestComponentFactory.instantiateClassLoader` recognises `:guestN` by `Application.getProcessName()`
  and returns a `PathClassLoader` over the plugin APK with the extracted libraries as its search
  path, parented to Polymer's loader. Polymer uses no androidx, so the emulator's androidx copy is
  the only one. `System.loadLibrary("ppsspp_jni")` and its `libc++_shared.so` dependency resolve
  through that loader's linker namespace.
* `GuestInstrumentation` replaces `ActivityThread.mInstrumentation` (a non-SDK field; Android 13
  logs it as `unsupported, reflection, allowed`). Its `callApplicationOnCreate` rewrites
  `ApplicationInfo` and adds the plugin's `ResourcesLoader` to the application's `Resources` before
  the emulator's `Application.onCreate` runs.
* `GuestRuntime.onActivityPreCreated` adds the loader to each activity's `Resources` and applies the
  emulator's theme. AppCompat accepted the substituted theme.

Gaps found:

* AppCompat's `attachBaseContext2` builds a `Theme.AppCompat.Empty` wrapper before
  `onActivityPreCreated`, so that lookup misses (`No package ID 7f`). AppCompat falls back, but its
  night-mode/locale override is skipped. The plugin table would have to be present on the activity's
  base context before `Activity.attach`.
* AppCompat's `getActivityInfo(new ComponentName(this, getClass()))` fails because the component is
  the stub, so AppCompat assumes no handled `configChanges`.
* Emulator activities started by the emulator itself (`DocumentResultProxyActivity`,
  `ImageResultProxyActivity`) resolve to `gg.polymer/<emulator class>` and are not declared. Solved for
  Dolphin below. System intents (SAF pickers) are unaffected.
* androidx startup's `InitializationProvider` and Compose resources' `AndroidContextProvider` are
  created in-process before `Application.onCreate`, and the package manager proxy answers the
  former's manifest lookup; other manifest providers are not hosted.
* PPSSPP's data lands in Polymer's own `files/` and external files directory until the VFS
  separates guests.

### Hosting, heavy Java layer: Dolphin 2609b — passed **[device]**

Same device and prototype. The upstream `dolphin-2609b.apk` is hosted in `gg.polymer:guest0`: the
Material 3 main activity renders, Dolphin extracts its 2172 `Sys` files on first run, the settings
activity Dolphin starts itself opens, the system SAF picker returns to the guest, and
`EmulationActivity` runs the Wii homebrew game Flapwii Bird (Open Shop Channel) through the JIT and
the GLES backend. The game takes touch-overlay input. Going to Home pauses emulation within 15 ms,
and resuming from Recents continues the game.

* **Activity redirection.** `GuestInstrumentation` overrides the hidden `execStartActivity`
  overloads. An intent whose component is Polymer's or the plugin's package and names a class the
  plugin declares is rewritten to the stub for that class's launch mode, as Polymer's own launch
  does. Dolphin's `SettingsActivity` and `EmulationActivity` launch this way.
* **Identity before `Application.onCreate`.** `DolphinApplication.onCreate` extracts assets, so the
  loader must already be on the application's `Resources`; adopting identity in
  `onActivityPreCreated` was too late and Dolphin recorded an empty extraction as complete.
* **Launch contract.** Polymer forwards a request intent (action, data, extras) to the target
  activity. `EmulationActivity` takes the game as the string-array extra `SelectedGames`.
* **Content that failed.** The 240p Test Suite DOL exits immediately, and Swiss r2174 shows a black
  screen with its CPU thread spinning; both fail the same way in the installed stock Dolphin 2609.
  MEG4kMAN renders and brings up Dolphin's emulated network, then exits on its own because its
  archive.org download fails.
* **ANR.** Backgrounding the spinning Swiss session caused an ANR: `EmulationFragment.onPause` blocks
  the main thread until the core acknowledges the pause, and the CPU thread, stuck in JIT code, never
  did. The same handshake completes in 15 ms with a working game, so this comes from Dolphin's pause
  path on a hung guest. Whether stock Dolphin ANRs on Swiss was not checked.

Gaps found:

* The AppCompat `Theme.AppCompat.Empty` miss from PPSSPP repeats.
* Recents shows the stub with a generic icon and no label; the stub task needs the emulator's
  `TaskDescription`.
* Dolphin writes `sysDirectoryVersion` into the default SharedPreferences, which is Polymer's
  `gg.polymer_preferences.xml`. Dolphin's user directory and PPSSPP's memstick share Polymer's
  external files directory. Both are the identity collisions the VFS is meant to separate.

### Hosting an installed emulator — passed **[device]**

Polymer can host an emulator the user installed, without a separate APK. `PluginPackage.installed`
takes `sourceDir`, `splitSourceDirs` and `nativeLibraryDir` from `PackageManager.getApplicationInfo`
(which needs `QUERY_ALL_PACKAGES`). The guest's class path is the base APK plus its splits. The
library search path includes `<split>.apk!/lib/arm64-v8a`, so libraries that a Play install leaves
uncompressed inside the ABI split (`extractNativeLibs=false`) load in place. Nothing is copied. A
Play-installed emulator (`base.apk` + `split_config.arm64_v8a.apk`) loads its dex and native library
this way and reaches its main activity.

The approach ties Polymer to whatever version the store installed and depends on package visibility,
which Play policy restricts for `QUERY_ALL_PACKAGES`. That does not matter for sideloaded Polymer.

### Per-guest directories **[device]**

Each guest gets its own directories, named after the emulator's package:

* `GuestRuntime.adoptIdentity` picks `<dataDir>/guests/<package>` and `<cacheDir>/guests/<package>`.
* `GuestStorageContext` is a `ContextWrapper` swapped into the `mBase` of the application and of each
  activity in `onActivityPreCreated`. It answers `getDataDir`, `getFilesDir` and `getCacheDir` with
  those directories, and `getExternalFilesDirs` with `<external files>/guests/<package>`.

This separates guests' file data ahead of the VFS, in the
[Identity directories](#identity-directories) layout. Dolphin and PPSSPP still launch. The wrapper
does not cover SharedPreferences or databases: `ContextImpl` resolves them from its own data
directory, so every guest still shares `shared_prefs/gg.polymer_preferences.xml`, where Dolphin's
`sysDirectoryVersion` lives.

### Session placement **[device]**

* **Virtual display — failed.** A `VirtualDisplay` (flags 0) backed by a `SurfaceView` in
  `PolymerActivity`, then `startActivity(stub, setLaunchDisplayId(N))` with `FLAG_ACTIVITY_NEW_TASK`:
  `Permission Denial … with launchDisplayId=N`. Adding `android:allowEmbedded="true"` to the stubs
  and sending through a `PendingIntent` changed nothing; see [Activity placement](#activity-placement).
* **Embedded session UI — passed.** Dolphin ran Flapwii Bird in `:guest0` on display 0. After
  `onActivityPostCreated`, the guest runtime added a `SurfaceView` (`setZOrderOnTop`) and passed its host
  token to a `ContentProvider.call` in the main process. That process built a
  `SurfaceControlViewHost` on the token and returned the `SurfacePackage`. The main-process view
  (a button showing its pid, a 100 ms clock and a tap counter) drew over the running game, kept
  updating, and counted touches made inside it. The game kept running (guest at ~157% CPU).
* **Sleep stops the guest.** When the screen timed out a few seconds after launch, Dolphin was stopped
  and crashed in its own `onSaveInstanceState` (see [Activity placement](#activity-placement)).

### Surface substitution — passed **[device]**

The main process created a 1280×960 `ImageReader` (`PRIVATE`, `GPU_SAMPLED_IMAGE | GPU_COLOR_OUTPUT |
COMPOSER_OVERLAY`, 6 images) and returned its `Surface` from a `ContentProvider.call`. In
`onActivityPostCreated`, the guest loaded `libpolymer_guest.so` from Polymer's own native library
directory. It then patched `ANativeWindow_fromSurface` and `ANativeWindow_setBuffersGeometry` in the
plugin's libraries. Each acquired image was presented with
`SurfaceControl.Transaction.setBuffer(layer, hardwareBuffer, acquireFence, releaseCallback)` on a
child layer of a `SurfaceView` inside the embedded session UI. The image was closed in the release
callback. Rates are the main process's presented frames per second, sampled every second:

| Emulator | Backend | Presented | Dropped |
| --- | --- | --- | --- |
| Dolphin 2609b, Flapwii Bird | OpenGL ES | 60.7 | 1 at start |
| Dolphin 2609b, Flapwii Bird | Vulkan | 59.6–60.7 | 1 at start |
| PPSSPP 2.0.1, first-run screen | OpenGL ES | 57.6–59.6 | 0 |

* Dolphin asks only for a format (`setBuffersGeometry(0, 0, 2)`), on two threads. Refusing it is
  harmless, and the emulator lays out to the reader's 1280×960.
* The emulator's on-screen controls are hidden under Polymer's surface, as expected.
* The Java presenter, which redraws its stats text every second, cost the main process about 30% of
  one core while the guest used about 160%. The production path is native `AImageReader` and
  `ASurfaceControl`.
* Latency against the emulator's own window and PPSSPP's Vulkan backend are not yet measured.

### Embedded key focus — passed for keys **[device]**

After `setChildSurfacePackage`, the guest made its `SurfaceView` focusable and called
`requestFocus()`. `input gamepad keyevent` (`BUTTON_A`, `DPAD_UP`, `BUTTON_START`; source `0x401`)
went through the system dispatcher to the root view of the main process's `SurfaceControlViewHost`.
The first `BUTTON_A` down was lost, but every later event arrived. Dolphin did not react, and kept
presenting at 59.7 frames per second after losing window focus. Window manager focus stays on the
stub's window. Input focus moves to the embedded window inside it.

### VFS client — passed **[device]**

A prototype `vfs.c` in `libpolymer_guest.so` patched about 55 libc path functions. It covered the
emulator's libraries, `libjavacore.so`, `libopenjdk.so` and `libsqlite.so`, and followed later loads
through `libnativeloader`'s `android_dlopen_ext`.

* **Identity directories.** The prototype rewrote identity paths locally to per-package backing
  trees (`<dataDir>/vfs-backing/<pkg>`, `<external>/vfs-backing/<pkg>`), instead of asking the
  server. That tests coverage, not the server.
* **Endpoint.** Paths under `/data/user/0/gg.polymer/vfs/0` went to a Java server in the main
  process. The server ran on an abstract Unix socket and returned either a host fd or an appfuse
  proxy fd by `SCM_RIGHTS`.
* **Leak check.** A `FileObserver` in the main process watched the real identity directories for
  writes by the guest.

Results:

* **Isolation.** Dolphin started from an empty backing and rebuilt its whole user directory there
  (129 MB, including `Sys`). Its `shared_prefs/gg.polymer_preferences.xml` and shader cache also
  landed in the backing. PPSSPP got its own separate tree. The real directories saw no writes. One
  Dolphin session made 4,634 path calls; 5 were excluded (boot record, plugin files).
* **Direct fds.** Dolphin booted Flapwii Bird from `…/vfs/0/flapwii.dol`, and PPSSPP probed
  `…/vfs/0/cube.iso`. Each open (`O_CLOEXEC`, read-only) received the host file's fd.
* **Proxy fds.** The guest wrote 16 MiB to `…/vfs/0/virtual.bin` through `FileOutputStream` and read
  it back through `FileInputStream`. The main process observed every byte written, the `fsync` and
  the release. Throughput was 48.7–49.1 MiB/s writing and 91.4–93.5 MiB/s reading.
* **Exclusions must be exact paths.** Excluding the prefix `/files/guests` to protect boot records
  also let the external `files/guests/<pkg>` directory (Dolphin's user directory) bypass the mapping.
* **Not covered:** directory listing and mutation at the endpoint (the prototype returns
  `ENOTSUP`/`EROFS`), PPSSPP's memory stick (its first-run prompt was not passed), and the identity
  mapping going through the server instead of local rewriting.

### Rust launch path — passed **[device]**

`android/harness` stands in for `polymer-runtime`. It seals a plan (the APK as a file, `/games`
read-only, `/android/data` and `/android/external` on host directories), mounts it with
`AndroidFilesystemHost`, and launches through `polymer-platform-android` with an `intent` field.

* **Launch.** Dolphin's `EmulationActivity` booted Flapwii Bird from `${root}/games/flapwii.dol`
  at 59.7–60.6 frames/s presented, with no dropped frames.
* **Identity through the server.** All path calls went to the endpoint (1,951 in the first 5 s;
  2 excluded). Dolphin rebuilt its user directory, `Sys` included, in the backing through `Create`
  and `Write` requests.
* **Exit.** A pidfd observed the guest's exit, and the mount was released.
  `ApplicationExitInfo` is written in two steps: the first record has reason `UNKNOWN`, or `SIGNALED`/`CRASH_NATIVE` with
  status 0. `SIGTERM` reported signal 15 and `SIGABRT` reported 6. Dolphin handles `SIGSEGV`
  itself.
* **Input through the hub.** The Retroid's controller, pressed through its evdev node, reached
  `Gamepads` in the session's embedded window. From there it went through `polymer-input-android`,
  the input hub, the session's `InputIpcListener` ring and `polymer-hook-input` in the guest, to the
  Java adapter. A started Flapwii Bird in Dolphin (`InputOverrider.setControlState`), and the hat
  moved PPSSPP's menu focus (`NativeApp.keyDown`). The guest reads the ring with a 1 ms timeout, as
  desktop hooks do, and wakes the scripts' input thread on each change. The adapter binds the entry points at the first input: Dolphin's `registerWii` fails
  before its core is loaded.
* **Frames through the capture socket.** The main process's `polymer-consumer-android` `ImageStream`
  owns the `AImageReader` and publishes its `Surface` for the session; the guest fetches it with
  `ContentProvider.call` and its hooked `ANativeWindow_fromSurface` returns it. On that first
  substitution the guest connects to the session's capture socket, the desktop protocol, and sends
  `StreamReady` with image kind `ImageReader` and no descriptors, since the buffers travel through the
  `BufferQueue`. `SurfaceManager` accepts it as tracked surface 0, and a native `Layer`
  (`ASurfaceControl_createFromWindow` on the embedded `SurfaceView`, `setBuffer` with the acquire
  fence, the replaced image released with the completion's previous-release fence) presented Dolphin's
  Flapwii Bird at 59.9–60.0 frames/s and PPSSPP's first-run screen at 58.9–59.2. The main process used
  about 8% of one core, against 30% for the Java presenter. The pad still started the game.
* **`setBufferAlpha` takes a `float`.** Declared as `double`, the layer kept a buffer but was never
  composited, with no error.
* **Traversal needs execute.** A read-only tree mounted with `READ` alone denies every lookup
  below its root. It needs `READ_EXECUTE`, like a Unix directory.

### Input through emulator entry points — passed for buttons **[device]**

The main process's embedded root view took gamepad keys (`input gamepad keyevent`, source `0x401`)
and wrote `(keyCode, action, elapsedRealtimeNanos)` records to an abstract Unix socket served by the
guest. A guest thread called the emulator's own entry point through reflection, from the plugin's
class loader, without going through the UI thread:

| Emulator | Entry point | Effect | Main process to entry point |
| --- | --- | --- | --- |
| Dolphin 2609b | `InputOverrider.INSTANCE.registerWii(0)`, then `setControlState(0, 18, 1.0/0.0)` (Wii Remote A) | Flapwii Bird started and the bird flapped | 0.26 ms mean, 1.4 ms worst over 12 events |
| PPSSPP 2.0.1 | `NativeApp.keyDown(10, keyCode, false)` / `keyUp(10, keyCode)`, where 10 is `DEVICE_ID_PAD_0` | The first-run screen was navigated and "Skip for now" confirmed; the main menu was reached | 0.55 ms mean, 0.80 ms worst |

* Dolphin's `InputOverrider` is the overlay's own path. It overrides the emulated controller
  whatever its device mapping is, so no virtual `InputDevice` is needed. The `ControlId` values are
  Kotlin `const`s inlined at call sites. The value used, 18 for `WIIMOTE_A_BUTTON`, follows the native
  `ControlID` enum order and was confirmed by the game's response.
* PPSSPP's memory stick, created by confirming "Skip for now", landed in its own VFS backing
  (`…/vfs-backing/org.ppsspp.ppsspp/files/guests/org.ppsspp.ppsspp/PSP/SYSTEM/ppsspp.ini`, with
  `memstick_dir.txt` in the internal backing). The real directories saw no writes.
* **Sticks.** `input joystick motionevent` events (source `0x1000010`) reached the embedded window's
  `dispatchGenericMotionEvent`. Forwarded as `NativeApp.joystickAxis(10, [AXIS_X, AXIS_Y], [x, y], 2)`,
  they moved PPSSPP's menu focus. The delay was 1.6 ms mean and 2.3 ms worst over 6 events, with the
  prototype resolving the method by reflection on every call.
* Not yet covered: Dolphin stick axes (`setControlState` controls 14 and 15 are wired but untested
  without a GameCube game), rumble, a physical pad, and the `IInputManager` proxy for emulators
  without such an entry point.

### Caveat

The test device reports `seccomp disabled by setenforce 0`, so SELinux is permissive. Results that
depend on SELinux, such as `dlopen` from app data, loading from another app's `/data/app`
directory, and `run-as` debugging, need repeating on a retail device in enforcing mode.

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
* [Multi-resume (Android 10)](https://source.android.com/docs/core/display/multi_display/lifecycle)
* [AImageReader](https://developer.android.com/ndk/reference/group/media#aimagereader)
* [ANativeWindow_toSurface](https://developer.android.com/ndk/reference/group/native-activity#anativewindow_tosurface)
* [ASurfaceControl / ASurfaceTransaction](https://developer.android.com/ndk/reference/group/native-activity#asurfacecontrol)
* [VK_ANDROID_external_memory_android_hardware_buffer](https://registry.khronos.org/vulkan/specs/latest/man/html/VK_ANDROID_external_memory_android_hardware_buffer.html)
* [StorageManager.openProxyFileDescriptor](https://developer.android.com/reference/android/os/storage/StorageManager#openProxyFileDescriptor(int,%20android.os.ProxyFileDescriptorCallback,%20android.os.Handler))
* [InputManager injection and INJECT_EVENTS](https://android.googlesource.com/platform/frameworks/native/+/master/services/inputflinger/dispatcher/InputDispatcher.cpp)
* [bytehook (ELF PLT hooking on Android)](https://github.com/bytedance/bhook)
