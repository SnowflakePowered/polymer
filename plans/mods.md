# Mods, content packs, romhacks and cheats

## Implementation on the `mods` branch

### Trying the feature

Use a fresh library or, with Polymer closed and a backup of the development catalog, apply [mods.sql](../crates/runtime/polymer-library/src/games/mods.sql) once to the library database. Fresh databases already include these tables. No automatic migration runs.

Extract mod archives before importing. Import a patch file, extracted pack directory or supported SD card image through the library, or add it to a watched source. Import order is independent of the base game. In Horizon, open the game's mod editor. Select a disc and put the defining steps in application order. Name and save the variant to create its own library entry. A later revision can reuse the previous mod's save lineage. Saving the revision and editing the variant happen in one catalog transaction. Optional packs and codes belong to the selected game and can be changed separately. At launch the selected save profile maps to the variant's private volumes.

### Implementation map

* [Catalog](../crates/runtime/polymer-library/src/games/catalog/) owns sealed objects, lineages, ordered per-disc chains, optional bindings, code selections, SD installation jobs, leases and collection. [Console depots](../crates/filesystem/polymer-consolestorage/src/installable/mods/mod.rs) recognize console layouts and normalize their title keys. Emulator plugins declare additional formats and consume read-only views at launch.
* [Patch engine](../crates/filesystem/polymer-patch/src/) supports BPS, UPS, IPS, IPS32, APS (N64 and GBA), PPF 1–3 and VCDIFF. Secondary-compressed VCDIFF sections are rejected. Patch files are limited to 64 MiB. [PatchOverlay](../crates/filesystem/polymer-patch/src/records/overlay.rs) handles all binary formats through sparse ranges. Verification uses 256 KiB chunks. The 3DS depot opens the installed update or base executable, decompresses it if needed and passes an in-memory cursor to the overlay. The VFS exposes a read-only `exefs/code.bin` alongside other replacements and hides the original `code.ips` in the mounted view. Neither source file is modified.
* [Wii SD](../crates/filesystem/polymer-consolestorage/src/savegame/sdcard/) composes pack files with a writable memory card profile. The raw FAT view shares the same frozen files as the launcher. On recovery only game edits and deletion markers enter the profile.
* [Horizon editor](../plugins/theme/horizon/src/features/library/ModEditor.tsx) manages variants, optional stacks and codes. The other themes share profile discovery and launch handling.

### Verification and boundaries

* With a temporary 3DS NAND, Pokémon X and its update, all four Eternal X editions were tested together. Their virtual executables matched independently patched bytes in reverse-order reads. Azahar logged both ExeFS and LayeredFS overrides for the Legal edition in an earlier test with a materialized executable. `code.ips` currently requires an installed base or update program. Per-file `romfs_ext/*.ips` remains deferred.
* With a temporary Switch setup, Eden and Ryubing applied the supplied game update and a synthetic RomFS addition. Both stopped after loading, also on the unmodified control runs. Eden reported guest panic `1A80A` and Ryubing reported unimplemented `IApplicationFunctions:29`. These are loader checks, not successful gameplay sessions. Other emulator integrations have build and packaging checks only.
* The [combined launch](../crates/runtime/polymer-library/tla/CONTENT_LAUNCH.md), [pack recovery](../crates/runtime/polymer-library/tla/MOD_STORE.md) and [variant lifecycle](../crates/runtime/polymer-library/tla/VARIANT_LIFECYCLE.md) models cover the cross-component invariants. The format, overlay, mounted title and SD models document their bounds separately.

The rest of this document records the design, staged delivery gates and research notes. Earlier source locations and proposed interfaces are historical.

## Integration with Switch support

**Resolve official content and user modifications together at launch. Keep their catalog records and selection rules separate.** A title can have many releases, each release can have several playable variants, and each variant can have its own ordered set of optional packs. A title ID connects official content to a game. It cannot establish that a byte patch fits a particular ROM revision or that two hacks can share saves.

```text
base launchable ──► physical package or installed title ──► canonical title
       │                         │                              │
       │                         │                  installed, mounted and
       │                         │                  file-backed updates/DLC
       │                         │                              │
variant root ─────► ordered required steps ────────► compatibility check
       │                         │                              │
       ├──────────► optional packs and codes ─────► ordered read-only trees
       │                         │                              │
       └──────────► chosen profile + save key ────► writable devices
                                 │                              │
                                 └──────── launch snapshot ─────┘
                                                │
                             resume key, game files, args.addons,
                                 args.mods, args.codes, args.storage
```

### Keep the existing boundaries

| Existing implementation | Reuse | Extend |
|---|---|---|
| [FileDepot and FileTitle](../crates/filesystem/polymer-consolestorage/src/installable/file.rs), [LibraryPackages](../crates/runtime/polymer-runtime/src/library/packages.rs) | Shared manual and source ingestion, layout-owned title normalization, source checks | Give console pack recognizers the same ownership boundary. A loose tree or byte patch gets a mod descriptor. Leave application identification and CNMT parsing in the existing pipeline. |
| [Catalog add-ons](../crates/runtime/polymer-library/src/games/catalog/addons.rs) | Import before the base exists and look up candidates by platform and canonical title | Keep package_addons for updates and DLC. Its rows are replaced by host path and only accept AppUpdate and AppContent. Mod bytes survive source removal, and bindings belong to a particular game root. |
| [LaunchAddons and AddonSelection](../crates/runtime/polymer-runtime/src/content/addons.rs) | Existing installed and mounted discovery, file selection, version pins, bundled constraints and deduplication | Resolve mod requirements against the effective selection. Run mod resolution even for a cartridge with no NAND. Never put an ordered patch chain through add-on sorting or deduplication. |
| [Configuration](../crates/runtime/polymer-runtime/src/launchable_configuration.rs) and [launch host](../crates/runtime/polymer-runtime/src/frontend/host.rs) | Describe compatible emulators, collect user choices and prepare trusted arguments | Add required formats, compatibility diagnostics and optional pack configuration to the same flow. Recheck at launch. A theme may request IDs and options, never supply paths, digests, handles or a trusted fingerprint. |
| [Plugin adapter](../crates/runtime/polymer-pluginhost/emulator/adapter.rs) and [filesystem API](../packages/plugin-api/src/api.d.ts) | Host-created, read-only resources and ordinary VFS mounts | Add leased, manifest-backed directory resources for stacks. Keep the existing installed/file Addon union and args.addons semantics. Expose mods separately through args.mods. |
| [SaveLibrary](../packages/frontend/src/saves.ts), [history](../crates/filesystem/polymer-consolestorage/src/history/transaction.rs) and [directory codecs](../crates/filesystem/polymer-consolestorage/src/storage/directory.rs) | Profile selection, canonical storage, transactional restore, emulator path mapping | Resolve variant-owned volumes before defaults. Preserve the console's native save identity inside them. No mod installer calls install_save or creates a SaveTransaction. |

### Four identities with different lifetimes

| Identity | Inputs | Changes when |
|---|---|---|
| Official content owner | Platform and the base's canonical title key, using the same layout logic as addon_title | The underlying game changes. A variant keeps its base's official content lookup. |
| Variant | Stable catalog UUID per disc, explicit base reference and a unique ordered chain per base disc | Updating the hack revises steps and chain hash in place. The UUID and metadata survive. parent_binary_id only groups discs within one edition. |
| Save namespace | Root base save identity, ordered defining lineages, device and profile selection | Updating pack bytes or changing options preserves the namespace. A distinct hack starts empty. Deletion and recreation reconnect the same default volumes. |
| Effective launch content | Physical base identity, selected official content, ordered required steps and effective options, including all discs | A different update, patch, order or defining option invalidates resume. A cosmetic binding rebuilds its view without changing saves. |

Keep decoded input, physical package and playable binary digests distinct. An NSP with bundled DLC must still compare against the original package digest after a variant changes the playable binary digest.

### Launch sequence

1. Resolve the selected disc to its root, then follow the variant's explicit base link once. Keep the variant's launchable ID for settings, history and UI. Use the physical base for file access, title lookup, bundled-content checks, licenses and installed-device selection. A missing base or required step blocks launch with a repair action.
2. Read defining steps, enabled bindings, options and their revision in a catalog snapshot. Acquire pack leases with the lookup or revalidate under the store lock. Do expensive work outside the DB transaction. Filter candidate plugins by required capabilities before prompting for configuration.
3. Resolve the requested save profile and the actual NAND or other devices without seeding saves. Use the base package to discover official content. Today installed and mounted add-ons are collected independently of file selection. Preserve that behavior. Distinguish an unavailable version from an unknown version and block a required exact match when it cannot be verified. Never change a user's update pin to accommodate a mod.
4. Check the selected content against pack requirements. A title match is a candidate. A declared update, build or source checksum is a constraint. Return the conflicting requirement and selection. An optional incompatible pack can be disabled explicitly. A defining step cannot silently disappear. Apply existing hardcore rules before choosing executable content and codes.
5. Resolve the base and its read-only overlays. Build per-format views in stable order. Recheck the catalog revision, selected sources, profile and plugin generation before accepting the prepared launch. Retry stale preparation, release all leases on failure, and hold successful leases through teardown. Running games keep their snapshot.
6. Finalize the content fingerprint once, before QuickResume::prepare. AddonSelection::bind currently clears and rewrites contentFingerprint. Refactor it to contribute its canonical sorted official identity to the final calculation. Preserve the exact current key for unmodified games. For variants, hash a versioned encoding of the official identity, variant root and ordered per-disc chains. Include the effective save-volume selection in resume isolation where it is not already represented. Keep the monotonic stack revision out of the content hash. Never resume a state into another profile.
7. Give the plugin the prepared launch set, existing add-on handles, ordered mod views, enabled codes and storage. Keep platform detection out of scraping, runtime, pluginhost and VFS. Emulator plugins own mount locations, loader settings and support declarations. Host-applied patches need no emulator-side patch support.

### Switch and 3DS RomFS replacements

Use a loose, title-scoped RomFS replacement for both console integrations. Recognize each console’s layout in consolestorage. Normalize the application key through the corresponding console layout. A pack imported first stays available until a compatible base appears. A folder named only romfs needs an explicit target. Exclude executable patches, cheats, firmware and arbitrary SD contents from this recognizer.

For one base, an update, DLC and a translation, the update and DLC still arrive in args.addons. The translation creates a separate variant with a required nsw.layeredfs step. A second, optional cosmetic pack may override a file in the translation. Polymer merges the files in declared order and passes one read-only root. Eden and Ryubing each map that root to their own loader through their TypeScript plugins. Verify both pinned loaders with a real replacement before advertising support. Keep loader paths and enablement out of generic Rust. The save profile belongs to the variant. Eden's directory codec and Ryubing's native mount continue to see the same selected account and device saves.

For 3DS, accept a Luma-style `luma/titles/<TID>/romfs/<path>` tree from an extracted directory. Use the [CTR layout](../crates/filesystem/polymer-consolestorage/src/impls/ctr/nand.rs) and [CIA component mapping](../crates/filesystem/polymer-consolestorage/src/impls/ctr/depots/cia/mod.rs) to associate update IDs with their base title. Keep any update requirement separate from that key. A bare `romfs/` tree needs an explicit game and platform. Never infer Switch versus 3DS from a shared directory name.

Both recognizers emit a root containing `romfs/` exactly once. Share the manifest builder, ordered per-path merge, pack leases and variant lifecycle. Only the platform recognizer interprets the source layout. Only the plugin chooses the guest location. Reject a required pack with unsupported components instead of silently applying part of it.

**First delivery gate.** Verify three launches. A BPS patch on an uncompressed ROM exercises the path without a NAND. A Switch replacement exercises official package selection and save continuity across Eden and Ryubing. A 3DS replacement exercises Azahar with a cartridge image and again with an installed application and update. Defer other patch formats, renderer-specific packs, writable SD cards and cheats until these paths work.

| Scenario | Required outcome |
|---|---|
| Import pack and DLC before base, rescan twice, then remove original pack folder | One sealed pack and one matching association. Source-backed DLC still follows its own source lifecycle. |
| Import a Luma translation before its 3DS game, then install the update | Match the base once. Azahar reads the replacement and an untouched file from the effective game. The update remains installed and unmodified. |
| Launch the 3DS base after playing its translation variant | The replacement is absent. Both profiles retain their own saves. No pack files persist in NAND or SDMC. |
| Import an unlabelled RomFS folder with both consoles present | Leave it unbound until the user selects a platform and game. |
| Same title, two different ROM revisions | Only the verified source can be patched. An ambiguous patch remains unbound. |
| Pin an incompatible update or try to exclude bundled content | Configuration explains the conflict. Launch fails before taking resume state or changing saves. |
| Reorder packs during index construction, then remove a pack during play | Stale build cannot publish. Running game retains leased files. Next launch gets the new order. |
| Update a hack, switch emulator, switch profile, delete and recreate the hack | Stable variant identity on update, correct native saves per selection, no stale resume and no base-save writes. |
| Launch disc two, lose the base source, then restore it | One variant root and save namespace. Missing content blocks launch. Reconciliation restores reachability without duplicating the game. |

### Suggested commit order for the first three examples

1. **Model the launch boundary.** Extend the TLA+ scenarios for changes to add-ons, stacks and profiles between prepare and start. Verify the failure cases and the reference configurations.
2. **Separate physical and playable identity.** Carry the original launchable and package digest through configuration and storage resolution. Extract final fingerprint construction from `AddonSelection::bind`. Verify the existing package add-on tests and unchanged resume keys before introducing variants.
3. **Import and retain a patch.** Add the sealed store, leases, target lookup and unbound pack management. Start with BPS using `formatkit-patch`. Verify source size and checksum, patch integrity and target checksum. Publish only a complete result. Reproduce import in both orders.
4. **Launch a variant.** Add the variant catalog transaction, synthetic launchable, keyed save defaults, profile selection and resume isolation together. Reuse the existing game launch path with the verified virtual file. Expose launch once saves are isolated from the base.
5. **Launch Switch and 3DS directory packs.** Implement the shared read-only manifest view and typed mod argument. Add the two console recognizers and capability declarations in Eden, Ryubing and Azahar. Check Switch bundled and separate updates, then check 3DS cartridge and installed paths. Confirm that no console-specific branches enter shared launch code.
6. **Expose management.** Route pack binding, reordering, repair, update and explicit removal through the shared library and frontend APIs. Show effective content and conflicts in the configuration flow. Verify that changing a pack while a game runs affects only the next launch.

## Detailed design

The following sections retain the earlier implementation detail. The integration sequence above governs cross-cutting behavior. Verify emulator-specific assumptions during each phase.

### Two classes of mods

| | Class 1: console mods | Class 2: emulator mods |
|---|---|---|
| What | Layouts a console's own homebrew mod loaders read on real hardware, plus whole-image byte patches | Layouts tied to one emulator's renderer, config, or packaging |
| Examples | Wii SD card hacks (CTGP-R, Project+, Project M), Riivolution, Switch and 3DS LayeredFS, Wii U SDCafiine, PS3 `USRDIR` replacement, IPS/BPS/xdelta… | texture packs, Dolphin graphics mods and DIT, Cemu graphic packs (incl. BotW-style `content/` packs), cheats and enhancement codes |
| Defined by | embedded TOML with host handlers | TOML bundled with each emulator plugin |
| Identified by | the host, by layout or magic, before any plugin format | the elected plugin's `identify`, last in the import chain |
| Applied by | the host builds a read-only root (or installs into a device, or patches the image); the plugin mounts it where its emulator looks | the plugin, from `args.mods` |
| Variant by default | yes | no (Cemu packs decide per match) |

Both classes share the store, the library tables, matching, stacking, the frontend API, and `args.mods`.

## Locked decisions

1. **Byte patches are never applied natively by an emulator.** Polymer applies IPS/IPS32/UPS/BPS/APS/PPF/xdelta itself. Emulator softpatch features (DuckStation `LoadImagePatches`, mGBA same-name patches, Azahar `code.ips`/`romfs_ext/*.ips`, RetroArch softpatching) stay off or unused.
2. **Major hacks are their own game (a variant).** Byte-patched romhacks and total conversions (3DS LayeredFS romhacks, CTGP-R, Project M, Project+, Riivolution hacks) are separate library entries with their own saves (battery, memory card, NAND save repo, SD card), quick resume state, mods, and cheat toggles. Asset mods (texture packs, graphics mods) never create variants and never affect saves.
3. **Deleting a base game deletes its variants** from the library. Mods those variants used become unbound; **packs are deleted only by explicit user removal.** Variants are deleted only by deliberate user actions (deleting the game, removing a launchable, removing a source). Implicit cleanup (storage reconciliation, re-identify, forgets during rescans) skips a base that has variants.
4. **Packs are immutable.** Polymer composes them with the selected storage devices at launch. The variant owns its save history. Updating an SD pack changes the lower layer on the next mount.
5. **Class 1 formats are host-defined and console-level; class 2 formats are plugin-defined.** Consolestorage gains only console concepts (an SD card device); no emulator-specific code or layout enters the host. Emulator-specific behaviour (boot routes, config keys, mount paths) stays in plugins.
6. **Format metadata reaches the host through plugin exports.** `exports()` is extended to return the JSON-safe projection of non-function exports alongside function names; there is no separate reader or registry state.
7. **Plugin mod identification is the lowest-priority import path.** It runs only after every existing classifier and every class 1 format rejects the input.
8. **Cemu community graphics packs stay as they are** (`EmulatorUpdates` + `settleGraphicsPacks`). Only user-imported packs go through this system.
9. **Compatibility patches bundled with emulators are hidden and never disturbed.** Users see only enhancements (e.g. widescreen) and cheats.
10. **Stack order is resolved by the host.** Formats are unstacked (one active pack per game) unless the definition opts in. Merge conflict keys are declarative.
11. **Cheat toggles are stored only while on.** Only a complete, successful listing of the owning source can prune its missing codes.
12. **Patch uncompressed bases and single-ROM ZIPs.** Serve every binary format through a seekable overlay. Only the original ZIP entry needs temporary seekable storage.
13. **Saves written by a mod land in Polymer's storage.** Riivolution `<savegame>` redirects are removed so the game saves to the variant's NAND save repo; SD card writes go to the variant's SD card volume; nothing is written into a pack.
14. **The Wii SD card is a memory card device.** Games can write anywhere on the FAT image. The profile stores new files, modified files and deletion markers. SD launcher variants disable quick resume and save states.
15. **Pre-patched hacks are not handled.** Only softpatches create variants. A pre-patched image is imported like any other game: it is separate if its identity differs from the base, otherwise it joins the base as another launchable.
16. **No save seeding; saves are keyed.** A variant's volumes are found by a deterministic key (the base game's save identity plus the ordered lineages of its defining mods), the way battery saves are found today. A new key starts with empty saves, recreating the same hack on the same game reconnects its saves automatically, and pack updates keep them. Never copy saves from the base game.
17. **Polymer never automatically deletes save volumes.** Library deletion, failed creation, updates, reconciliation, recovery and startup cleanup preserve them. Unreferenced volumes remain available in storage management.

## Format survey

Settings and paths were confirmed against upstream source on 2026-12-15 unless marked.

### Class 1: console formats (host)

Class 1 tree formats provide a read-only directory. Whole-image patches change the game input. A writable SD card is a separate device.

| Format id | Console | Pack layout | Placement | Keyed by | Stacking |
|---|---|---|---|---|---|
| `wii.sd` | Wii | Extracted launcher tree, loose `Wii/sd` or `Wii/<pack>/sd` directory, or FAT image (`sd.raw`) | Layer on the `sd` device | Disc GameID | merge |
| `wii.riivolution` | Wii | `riivolution/*.xml` + files under the XML `root` | root only | GameID + XML region list | native (`patches[]` order) |
| `nsw.layeredfs` | Switch | `atmosphere/contents/<application-id>/romfs/` or explicitly targeted `romfs/` | read-only root exposed to compatible plugins | canonical base application key and optional update requirements | merge by relative path |
| `3ds.layeredfs` | 3DS | `luma/titles/<TID>/romfs/` or explicitly targeted `romfs/` | read-only root supplied to Azahar | canonical base application key and optional update requirements | merge by relative path |
| `wiiu.sdcafiine` | Wii U | `{content, aoc}` (SDCafiine `sdcafiine/<TID>/<mod>/` contents) | root only | title id | merge (path) |
| `ps3.usrdir` | PS3 | `USRDIR/` replacement files | HDD titles: read-only `ModLayer` over `dev_hdd0/game/<TITLEID>/USRDIR` in `hdd`. Disc JB folders: VFS overlay binding. `.iso`: unsupported | title id | merge (path) |

A `.stub` file in a higher pack hides the lower file of the same path in every merge-by-path class 1 format.

**Wii SD card hacks (CTGP-R, Project+, Project M).** These are not Riivolution mods to Dolphin. The base disc is set as `[Core] DefaultISO`, the hack's launcher DOL/ELF is booted, and the launcher starts the disc in the drive and loads codes and files from the SD card.

* Project+: imported from the standalone `sd.raw` Dolphin SD card published at projectplusgame.com/download (`PPlusReleases/releases/download/v3.2.1/sd.raw`), or from the extracted Wii console folder if it contains card files (unverified). Project+'s Dolphin portable bundles (custom Dolphin build, `Launcher/*.dol`, pre-seeded NAND) are not recognised.
* Project M 3.6: `apps/projectm/boot.elf`, `codes/RSBE01.gct`, `gameconfig.txt`, `projectm/pf/**`, `projectm/launcher/**`. Booted through the launcher ELF with Brawl as default ISO. The card must be ≤ 2 GB. The hackless Smash Stack route is not used.
* CTGP-R: launcher (`boot.dol`) from the SD card, MKWii as default ISO, ≥ 768 MB SD. Its launcher (not Dolphin) redirects the save, `rksys.dat`, to `sd:/riivolution/save/RMC?/` (a Riivolution path convention), copying the NAND save there on first boot; ghosts and other CTGP data also live on the card. Sources are community documentation (mariokartboards FAQ, Riftwii); chadsoft's own guide was unreachable.
* Project+ and Project M keep their main save in Brawl's NAND save and write replays and add-on state to the card.
* Import records one optional relative `entrypoint` on the pack. The launcher must belong to the sealed tree. A pack with an entrypoint requires a variant and excludes a second entrypoint or a Riivolution boot. Passive SD assets can layer over either strategy. At launch the memory card reports its composed directory and capacity.
* A new `wii.sd` variant's NAND save repo starts empty (decision 16); CTGP-R's first boot finds no save and creates a new one.

**Riivolution.** Dolphin parses `<savegame external clone>` (`RiivolutionParser.cpp`), resolves `external` against the XML's patch root or, if it starts with `/`, against the virtual SD root (the descriptor `root`), and at boot redirects the title's `/title/<id>/data` to that host folder, writing it live. With `clone` (default true) it copies the NAND save there only if the folder does not exist.

* Riivolution mods do not use the `sdcard` device: Dolphin's own Riivolution boot reads the XML and files from a host folder. The Dolphin plugin generates a `dolphin-game-mod-descriptor` `.json` and passes it in place of the disc path (new work; today `plugins/dolphin/dolphin.ts:435-442` builds the disc path and `:524` passes `-e`).
* The root serves each XML with its `<savegame>` element removed, through a generated layer above the pack. The game then saves through Dolphin's normal NAND path, which for a variant is the variant's own NAND save repo.
* Kept `<savegame>` would redirect into the read-only pack. Mounting the variant's save at the redirect path instead was rejected: it mounts the same save data twice (it is also inside the NAND mount; the VFS allows one mount per storage and format, `polymer-vfs/src/plan.rs:161-178`), needs a writable sub-path handle, and breaks Dolphin's temporary NAND sessions, which move `User/RedirectSession/` onto the target at shutdown.
* `clone` is ignored: a new variant's save repo starts empty (decision 16).

**3DS.** The [Azahar plugin](../plugins/azahar/azahar.ts) mounts the composed `ctrnand` at `/Storage`. For desktop, mount the merged root read-only at `/Azahar/user/load/mods/<base-TID>/` using the 16-digit uppercase application ID. For Android, verify the corresponding `/Storage/load/mods/<base-TID>/` path under the virtual user folder before enabling the capability. Test each backend independently. Leave NAND, SDMC, installed updates and the selected save repo on their existing mounts. Start with loose RomFS replacements. Validate ExeFS, ExHeader and deletion markers separately in phase 4. Keep byte patches such as `code.ips` and `romfs_ext/*.ips` in phase 8.

**Wii U.** Cemu has no SDCafiine support; its file-replacement mechanism is the graphic pack (`rules.txt` + `content/`/`aoc/`). The Cemu plugin mounts the root at `graphicPacks/imported/<id>/`, generates a `rules.txt` (a File binding nested in the `rx` pack tree, allowed by `plan.rs:200-209`) naming the title id, and enables it in `settings.xml`. This works for `.wud/.wux/.wua`, loadiine folders, and installed titles alike. (Cemu's lack of SDCafiine support is from documentation, not source.)

**PS3.** The disc JB overlay sits at `/Game/PS3_GAME/USRDIR` (the plugin mounts JB folders at `/Game`). For disc games with an installed official update in `dev_hdd0/game/<ID>/USRDIR`, RPCS3 loads the update's files over the disc's; such a mod is layered over both. Whether real games write into `dev_hdd0/game/<ID>/USRDIR` (guest-read-only per `impls/ps3/nand.rs:15-23`) is unverified.

**Byte patches** are class 1 formats too (`patch.ips`, `patch.bps`, …), recognised by magic, applied by patching the image. They always create a variant.

| Format | Magic | Checksums | Lazy-overlay capable |
|---|---|---|---|
| IPS | `PATCH`…`EOF` | none | yes |
| IPS32 | `IPS32`…`EEOF` | none | yes |
| UPS | `UPS1` | CRC32 source/target/patch | yes |
| BPS | `BPS1` | CRC32 source/target/patch | yes |
| APS (N64) | `APS10` | cart ID, country and CRC when present | yes |
| APS (GBA) | `APS1` | CRC16 per 64 KiB block | yes |
| PPF 1/2/3 | `PPF10/20/30` | PPF2 mandatory, PPF3 optional 1 KiB block at 0x9320 (BIN) / 0x80A0 (GI) | yes |
| xdelta3/VCDIFF | `D6 C3 C4 00` | per-window Adler32 (optional) | yes |

bsdiff/RUP are out of scope.

### Patch libraries

Use the Rust library APIs in the host patch engine. Keep format detection, base matching, normalization, limits and variant identity in Polymer. The versions below are the releases reviewed for this plan.

| Formats | Selected dependency | Application |
|---|---|---|
| BPS, then UPS, IPS and IPS32 | [formatkit-patch 0.2.5](https://docs.rs/formatkit-patch/0.2.5/formatkit_patch/) · MIT OR Apache-2.0 | Parse once per job. Inspect source requirements before applying. Index copy, literal, XOR and fill ranges. |
| xdelta3 / VCDIFF | [oxidelta 0.1.4](https://docs.rs/oxidelta/0.1.4/oxidelta/) · MIT | Index decoded windows for random access. Enable `adler32` and `lzma-secondary` with default features disabled. Omit the CLI and nonstandard zlib extension. |
| APS for N64 and GBA | In-house Rust | Separate parsers for the two wire formats. Validate cartridge metadata and block checksums. |
| PPF 1, 2 and 3 | In-house Rust | Parse and validate records once. Use the same ordered edits for all disc reads. |

**BPS first.** Use [BpsPatch](https://docs.rs/formatkit-patch/0.2.5/formatkit_patch/bps/struct.BpsPatch.html) to verify the patch CRC at parse time and expose source size and CRC for matching. Verify the actual decoded input even for ZIP entries. Keep source size, source CRC and target CRC checks enabled at application. Index literal runs and copy references. Leave unchanged runs implicit.

**xdelta3.** Decode each window into ADD, RUN and COPY ranges. Resolve references to earlier target bytes on demand and stream each window through its optional Adler-32 check. Reject unsupported secondary compression and oversized windows.

**Acceptance.** Use independent BPS and xdelta3 fixtures with known output digests. Cover malformed lengths, wrong bases, corrupt checksums, overlapping BPS copies, multi-window VCDIFF, LZMA secondary compression, absent Adler-32, cancellation and exhausted budgets. Compare complete output bytes. Failed jobs leave no published image or variant.

### In-house APS and PPF support

Implement both in Polymer. Use `zerocopy` for fixed headers and endian-aware fields where practical. Check all variable lengths, offsets, arithmetic, record counts and declared output sizes against input and job limits before allocating or writing. Never patch the source in place. Keep independent compatibility fixtures for [APS N64](https://github.com/marcrobledo/RomPatcher.js/blob/master/rom-patcher-js/modules/RomPatcher.format.aps_n64.js), [APS GBA](https://github.com/marcrobledo/RomPatcher.js/blob/master/rom-patcher-js/modules/RomPatcher.format.aps_gba.js) and [PPF](https://github.com/marcrobledo/RomPatcher.js/blob/master/rom-patcher-js/modules/RomPatcher.format.ppf.js).

* **APS detection.** `APS10` starts with `APS1`. Validate the full header and record structure for each plausible variant. Use platform hints to narrow candidates and report ambiguity when both interpretations survive. A filename extension alone cannot choose the decoder.
* **N64.** Handle the optional N64 identity header, byte-order expectations, declared image size, literal records and run-length fills. Validate available cartridge, region and header CRC fields against the selected input. Test growth, truncation and overlapping edits in file order.
* **GBA.** Check source and target sizes and interpret 64 KiB XOR records. Validate source and result CRC16 per block, including the format’s final-block padding rules. Reject malformed offsets before subtracting lengths. Include a case where a GBA size byte makes the prefix look like N64.
* **PPF.** Decode version-specific fields, 32-bit offsets for v1/v2 and 64-bit offsets for v3. Validate the v2 input size and block, and the v3 block when enabled, using the image type to select the offset. Consume optional undo bytes separately from forward edits. Exclude a validated FILE_ID.DIZ trailer. Ask for the base when identity evidence is insufficient. For CUE bundles verify the intended data track and preserve the other tracks.
* **One interpretation of edits.** Apply records in file order so later writes win. Resolve overlaps once into non-overlapping ranges for random access. Compare eager output with reads spanning gaps, overlaps, record boundaries and EOF. Validate each patch against the output of the preceding step.

### Class 2: emulator formats (plugins)

#### Keyed asset directories

| Format id | Emulator | Location under emulator user dir | Keyed by | Config switch | Stacking |
|---|---|---|---|---|---|
| `pcsx2.textures` | PCSX2 (and LRPS2) | `textures/<SERIAL>/replacements/`, recursive (PNG/DDS, `<TEX0hash>[-<CLUThash>][-r<W>x<H>]-<bits>[-mipN]`) | serial | `[EmuCore/GS] LoadTextureReplacements` | merge |
| `duckstation.textures` | DuckStation | `textures/<SERIAL>/replacements/`, recursive (png/jpg/webp, `vram-write-*`, `texupload-*`, `texpage-*`), optional `textures/<SERIAL>/config.yaml` | serial | `[TextureReplacements] EnableTextureReplacements`, `EnableVRAMWriteReplacements`, `PreloadTextures`; texture pages need `[GPU] EnableTextureCache` | merge |
| `dolphin.textures` | Dolphin | `Load/Textures/<GameID>/`, recursive, `tex1_*.png/.dds` | GameID (or ID3 prefix) | `GFX.ini [Settings] HiresTextures` | merge |
| `dolphin.graphicmods` | Dolphin | `Load/GraphicMods/**/metadata.json`; per-game state `Config/GraphicMods/<GameID>.json` | GameID | `GFX.ini [Settings] EnableMods` | native (`weight`) |
| `dolphin.dit` | Dolphin | `Load/DynamicInputTextures/<GameID>/` (*.json + PNG) | GameID | — | merge |
| `azahar.textures` | Azahar | `load/textures/<TitleID 016X>/`, recursive, `tex1_*`, optional `pack.json` | title id | `[Utility] custom_textures`, `preload_textures`, `async_custom_loading` | none (`pack.json` hash options are pack-wide) |
| `ppsspp.textures` | PPSSPP | `memstick/PSP/TEXTURES/<GameID>/textures.ini` (hyphenless GameID, e.g. `ULUS10041`) | GameID (`[games]`) | `[Graphics] ReplaceTextures` (per-game, default true) | none |
| `gliden64.textures`, `gliden64.hts`, `gliden64.htc` | RetroArch `mupen64plus_next` | `<system>/Mupen64plus/hires_texture/<ROMNAME>/` (Rice PNG) or `<system>/Mupen64plus/cache/<ROMNAME>_HIRESTEXTURES.hts/.htc` | internal ROM name | core option `mupen64plus-txHiresEnable` | none |
| `cemu.graphicpack` | Cemu | `graphicPacks/imported/<modId>/rules.txt` (+ `content/`, `aoc/`, shaders, `patch_*.asm`/`patches.txt`) | `titleIds=` list | `settings.xml` `<GraphicPack><Entry>` | native (`fsPriority`) |

ares has no N64 texture pack support; N64 packs require the RetroArch `mupen64plus_next` core (see Plugin prerequisites). Cemu packs whose `content/` replaces game files (total conversions) may create a variant; the format sets `variant` per match.

#### Code text (cheats and enhancements)

| Emulator | Bundled sources | User file location | Enable state written by plugin |
|---|---|---|---|
| PCSX2 | `resources/patches.zip`, GameIndex `patches:`/`dynaPatches` | `cheats/<SERIAL>_<CRC>.pnach`; labelled-only `patches/<SERIAL>_<CRC>.pnach` | game ini `[Patches] Enable=`, `[Cheats] Enable=`, `EnableCheats` |
| DuckStation | `resources/patches.zip`, `resources/cheats.zip` | `cheats/<SERIAL>.cht`, `patches/<SERIAL>.cht` | game ini `[Patches]`/`[Cheats] Enable=`, `[Cheats] EnableCheats` |
| Dolphin | `Sys/GameSettings/<id>.ini` | `User/GameSettings/<id>.ini` (`[OnFrame]`, `[Gecko]`, `[ActionReplay]`) | `[*_Enabled]` sections, `[Core] EnableCheats` |
| RPCS3 | `patches/patch.yml`, downloaded from `https://rpcs3.net/compatibility?patch&api=v1&v=1.2` (not bundled) | `patches/<TITLEID>_patch.yml` | `config/patch_config.yml` |
| PPSSPP | `PSP/Cheats/cheat.db`, downloaded via `https://metadata.ppsspp.org/cheats.json` (not bundled; import source) | `PSP/Cheats/<ID>.ini` (CWCheat) | `_C1`/`_C0` in the file, `[General] EnableCheats` |
| Cemu | — | — (code patches only inside graphic packs) | — |

PCSX2's `<CRC>` is PCSX2's ELF CRC (`ElfObject::GetCRC()`, an XOR fold over the boot ELF), not IEEE CRC32 of the image. Nothing computes it today (see Plugin prerequisites).

## Shared descriptor

[ModFormat](../crates/filesystem/polymer-consolestorage/src/installable/mods/format.rs) describes both console and emulator mods. The catalog uses its platform list, stacking policy, storage and variant requirement for both. [Embedded TOML](../crates/filesystem/polymer-consolestorage/src/installable/mods/formats.toml) defines console root markers, ancestor limits, exclusions, accepted paths and platform bindings. A plain RomFS folder stays unbound until a platform selects a compatible descriptor. Rust handlers normalize title IDs, inspect SD launchers, process XML, prepare patches and mount content. Emulator plugins supply their own TOML descriptors. Binary patch parsers keep their own format type.

## Format ids

* Reserve console format IDs in the host (`nsw.`, `wii.`, `3ds.`, `wiiu.`, `ps3.`) and `polymer.` for byte patches.
* Emulator format IDs identify a file convention. Any emulator implementing the convention can declare it. The registry rejects incompatible declarations of the same ID and accepts identical ones.

## Plugin API

### Emulator format descriptors

Declare support in `plugin.toml`. The package loader resolves paths in both unpacked plugins and signed archives. Discovery runs during registration without starting JavaScript.

```toml
[emulator]
mod-formats = ["mods/*.toml"]
console-mods = ["wii.sd", "wii.riivolution"]
```

Each matching file contains one descriptor. For example, [gliden64.hts.toml](../plugins/retroarch/mods/gliden64.hts.toml) contains

```toml
id = "gliden64.hts"
version = 1
platforms = ["NINTENDO_N64"]
marker = ".hts"
layout = "(?i)/([^/]+)_HIRESTEXTURES\\.hts$"
stack = "none"
storage = "file"
group = "gliden64.textures"
```

The first layout capture supplies the target. Host matching checks serial, title ID and internal ROM name. A mod may arrive before its game. `marker` selects a directory, a required file or a file suffix. `evidence` requires a matching child filename. `targets` extracts multiple targets from a marker file. `key` groups replacement files for merging.

* Default `storage = "manifest"` seals imported files in the object store.
* `storage = "file"` uses a context-free file depot. Polymer records the original path and streaming BLAKE3 digest. Launch checks the digest and mounts the original file read-only. Reimporting an identical file at another location adds a fallback source.
* `stack = "none"` allows one pack. An optional `group` extends mutual exclusion across formats. The GLideN64 group covers Rice folders, HTS and HTC.
* `stack = "merge"` combines replacement trees. `native` leaves ordering to the emulator and `codes` provides inputs for the plugin’s code listing API.

Each declaring plugin receives compatible mods at launch. The registry uses the first plugin ID in lexical order when a single provider is needed for a shared declaration.

### Launch

`onLaunch` receives `args.mods` and `args.codes`, alongside `args.addons`. Both classes share `args.mods`; there is one entry per format, holding that format's whole stack:

```ts
type LaunchMod = EmulatorLaunchMod | ConsoleLaunchMod;
type LaunchPack = { id: string, options: Record<string, unknown> };   // bottom to top

type EmulatorLaunchMod = {
  class: "emulator", format: string,
} & (
  | { mode: "none" | "merge", packs: LaunchPack[], root: ReadonlyDirectory | FileEntry }
  | { mode: "native", packs: Array<LaunchPack & { root: ReadonlyDirectory }> }
);

type ConsoleMeta = {
  "wii.sd": { entrypoint: string | null, capacity: number },
  "wii.riivolution": { xml: string[], gameId: string, options: Record<string, unknown> },
  "3ds.layeredfs": { titleId: string },
  "nsw.layeredfs": { titleId: string },
  "wiiu.sdcafiine": { titleId: string },
  "ps3.usrdir": { titleId: string },
};
type ConsoleModFormat = keyof ConsoleMeta;
type ConsoleLaunchMod = { [F in ConsoleModFormat]: {
  class: "console", format: F, packs: LaunchPack[],
  root: ReadonlyDirectory,
  meta: ConsoleMeta[F],
} }[ConsoleModFormat];
```

* Required steps precede optional bindings. Merge-by-path formats produce a single root. Each Riivolution pack keeps its own directory and only compatible definitions reach Dolphin. SD launcher packs and Riivolution share the `wii.boot` exclusion group. Plain SD files may accompany either boot strategy.
* The frontend excludes emulators missing any required variant step. Before preparing achievements, taking quick resume state or opening storage, the host independently validates every step against the selected plugin's `console-mods` and `modFormats`. Reject an incompatible launch with the missing format IDs. Host-applied byte patches need no plugin declaration. Omit unsupported optional bindings and show them as inactive for that emulator.
* Resolve the required steps and enabled bindings from one stack revision. For native emulator stacks, register and lease one root per pack in bottom-to-top order. Cemu mounts each pack separately with its own generated priority. Dolphin assigns each graphics mod its weight.
* Compute hardcore eligibility from the required steps before filtering optional bindings and codes. A blocked required step forces hardcore off for the launch. Every required step must still be applied.

```ts
for (const mod of args.mods) {
  if (mod.class === "console" && mod.format === "3ds.layeredfs")
    fs.mount(`/Azahar/user/load/mods/${mod.meta.titleId}`, mod.root, { mode: "rx" });
}
```

Dolphin mounts `args.storage.sd` at `sd.raw` and reads the composed card capacity. If `mod.entrypoint` is present Dolphin sets the original disc as its default ISO and boots that path from the read-only card directory. For Riivolution it creates a game mod descriptor from the filtered XML definitions and selected options.

Prepare the trusted snapshot in `FrontendServices::invoke_plugin` before resume lookup. Resolve capabilities and hardcore policy before opening storage. Check update constraints after the selected device supplies its installed content. Use the same snapshot for invocation and keep its leases alive until teardown.

### Resource plumbing

**Launch.** Extend the file add-on precedent in `polymer-pluginhost/emulator/adapter.rs`. The adapter already replaces internal sources with host-created read-only files. Register leased directory resources through the same invocation boundary. A mod tree is a readable resource with no write authority. It is never a save device.

1. **Rust.** `FilesystemOptions` gains `mods: Vec<(ModResourceId, ResourceFactory<dyn Volume>)>`: for class 2 a `ManifestVolume`; for class 1 the merged layers (plus the generated Riivolution XML layer). They are registered as tree resources with `rx` permissions (`resource_entries`/`mount_entry` require execute), never added to the storage table, so they cannot appear in `args.storage`. Acquire leases with the binding snapshot or revalidate that snapshot under the store lock. Hand the leases to the factories in `launch_storage` and hold them through use.
2. **Adapter.** Replace internal stack or pack references with the registered directory descriptions during trusted argument binding. Reject unknown resource IDs. Avoid a second public resource lookup operation.
3. **JS bootstrap.** `00_emulator.js` wraps each description into a `ReadonlyDirectory` and replaces the `{ id }` descriptors in `args.mods` with frozen objects carrying `root` on the stack or on each native `packs[]` entry, before `onLaunch` runs.
4. **Plugin.** `fs.mount(target, mod.root, { mode: "rx" })` uses the existing `MountSource::Entry` path (`filesystem/mount.rs:62-70`). A directory can be mounted more than once and read directly.

**Non-launch calls** (`identify`, `configure`, `listCodes`) are new work at three layers: `invoke_generic` always builds `worker_options(plugin, BTreeMap::new(), None)` (`runtime/mod.rs:611-613`), and `invoke_export` binds only digest tokens and grants (`runtime/worker.rs:257-268`). `InvokeOptions` gains call-scoped tree resources, `FilesystemOptions` registers them, and `bindArguments` in `00_invocation.js` swaps their descriptors for `ReadonlyDirectory` handles. `CodeListArgs.game` needs Rust digest registration (`DigestState::arguments` registers only a top-level package and `launchSet[*].package`, `digest/ops.rs:15-25,46-61`) as well as JS wrapping.

## Consolestorage work (class 1)

All of this is console-level; none of it names an emulator.

1. **Read-only mod layers where the guest cannot write (PS3 HDD).** `ComposedStorage` is partition-by-claim: `owner()` is the first layer that claims a path and every write routes to it (`storage/composed/mod.rs:241-347,410`); there is no copy-up or persistent whiteout. A public `ModLayer` (manifest-backed; claims manifest paths, directories that exist only in the mod, descendants of directories a `.stub` hides, and `.stub` targets; returns NotFound for stubs; refuses writes) is therefore only composed where the guest cannot write: `dev_hdd0/game/<ID>/USRDIR` is `READ_EXECUTE` to the guest (`impls/ps3/nand.rs:15-23`).
   * `ComposedLayer` (`storage/mod.rs:29`), its constructors (`composed/layer.rs:9,25,33`), and `ComposedStorage::with_layers` (`composed/mod.rs:37`) are `pub(crate)`; the only public constructor is `recover` (`composed/recovery.rs:8`).
   * `CanonicalNand::compose` prepares keys and saves before shared composition. Preserve those hooks and audit the actual mounted-title claim order before adding PS3 overlays. A console loader reading a separate mod tree, including the Switch example, needs no new NAND layer.
   * `COMPOSED_RENAME.md` mentions a public constructor that no longer exists (paragraphs around lines 13 and 17); correct it with this work.
2. **Wii memory card device (`sd`).**
   * Save profiles use the existing memory card storage kind. The primary Wii device remains the NAND. A selected SD card works independently of mods. When a layer needs an SD device, use the ordinary default or the variant’s keyed selection.
   * Compose the immutable SD layers first. Apply the selected profile’s saved files and deletions above them. Changing a variant or its optional bindings changes the next composition without writing to save storage.
   * The directory used to boot a DOL or ELF and the FAT view use the same launch snapshot. Save edits to a launcher therefore remain visible after a pack update.
3. **Raw FAT view.**
   * Dolphin mounts `args.storage.sd` at `sd.raw` with folder synchronization disabled. The sparse FAT image maps payload blocks back to their source files and copies up blocks on write.
   * Preserve the layout, original file references and profile deletion set for recovery. Compare final FAT files against the mount snapshot. Save changed files, remove deleted save files and record deletions of lower files. Finish pending recovery before mounting a new stack.
   * SD launcher variants disable quick resume and save states.
4. **FAT image ingest.** A FAT reader unpacks a shipped `sd.raw` into the pack tree, shared with the raw view.
5. **Keyed volumes for every kind.** A volume lives at `PlatformRepository::volume(kind, id)` for any ID; only `ConsoleStorageManager::create` picks a random UUIDv7 (`polymer-library/src/storage.rs:112-134`). `open_battery` (`:137-156`) already opens or creates a volume at a caller-derived ID. It generalizes to an `open_keyed(kind, platform, id, label)` for every kind, including `sdcard`.
   * `oldest()` picks the platform default as the lowest ID of a kind (`storage.rs:274-276`), used by `default_volume`/`default_selection`. Filter by persisted ownership for both deterministic and additional named variant profiles. UUID version alone cannot distinguish a named variant profile from a normal one.

## Ingest

### Placement in the import chain

`LibraryImport` currently handles keys through `ConsoleStorage::read_key_file`, probes platform installables, and delegates game identification to `LibraryPackages::identify`. The latter uses `Ingestor::identify` and then `FileTitle::locate` for supported packages. Keep all of those outcomes, including add-on-only results with no games. Classify recognized packs at the shared import boundary before an ordinary game fallback can consume their contents. Use the same classification for manual import and source discovery.

* Every unrecognized `.zip/.7z/.rar` is a firmware candidate, so `install_bios` hashes the whole archive with SHA-256 and MD5 inside `LibraryBackend::mutate`'s exclusive lock (`firmware/bios.rs:24-34,63-73`). BIOS matching gains a size cap (no consolespec BIOS exceeds it), checked before hashing.
* Return a typed `LibraryError::Unrecognized` with the original diagnostic for an unknown directory and for an unknown file after firmware probing finds no match. Keep I/O, database, firmware and corrupt descriptor errors distinct. `firmware_candidate()` includes gumshoe `InvalidData`, so preserve its original diagnostic if no fallback accepts the input.
* `Importer::identify` must inspect the actor result before `Importer::call` converts it to `JobsError` (`jobs/import.rs:387-398`). Preserve the typed no-match through the existing `identifying` wait and retry. After that barrier, classify the path outside the actor and persist the winning result before completing the identify step. Mark the step failed only if identification ultimately fails. Keep child job IDs for retries. Try the following classifiers in order.
  1. Softpatch magic. On a match, start a child variant job.
  2. Reuse the console probe result for directory trees. An explicit console layout with a valid manifest or recognized launcher can claim a container before generic game detection. A bare `romfs` or `exefs` directory alone is insufficient to override a recognized game.
  3. Class 2 markers. Await `exports()` for every emulator plugin first, since plugins load in fire-and-forget tasks at startup (`frontend/mod.rs:308-313`). Concurrent imports await the same load result per plugin and elect only after every provider has settled. Today `get_or_try_init` leaves `loaded` unset on error and `exports()` reruns a worker per call (`polymer-pluginhost/runtime/mod.rs:101-119,355-375`), so `PluginLifecycle` gains a cell that stores the settled result, success or failure, for the plugin's lifetime; this is lifecycle state, not a separate registry. A provider that does not settle within a fixed timeout is skipped for that import and logged, so a hung plugin never blocks imports. A plugin whose `exports()` fails is logged and skipped. On a match, start a child mod import job, the same way installs are started (`jobs/import.rs:173-204`).
  4. No match: the original error.
* `Importer` has no plugin runtime (`jobs/import.rs:21-28`) and `JobService::start(store, storage, library, catalog)` (`jobs/mod.rs:185-190`) gains `PluginRuntimeHandle` and `Directories`.
* Probe explicit console layouts once per input stamp before descending into a directory. Propagate the consumed subtree so a launcher inside a recognized pack is not separately imported. Keep ambiguous inputs for the normal game pipeline. Use the typed no-match for the final plugin fallback. Do not run plugin callbacks inside the library mutation lock or in scraping.
* A patch dropped together with its base ROM waits on the existing `identifying` counter.
* For zipped base games, use the bounded single-entry ZIP reader in `polymer-unarchive`. Mod imports never extract an archive.

### Mod import job

1. **Unpack** into `<storage>/mods/staging/<job id>/` with `ExtractOptions { strip_root: false }` and the caps above. Preserve `romfs/`, `USRDIR/`, title IDs and wrapper directories until classification. Unpack FAT images into the same layout.
2. **Identify**: class 1 formats in Rust; class 2 formats by invoking `identify` once on the elected plugin, through a new `PluginRuntimeHandle::identify_mod` in `crates/runtime/polymer-pluginhost/runtime/mods.rs`, modelled on `runtime/platform/updates.rs`.
3. **Validate** each logical root. Accept `.` for the staged tree itself or a confined relative directory, validating each component and rejecting traversal and links. For `Wrapper/luma/titles/<TID>/romfs/`, capture the title ID and select the directory containing `romfs/`. Resolve all matches before moving any subtree. Resolve ambiguous claims before sealing so no selected root is moved twice.
4. **Seal** each match: write the sorted manifest (relative path, size, blake3), rename the subtree to `packs/<manifest hash>/`, then write `packs/<hash>.manifest` last as the commit marker. Dedupe only against packs that have a manifest.
5. **Record** `mods` rows, then bindings (see Matching). Unresolved matches stay as unbound mods.

### Matching

* Store indexed target hints alongside format-specific matchers. Use `(platform, canonical title)` for title-based content using the layout that implements `addon_title`. For a manifest, parse its target into the same logical package identity before normalization. Continue supporting normalized serial, internal name, disc and decoded ROM checksums for games without a canonical title. Only explicit user actions or validated, unambiguous matches create bindings. Never select an arbitrary release by row order.
* Match in both directions on pack import and on base creation or re-identification. Query indexed hints and verify exact constraints before activation. Automatic matching excludes synthetic variants as candidate bases. Explicit bindings may target a variant.
* Unbound mods are the single pending state. A `"*"` target, an ambiguous format claim (PS1 and PS2 share `SLUS-` serials), a Wii SD launcher with no disc id, or an IPS/PPF1 patch with no identity is recorded as an unbound mod for the UI to resolve. No job waits on user input.
* A class 1 match creates a variant by default; the user can instead bind it to an existing game or variant without creating one (e.g. a CTGP-R track add-on on the CTGP-R variant).
* A new binding for an unstacked format is created disabled if another pack is already enabled for that game. Appends use `COALESCE(MAX(position), -1) + 1`.

### Softpatch matching

* Phase 1 bases: uncompressed images and zip archives containing a single ROM (decoded through `polymer-unarchive`). CHD, RVZ, CSO, 7z, and multi-file archives are rejected for patching.
* The library stores neither CRC32 nor uncompressed length (`schema.rs:2-14`; `LaunchableUri::length()` stats the container). For BPS/UPS, candidates are filtered by platform, then by the source size from the patch header, then by CRC32. A zip's central directory records each entry's CRC32 and uncompressed size, so zipped bases match without decompression; uncompressed bases are hashed. This runs in the job, never in the actor.
* PPF2 requires the size and 1 KiB validation block. PPF3 checks the block only when present. Neither a partial block match nor the application filename uniquely identifies a dump. For xdelta3, treat the application-header filename as a hint only. Never open a path supplied by the patch. A window’s optional Adler-32 covers decoded output. A passing first window cannot establish source identity. Prefer a known source digest. Otherwise require explicit selection when ambiguous or lacking verification, and verify every available checksum through the final window before publication.
* IPS/PPF1: unbound until the user picks the base.
* Dump normalization (N64 z64/v64/n64 byte order, SNES 512-byte copier header) is an impl on a type, not free functions.

## Store

```
<storage>/mods/                                  (Directories::storage())
  packs/<manifest-blake3>/                       sealed read-only pack tree
  packs/<manifest-blake3>.manifest               commit marker + file list
  patches/<file-blake3>                          byte patches stored as-is
  staging/<job id>/                              ingest workspace
  trash/                                         GC staging
<cache>/.polymer/cache/mods/merged/<game>/<format hash>.index  persisted merge indices
```

* **GC** deletes store objects that no `mods` row references. `mods` rows are deleted only by explicit user removal (decision 3). Pack updates keep the old row, which gives rollback.
* A GC scan only nominates candidates. Serialize the final check of catalog references, leases and durable job pins with publication, deduplication and lease acquisition for that hash. Acquire a read lease while resolving the binding or revalidate it under the same lock before use. Keep import protection from publication through catalog commit. Pending SD jobs pin inputs across restarts.
* With the hash locked, withdraw the manifest first and then move the unmarked tree into a unique trash location. For a single-file patch, rename the file directly. Purge trash separately. Before admitting readers after a crash, discard incomplete unmarked trees and finish trash cleanup. A committed marker must never point to missing data.
* Hold the base reader and patch layers through teardown. Save volumes are outside mod GC.
* Staging directories are swept at startup unless their job is resumable.
* Manifests on disk are untrusted: each relative path is validated with `VfsComponent::new`, and host paths are always derived as `packs/<hash>/<rel>`, never stored.
* Packs mount read-only. Anything an emulator derives from a pack (texture dumps, GLideN64 `.hts`, Dolphin texture cache) goes to a persistent per-game plugin cache, never into the pack. Anything a game writes goes to the variant's storage.

## Variants

A variant is a library game derived from a base game plus an ordered chain of variant-defining mods: byte patches, class 1 mods (by default), and class 2 matches that set `variant`.

### Identity

* A variant root has its own `binaries` row with `parent_binary_id = NULL`, so `game_titles` lists it separately. A variant is never the base of another variant.
* **ID**. Allocate a UUIDv7 per variant disc and retain it through base re-identification. `UNIQUE (base_binary_id, chain_blake3)` deduplicates equivalent chains independently of the UUID.
* **Chain hash**. Hash a versioned, ordered array of `(format, content_blake3, options)` for all defining steps with BLAKE3. Use canonical JSON with sorted object keys, preserve array order, normalize absent options to `{}` and encode digests as lowercase hex. Exclude labels, database IDs and optional bindings.
* `blake3`: byte-patched variants store the patched image's digest under the same `PackageBinary` semantics gumshoe uses at import; overlay-only variants store the base's. The multi-disc quick resume key includes every disc’s effective identity.
* The variant keeps the base's `serial`/`title_id` (memory card inference, Dolphin GameID, matching).
* **`disc_parent`** (`catalog/identity.rs:31-70`) takes any root on the platform with a serial and has no `ORDER BY` (`:47-51`), so today a later base disc 2 could be parented to a variant nondeterministically. It changes to exclude variant binaries and order deterministically.
* **Multi-disc**: each disc is a `variants` row with its own base disc and steps (separate PPF/xdelta per disc); disc N's `binaries.parent_binary_id` is the variant's disc 1, set explicitly. Deleting any base disc deletes the whole variant.
* **Launchables**: a variant has a synthetic launchable `variant://<id>` (a new scheme in `LaunchableUri`'s `FromStr`/`url()`; `launchables.path` is UNIQUE TEXT).
* **Resolution** of `LaunchableUri::Variant`:
  * Mount byte patches at the original filename or the inner ROM name for a single-ROM ZIP. The virtual file reports the final size.
  * Validate each step against its input view. Stream the final BLAKE3 digest in bounded chunks for cartridge variants and check it again at launch.
  * Resolve CUE/BIN tracks from the base launchable manifest and preserve track lengths.
  * Resolve the physical base once and pass it to storage, content, artifact and update discovery. Keep the synthetic URI for the catalog and configuration. Exclude synthetic rows from source scans and automatic disc matching. Do not expose the variant as a second installed application or run a second firmware or update check.
* **Title**: `meta.title` seeded from the mod's `meta.name` with a `source` value that sorts first in `titles.rs:24` (which orders by `metadata.source`). `ScrapingEngine` skips serial-keyed scrapers for variants; hash-keyed scrapers still run.

### Saves and quick resume

* **Save key.** `blake3("polymer:variant-save:v1", platform, base save identity, lineage₁ … lineageₙ)`, where the base save identity is `BatteryIdentitySource::from_package` (private today, `impls/battery/mod.rs:57`; made `pub`) of base disc 1 (title id, else serial, else binary digest; `impls/battery/mod.rs:50-75`) and the lineages are the variant's defining steps in order. Exclude exact pack contents and step options. Preserve the stored key on updates, option changes and base re-identification.
* **Volumes.** Generalize the battery identity pattern to keyed volumes. Derive the default per-device volume ID from the variant save key and device name. Additional named profiles have persistent volume IDs associated with that namespace. Record ownership independently of the live variant so those profiles survive deletion. Each device the variant owns (battery, card, save repo, Wii SD or PSP `ms0`) opens empty on first use. Pair it with the selected system NAND or the NAND containing the installed game. Preserve native depot IDs and account metadata inside each volume.
* Deleting a volume in storage management starts that variant fresh on its next launch. Enforce one live variant root per `save_key` across the catalog. Distinct chain hashes can share a lineage and save key. On a collision, report the existing variant and offer replacement where compatible. Never silently create a second writer.
* PSP: PPSSPP mounts the `ms0` device (`args.storage.ms0`, `plugins/ppsspp/ppsspp.ts:160-166`, committed in d9cf917b); PSP variants key it like any other device.
* Quick resume uses the combined fingerprint described above. Extend the existing `QuickResume::key` content input instead of inventing a second key path. Use the ordered chain identity for each disc. SD variants disable both quick resume and save states.
* Cosmetic packs and cheat toggles leave the save namespace unchanged. Treat a pack that changes executable or state compatibility as a defining step. Keep the prior cosmetic resume policy for packs explicitly classified as safe.
* **Launch-time profile selection stays.** Keep `SaveLibrary.capabilities` and `SaveLibrary.launchStorage` as the shared frontend entry points for Horizon, Orbis and Slot1. Add variant context for listing eligible profiles and creating another scoped profile. Preserve explicit choices and fail visibly on a missing or foreign selection. The runtime resolves the root even when starting on disc two, validates ownership, fills only missing variant defaults before artifact selection and keeps the NAND required by the physical base. Exclude keyed volumes from ordinary automatic defaults.
* Keyed volumes are labelled with the variant and device when created, e.g. `Project+ — Wii Saves` and `Project+ — SD Card`. No startup sweep, reconciliation or failed-job cleanup may delete save volumes; a volume whose variant is gone stays in storage management and is reused if the variant returns.

### Updates to variant-defining mods

Accepting a pack update by `lineage` or changing a step's options updates the variant in place: the same `binaries` row, UUID, `variant://` launchable, title, artwork, metadata, achievements data, bindings and toggles. In one catalog transaction rewrite `variant_steps`, `variants.chain_blake3` and `binaries.blake3`; the save key is unchanged. Deleting and reinserting the row is not allowed, because `binaries` deletion cascades to `launchables`, `metadata`, `game_titles` and achievements (`games/schema.rs:17,59,102,109`). Reject a collision with an existing `(base_binary_id, chain_blake3)` before writing.

### RetroAchievements

* At launch, emulators hash what they read through the VFS, which is already patched.
* At scrape time, hash variants through a seekable overlay when gumshoe can read it. Otherwise leave them ineligible for hardcore mode. Class 1 file replacements remain ineligible.
* Before quick resume, `PreparedAchievements::prepare` computes `effective_hardcore = account_hardcore && launch_eligible` once. Pass `retroAchievements: Readonly<{ host: string, hardcore: boolean }> | null` through `packages/plugin-api/src/api.d.ts` and the launch arguments. Keep `null` when achievements are inactive. Use the same effective value for quick resume, save states, mod and code filtering, and emulator configuration. The separate SD restriction still applies.
* PCSX2, DuckStation, Dolphin, PPSSPP, RetroArch and Flycast read `args.retroAchievements.hardcore` instead of `account.options.hardcore`. Credentials still supply the username and token. Never change the stored preference.

### Deletion

Explicit, not a trigger. A `GameCatalog::delete_variants(base)` method, inside the caller's transaction, deletes every variant whose base is any disc of the deleted game (by the variant's root, children first) and returns what it deleted. It is called only from deliberate paths:

* `delete_game` and `remove_launchable` (`catalog/mod.rs:468-542`) when they delete a base binary;
* `remove_source` (`games/catalog/sources.rs:134`, via `prune_roots` `:383`);
* `LaunchablesAdd`'s replacement of a launchable (`library/api/games.rs:178-188`) only if the user confirmed it.

Implicit paths skip a binary that is the base of a variant and keep its row:

* `retain_artifacts`/`reconcile_storage` (`catalog/artifacts.rs:48-60,98`, called at startup from `library/mod.rs:79` and from `consolestorage/operations.rs:55,179`, `volumes.rs:90`), which deletes every artifact launchable on a missing volume;
* the re-identify cleanup (`catalog/mod.rs:424-433`);
* source `forget` during rescans (`games/catalog/sources.rs:213`; runtime `sources/reconcile.rs:362`). `sources/reconcile.rs:173` calls `forget(path, None)` only when no stored source covers the path, i.e. after `remove_source` already deleted those rows (and their variants); it is cleanup and skips variant bases like the others.

`variants.base_binary_id` is `ON DELETE RESTRICT`, so a path that misses the check fails instead of orphaning a variant.

`retain_artifacts` (`games/catalog/artifacts.rs:91-98`) and `forget` (`games/catalog/sources.rs:213-235`) delete launchables first and then call `prune_roots` (`:383`), which is shared with the deliberate `remove_source`; `prune_roots` gains a mode flag. A base kept only because it has variants ends with zero launchables. The library shows it as missing, and its variants as unlaunchable with "base missing". It is pruned when its last variant is deleted. Re-adding the file restores it, since binary ids are deterministic (UUIDv5).

* Mods used by deleted variants become unbound (decision 3). Removing a mod that is in a variant chain is refused by `variant_steps.mod_id ON DELETE RESTRICT`; the UI offers to delete those variants first.
* `referenced_objects` (`catalog/objects.rs:180-203`) runs before the delete for one parent id (`catalog/mod.rs:499,529`, `sources.rs:399`), and `GamesDelete`/`LaunchablesDelete` publish nothing (`games.rs:101-113,197-213`). The deleted variants returned by `delete_variants` are added to object collection and to a `LibraryContentChanged` publication.
* Re-identification preserves each variant UUID. When `catalog/mod.rs` reassigns a launchable, enforce `base_launchable_id IS NULL` or the selected launchable belongs to `base_binary_id` in the same transaction. If the old binary survives, clear any selection that moved away and resolve a compatible alternative before launch. Report a missing base if none exists.
* If the old binary would otherwise be deleted, transfer its variant references per disc before deletion and move root bindings and toggles only for roots. Keep existing destination bindings and toggles on duplicate keys. If `(base_binary_id, chain_blake3)` would collide, abort the reassignment transaction and report both variants. Never silently merge their saves. Revalidate patch source checksums during overlay preparation and report a changed base on mismatch.
* Preserve save volumes through deletion of a variant, base game, launchable or source (decision 17).
* Turso 0.8.1 enforces composite FKs on insert, update, delete, and cascade, provided the parent's UNIQUE index lists columns in the FK's order (`translate/fkeys.rs`, `schema.rs:2435-2540` in `turso_core-0.8.1`, read only). `UNIQUE (id, format)` with `REFERENCES mods(id, format)` qualifies. An integration test in `polymer-library/tests/` pins the FK and RESTRICT behaviour the design relies on.

## Library schema

Added to `crates/runtime/polymer-library/src/games/schema.rs`. Pre-release: collapse into the current schema version, no migration code in the app; do a one-time migration of test databases.

Mods and toggles bind to a **game**: a root binary (`COALESCE(parent_binary_id, id)`), the key `game_titles.root_binary_id` uses. A variant is its own root.

```sql
CREATE TABLE IF NOT EXISTS mods (
    id BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    lineage BLOB NOT NULL CHECK (length(lineage) = 16),
    format TEXT NOT NULL CHECK (length(format) > 0),
    content_blake3 BLOB NOT NULL CHECK (length(content_blake3) = 32),
    name TEXT NOT NULL CHECK (length(name) > 0),
    author TEXT,
    version TEXT,
    description TEXT,
    targets_json TEXT NOT NULL,
    platforms_json TEXT,
    meta_json TEXT,
    byte_length INTEGER NOT NULL CHECK (byte_length >= 0),
    added_at INTEGER NOT NULL,
    UNIQUE (format, content_blake3),
    UNIQUE (id, format)
) STRICT;
CREATE INDEX IF NOT EXISTS mods_lineage ON mods(lineage);

CREATE TABLE IF NOT EXISTS mod_bindings (
    root_binary_id BLOB NOT NULL REFERENCES binaries(id) ON DELETE CASCADE,
    mod_id BLOB NOT NULL,
    format TEXT NOT NULL CHECK (length(format) > 0),
    position INTEGER NOT NULL CHECK (position >= 0),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    options_json TEXT,
    PRIMARY KEY (root_binary_id, mod_id),
    UNIQUE (root_binary_id, format, position),
    FOREIGN KEY (mod_id, format) REFERENCES mods(id, format) ON DELETE CASCADE
) STRICT;
CREATE INDEX IF NOT EXISTS mod_bindings_mod ON mod_bindings(mod_id);

CREATE TABLE IF NOT EXISTS variants (
    binary_id BLOB PRIMARY KEY NOT NULL REFERENCES binaries(id) ON DELETE CASCADE,
    base_binary_id BLOB NOT NULL REFERENCES binaries(id) ON DELETE RESTRICT,
    base_launchable_id BLOB REFERENCES launchables(id) ON DELETE SET NULL,
    chain_blake3 BLOB NOT NULL CHECK (length(chain_blake3) = 32),
    save_key BLOB UNIQUE CHECK (save_key IS NULL OR length(save_key) = 32),
    rom_filename TEXT,
    CHECK (binary_id != base_binary_id),
    UNIQUE (base_binary_id, chain_blake3)
) STRICT;
CREATE INDEX IF NOT EXISTS variants_base ON variants(base_binary_id);

CREATE TABLE IF NOT EXISTS variant_steps (
    binary_id BLOB NOT NULL REFERENCES variants(binary_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    mod_id BLOB NOT NULL REFERENCES mods(id) ON DELETE RESTRICT,
    options_json TEXT,
    PRIMARY KEY (binary_id, position)
) STRICT;
CREATE INDEX IF NOT EXISTS variant_steps_mod ON variant_steps(mod_id);

CREATE TABLE IF NOT EXISTS code_toggles (
    root_binary_id BLOB NOT NULL REFERENCES binaries(id) ON DELETE CASCADE,
    format TEXT NOT NULL CHECK (length(format) > 0),
    source_id TEXT NOT NULL CHECK (length(source_id) > 0),
    code_id TEXT NOT NULL CHECK (length(code_id) > 0),
    value_json TEXT,
    PRIMARY KEY (root_binary_id, format, source_id, code_id)
) STRICT;

CREATE TABLE IF NOT EXISTS code_listings (
    root_binary_id BLOB NOT NULL REFERENCES binaries(id) ON DELETE CASCADE,
    format TEXT NOT NULL CHECK (length(format) > 0),
    plugin TEXT NOT NULL CHECK (length(plugin) > 0),
    revision TEXT NOT NULL,
    entries_json TEXT NOT NULL,
    PRIMARY KEY (root_binary_id, format, plugin)
) STRICT;
```

* Add an indexed `mod_targets` projection keyed by platform, matcher kind, normalized value and mod ID. `targets_json` keeps the full conditions. Maintain both in one catalog transaction. Never make mod membership depend on a live `package_addons` row.
* Add a durable, monotonically increasing stack revision per root and a per-format index recording its input revision and hash. Increment in the same transaction as relevant step, option, binding or order changes. Keep the selected update and plugin generation as separately revalidated inputs. Persist keyed volume ownership with storage metadata outside binary deletion cascades.
* **`mods`**: one row per sealed pack, code file, or byte patch. `content_blake3` is the manifest hash for packs and the file hash for patches; the store path derives from it and the format. `mod_packs.entrypoint` stores the optional launcher path. `lineage` links versions of the same pack and is part of variant save keys, so it is deterministic: `UUIDv8(blake3(format, normalized name))`. Targets are excluded (the base save identity is already in the save key, and an update that adds a region must keep its lineage). The name source is fixed per format: `meta.name` from `identify` for packs; for byte patches, the patch file stem with trailing version tokens (`v1.1`, `(1.0)`, `rev2`) removed and case folded. When a new import's derived lineage matches an existing mod with different content, ask whether it is an update of that mod or a different hack; a different hack gets a fresh random lineage. The user can also mark any import as an update of an existing mod, which copies that mod's lineage. Removing and re-importing a pack keeps its lineage.
* **`mod_bindings`**: a game's stack per format, ordered by `position`. Reordering deletes and reinserts the rows of one (game, format) in a transaction, as `metadata` ordinals do.
* **`variants` / `variant_steps`**: `variant_steps.options_json` holds per-step choices (Riivolution options, Cemu presets). Require `save_key` on disc 1 only and `NULL` on child discs in the catalog transaction. Preserve the root key during re-identification, including when the base falls back to a digest.
* **`code_toggles`** keys each enabled code by game, format, source and code ID. `mod:<uuid>` is shared across compatible plugins, `bundled:<plugin>` belongs to one emulator, and `database:<id>` is shared only by providers explicitly using the same database identity.
* **`code_listings`**: per (game, format, launching plugin), because bundled databases differ per emulator. `revision` combines the plugin version, the format `version`, the emulator runtime generation, downloaded database hashes (`patch.yml`, `cheat.db`), and the source IDs and manifest hashes of the game's enabled code mods.

## Stacking

A game's stack for a format is its variant chain steps for that format (bottom, fixed) followed by its `mod_bindings` rows for that format, ordered by `position`.

* **none (default)**: at most one enabled pack per (game, format). Used by PPSSPP textures, GLideN64, and Azahar textures.
* **merge (class 2)**: the host builds a key map over the stack's manifests. For each key, the highest-positioned pack contributes all of its files with that key, so mip levels stay with their base texture. Other packs' files with that key are dropped.
  * Persist the index per (game, format) with the revision it was built from. Include the ordered defining steps, enabled bindings, options, content hashes and format version in that revision. Build from a single snapshot. Publish atomically only if the revision is still current. Discard a stale build instead of relabelling it. A launch must retry if its captured stack and the available index disagree. Existing launches retain their leased snapshot.
  * Override counts are exposed to the UI.
  * A higher `.stub` hides lower files with the same path; the stub itself is not served.
* **merge (class 1)**: by path, highest position wins, `.stub` hides; no key index.
* **Device layers** (`wii.sd`) merge by path. The selected card profile overrides those files and retains game edits across pack changes.
* **native**: the plugin expresses order in emulator terms:
  * Cemu user packs: a served `rules.txt` with `fsPriority` rewritten from position (keeping the original `rules.txt` filename casing for macOS).
  * Dolphin graphics mods: `weight`.
  * Riivolution: `patches[]` order in the generated descriptor.
* **variant chains**: ordered application. A chain is offered only if each BPS/UPS source CRC equals the previous step's target CRC. IPS/PPF1 steps are allowed but marked unverified.

### Declarative key viability

Each texture format's naming is a regular grammar, so a regex with a `key` group expresses it:

| Format | Key (`key` group) | Dropped from key |
|---|---|---|
| `pcsx2.textures` | `<TEX0>[-<CLUT>][-r<W>x<H>]-<bits>` | `-mipN`, extension |
| `duckstation.textures` | full stem (`vram-write-…`, `texupload-…`, `texpage-…`) | extension |
| `dolphin.textures` | `tex1_<W>x<H>[_m]_<hash>[_<tlut>\|_$]_<fmt>` or `efb1_…` | `_mipN`, `_arb`, extension |
| `dolphin.dit` | relative path | — |

Status: designed, not yet tested against real packs. Before Phase 3, run each pattern over real pack listings and over the emulator's own filename parser (PCSX2 `GSTextureReplacements.cpp`, DuckStation `gpu_hw_texture_cache.cpp`, Dolphin `HiresTextures.cpp`) and adjust; the Dolphin grammar above is from documentation, not source. Known limit: Dolphin's `_$` wildcard-TLUT name and an exact-TLUT name for the same texture produce different keys, so both survive a merge and Dolphin's own preference decides between them.

A file whose name does not match (e.g. `config.yaml`, `<GameID>.txt`) keys on its path. A DuckStation `config.yaml` therefore comes from the highest pack only. Its `Aliases` may name files from lower packs that lost their key; such aliases fail to resolve in DuckStation and are ignored. Regex over 100k names is milliseconds, so keys are computed when building the index, not stored at seal time.

## VFS work

1. **`PatchedFileFactory`** (`polymer-vfs` backend): read-only overlay over a seekable source for all binary formats. Slot-in point: `mount_host_file` (`crates/runtime/polymer-pluginhost/filesystem/package.rs:104`) and bundle files (`package.rs:84-101`; PPF targets the BIN of a CUE bundle). The backend receives validated edits from the patch engine and does no format parsing. Empty `resource_keys()`. Its `OpenFile::read_only()` returns `None`, so FSKit's direct I/O never bypasses the patch.
2. **PatchOverlay** builds the ordered range index from each parsed patch. Reads pull unchanged bytes from the preceding layer or the original reader. The image stays virtual even for small ROMs.
3. **`ManifestVolume`** (`polymer-vfs` backend): a read-only directory from a merged index or a single pack's manifest. It:
   * follows `AsarVolumeFactory`: empty `resource_keys()`, so packs are shared without `ExclusiveResourceKey::HostPath` locks (`resource/exclusive.rs:68-79`; `PackageDirectoryFactory` and `HostDirectoryFactory` take them, `backends/host/mod.rs:61-63,91-93`, which would block concurrent launches of a multi-game pack and `configure`/`listCodes` during play);
   * opens host files lazily in `open()`, not when the node is created, because `TreeFileCache` keeps nodes until unmount and a Windows `HostTreeFile` holds an open handle per entry; paths stay confined to `packs/<hash>/`;
   * returns read-only files from `OpenFile::read_only()` (Unix only, needs a real `std::fs::File`) so FSKit keeps direct I/O (`polymer-vfs-fskit/src/server.rs:268-273`), reports a new immutable `ResourceOrigin::Mod` so FSKit caches lookups (`server.rs:200-205`), and serves consistent manifest metadata from `read_dir` and `open_with_metadata`.
   * All class 2 roots use it, including single packs.
4. **Overlay binding** (`ps3.usrdir` on disc JB folders only, at `/Game/PS3_GAME/USRDIR`). A new `BindingKind` whose node at P is a read-only union of the mod layers and whatever the enclosing binding resolves at P.
   * A factory cannot build it: `ResourceFactory::materialize_in` gets no path or sibling volumes (`resource/mod.rs:82`). `compiled.resolve` returns only the deepest binding, so a next-deepest lookup is new; the lower is resolved lazily in `PreparedFilesystem::resolve_node` from that binding's root or storage mount (`prepared/mod.rs:546-547,575-583`). `walk_relative` checks `has_descendant` on the full path (`:622`), which is false at and below the overlay, so a dedicated lower-lookup helper treats a missing lower as empty and a lower file shadowed by an upper directory as hidden.
   * It requires an enclosing Tree/Storage binding, validated before `insert_scratch_parents` (`plan.rs:211`, `:222-256`). Effective permissions are the enclosing binding's minus `WRITE`, so mutations are rejected by the permission check (`prepared/mod.rs:470-471`); authority checks run against that (`plan.rs:171-181`, `prepared/mod.rs:473-478,522`). It reports no `volume` in `ResolvedNode`.
   * Sites that gain an arm: `BindingSpec` and `FilesystemPlan::mount_*` (`plan.rs:21-115`), the exhaustive matches at `plan.rs:171-175,310-315`, `prepared/mod.rs:53-65,385-401,531`, `polymer-vfs-fskit/src/host.rs:35-38`, `server.rs:193-196`. The `matches!`/`let-else` sites at `plan.rs:267-270` and `prepared/mod.rs:153` are not flagged by the compiler and must be updated by hand, or paths below the overlay bypass it. Adoption returns `IsDirectory` at the overlay, as Tree does.
   * Cache reads capture the lower namespace generation before lookup. Invalidate affected entries on a lower change, then check the generation again when publishing a fill. Discard and retry stale results so an in-flight read cannot repopulate the cache after invalidation.
   * FSKit: it reports an immutable origin only when its lower is immutable (`server.rs:191-207`). On macOS, `/Game` is already FSKit-served (`HostVolume` has no `symlink_target`); a descendant overlay only clears FSKit's immutable directory caching for it.

Kani proofs (inline, allowed by AGENTS.md) fit the IPS/PPF interval index (offset arithmetic, overlap), FAT cluster-chain arithmetic, and LFN/8.3 alias generation in the raw SD view.

## Cheats and enhancements

### Contract

```ts
type CodeListArgs = { game: Package, plugin: string, sources: Array<{ modId: string, root: ReadonlyDirectory }>, caches: Record<string, PluginCache> };
type CodeEntry = {
  sourceId: string,
  id: string,                     // stable within the source for this game and format
  name: string,
  group?: string,
  description?: string,
  author?: string,
  category: "enhancement" | "cheat",
  source: "bundled" | "user" | "database",
  hardcore: "allowed" | "blocked",
  option?: { type: "select", choices: Array<{ key: string, label: string }>, default: string }
         | { type: "range", min: number, max: number, default: number },
};
type CodeApplyArgs = {
  enabled: Array<CodeEntry & { value?: unknown }>,
  game: Package,
  plugin: string,
  sources: Array<{ modId: string, root: ReadonlyDirectory }>,
  filesystem: Filesystem,
  configuration: Configuration,
};
```

* `listCodes` runs on the **launching plugin** for the codes format, because bundled sources are per emulator. It never returns compatibility entries. Return `{ entries: CodeEntry[], completeSourceIds: string[] }` so a successful empty listing can be distinguished from an unavailable source. The host validates source IDs against the launching plugin, declared databases and enabled user packs.
* `applyCodes` is not a host call. `onLaunch` receives `args.codes` (enabled entries with chosen values, plus user source trees) and calls the format's `applyCodes` itself inside the launch worker, after its base mounts and config, since `filesystem` and `configuration` exist only there.
* Prune a missing code only for a source listed completely and successfully at the current revision, before hardcore filtering. A failed, partial, disabled or unavailable source retains its toggles. An LRPS2 listing cannot prune `bundled:pcsx2`. Equal names in separate user packs remain independent.
* In hardcore mode the host drops `cheat` entries and `hardcore: "blocked"` enhancements before `onLaunch`.
* Gecko codes shipped inside a Wii SD hack (`codes/*.gct`) belong to the hack's launcher and are not listed.

### Apply rules

1. Write enable lists only. Never write `Disable=`, `_Disabled`, or `disabled="true"` for entries the user did not add.
2. Prefix user code names (e.g. `polymer:<modId>/<name>`) so they never collide with bundled names.
3. One switch per enhancement: features the emulator also controls by a global flag are driven by the enable list, with the flag off.

### Per-emulator classification (source-verified against upstream master, 2026-12-15)

**PCSX2** (`pcsx2/Patch.cpp`)
* Hidden:
  * unlabelled `patch=` lines in `patches.zip` (always active);
  * GameIndex `patches:` (gated by `EnablePatches`, default true);
  * `dynaPatches`;
  * `gameFixes` (`EnableGameFixes`).
* Shown as enhancements: labelled groups in `patches.zip`. Shown as cheats: user `cheats/*.pnach`.
* Hazard: any unlabelled `patch=` in a disk `patches/<SERIAL>_<CRC>*.pnach` or `patches/<CRC>*.pnach` disables the bundled zip entry for that game. Disk groups load first and shadow zip groups of the same name.
* Rules:
  * User cheats go to `cheats/` (never consults the zip).
  * User patches go to `patches/` only with every `patch=` wrapped in a generated label.
  * `pcsx2.ts` sets `enable_wide_screen_patches = false` and `enable_no_interlacing_patches = false` and drives `Widescreen 16:9`/`No-Interlacing` from the enable list. `EnablePatches` and `EnableGameFixes` are left unset (upstream defaults); the generated `emucore.toml` declares no defaults by design and is not edited.

**DuckStation** (`src/core/cheats.cpp`, `src/core/game_database.cpp`)
* Hidden:
  * GameDB traits (`ApplyCompatibilitySettings`, default true);
  * patches auto-enabled under `AutoEnablePatches` (`OverrideAspectRatio`, `EnableWithWidescreen`, `EnableWithPGXP*`).
* Shown: remaining `patches.zip` entries as enhancements; `cheats.zip` and user `.cht` as cheats.
* Hazard: the zip loads first, then disk files merge by name; a disk code with a database name replaces it.
* Rules: unique prefixed names; enable via game ini `[Patches]`/`[Cheats] Enable=`; keep `AutoEnablePatches` on. Multi-disc games (`plugins/duckstation/duckstation.ts:283-285`) get textures, cheats, and game settings for every disc serial in `args.launchSet`.

**Dolphin** (`Source/Core/Core/PatchEngine.cpp`, `CheatCodes.h`)
* Hidden: Sys `GameSettings` entries enabled by default (on macOS under `Dolphin.app/Contents/Resources/Sys/GameSettings/`).
* Shown: Sys `OnFrame`/`Gecko`/`ActionReplay` entries not enabled by default as enhancements; user codes as cheats.
* Hazard: a Sys name in User `[*_Disabled]` turns off a compat patch; duplicate `$Name`s are both applied.
* Rules: write `User/GameSettings/<id>.ini` with prefixed `$` names and `_Enabled` entries only. Gecko/AR need `EnableCheats`. With RetroAchievements, `FilterApprovedPatches` also applies.

**RPCS3** (`Utilities/bin_patch.cpp`)
* Nothing is enabled by default; `patch_config.yml` holds all enable state.
* Shown: `patch.yml` entries as enhancements (grouped by `Group`); user `<TITLEID>_patch.yml` as cheats/enhancements.
* Hazard: same hash + description with a higher `Patch Version` replaces the official entry.
* Rules: unique descriptions; write `patch_config.yml`. `/RPCS3` is `rx` and `patches` is not a scratch directory (`plugins/rpcs3/rpcs3.ts:96-111`), so the plugin mounts `patches` explicitly. On macOS the plugin strips `config/` (`rpcs3.ts:133`); `patch_config.yml` must still land where RPCS3 reads it.

**PPSSPP** (`Core/Compatibility.cpp`, `Core/CwCheat.cpp`)
* `compat.ini` and HLE function replacements are independent of cheats. Never write the user `compat.ini`.
* Shown: `PSP/Cheats/<ID>.ini` entries as cheats; `[General] EnableCheats` (per game, default false).
* To offer database cheats, the plugin downloads `cheat.db` and `listCodes` reads the game's entries from it.

**Cemu**
* No cheat system. Community packs with `default=1` stay active when unlisted in `settings.xml`; never write `disabled="true"` for packs Polymer does not own.

## Plugin prerequisites

* **PCSX2**:
  * an ELF CRC for `<SERIAL>_<CRC>` (new `Package` field or digest algorithm computed from the boot ELF);
  * `Folders.GameSettings` wiring for per-game INIs;
  * persistent texture cache mount.
* **DuckStation**: `[Cheats]` options in config TOML.
* **Dolphin**:
  * `User/GameSettings` and `Load/*` mounts; a persistent texture cache;
  * a Riivolution boot path: a generated game mod descriptor passed in place of the disc path (`plugins/dolphin/dolphin.ts:435-442`, `-e` at `:524`);
  * TS types and wiring for `default_iso`, `wii_sd_card*`, `enable_cheats`, `hires_textures`, `enable_mods`, which the config TOML already declares (`config/sections/{main,gfx/settings}.toml`);
  * booting a launcher DOL/ELF from a mounted path, with `sdcard` mounted raw outside the NAND mount;
  * `console-mods = ["wii.sd", "wii.riivolution"]`.
* **Azahar** declares `3ds.layeredfs` on verified backends. Keep RomFS replacement independent of the later `[Utility] custom_textures` options and texture directories.
* **Cemu**: `graphicPacks/imported/<id>/` mounts with generated `rules.txt` and `settings.xml` enabling for `wiiu.sdcafiine`; `console-mods = ["wiiu.sdcafiine"]`.
* **RPCS3**: `rpcs3.net` in `allowed-hosts`; a cache for `patch.yml`; `patches` mount; `console-mods = ["ps3.usrdir"]`.
* **PPSSPP**:
  * `ReplaceTextures`/`EnableCheats` options;
  * `metadata.ppsspp.org` in `allowed-hosts`;
  * a cache for `cheat.db`.
* **RetroArch**, for `gliden64.textures`, `gliden64.hts` and `gliden64.htc`:
  * the `mupen64plus_next` core;
  * the GLideN64 RDP plugin instead of `parallel`, and `mupen64plus-rsp-plugin` `hle` or `cxd4` instead of `parallel` (`config/runtime.toml:283-294`);
  * `video_driver` `glcore` instead of `vulkan` (`runtime.toml:127`) and the OpenGL graphics hook (`retroarch.ts:182`), only when `graphicsApis.includes("opengl")`;
  * `mupen64plus-txHiresEnable`;
  * a writable generated cache for Rice packs. Prebuilt caches mount at `Mupen64plus/cache/<ROMNAME>_HIRESTEXTURES.hts` or `.htc`. Enable enhanced high-resolution storage for HTS only.

  Applied only when a GLideN64 pack is enabled. Also requires `package.internalname` on the launch `Package` (`packages/types/src/package.ts:12-30`), which today exists only as library metadata (`polymer-scraping/src/package/mod.rs:278`). For LRPS2 to accept `pcsx2.*`, the matching `textures/`, `cheats/`, `patches/` mounts under its own layout.
* **`EmulatorUpdates`**: an `extract: false` mode with an explicit filename (RPCS3's `?patch` URL would otherwise be named `compatibility`) for raw files such as `patch.yml` and `cheat.db`; today every non-`.exe` download goes through `unarchive()` (`packages/emulator-updates/src/mod.ts:135-149`).

## Frontend and actor API

One surface for both classes, following existing JS↔Rust actor messaging (`polymer.library.mods`):

* **Formats**: `formats()` returns `{ id, class: "console" | "emulator", platforms, label, providedBy: "host" | <plugin id> }`.
* **Mods**:
  * list mods per game and unbound;
  * import, bind to a game (with or without creating a variant), or create a variant from mods;
  * unbind, enable/disable, reorder a stack (`stack.get/set`);
  * `configure` (proxied to the class 2 format; Riivolution options are host-rendered from the XML);
  * view override counts;
  * remove a mod (refused while a variant chain uses it, with the affected variants listed);
  * accept a pack update by lineage (preserves the save key, see Variants).
* **Variants**: create from a base and an ordered chain (with chain validation results), rename, delete.
* **Codes**: list per game (cached `code_listings`), toggle and set values by format, source ID and code ID.
* **Import results** surface unbound mods for resolution.

## Phases

0. **Integration and model review.** Confirm current schema, launch identity, storage ownership and plugin contracts. Update and rerun the affected models listed below. Start with the three acceptance examples above. The numbered phases are dependency groups. Pull the minimum sealed-tree, stack and console-root work from phases 3 and 4 into the Switch and 3DS examples before expanding format coverage.
1. **Byte-patch variants.**
   * `mods` (patch rows only), `variants`, `variant_steps`; `delete_variants` and the implicit-path checks, with the turso integration test.
   * `polymer-unarchive` ZIP listing with CRC32 and decoded size, bounded single-entry reading and extraction, entry-count and actual output limits, regular files only.
   * `patches/` store, GC, and leases (byte patches); unbound-mod resolution for IPS/PPF1.
   * Integrate `formatkit-patch` for BPS first. After the first delivery gate, extend it to UPS, IPS and IPS32 and add `oxidelta` for streamed xdelta3 decoding. Verify against independently generated fixtures before advertising each format.
   * Implement [APS and PPF in Rust](#in-house-aps-and-ppf-support) after the first delivery gate. Verify eager output first. Reuse the PPF records for phase 2.
   * Seekable overlay for single-ROM ZIP and uncompressed bases; `LaunchableUri::Variant`, its scheme, and every match site; `disc_parent` exclusion.
   * Keyed variant volumes (`open_keyed`, default selection excluding keyed volumes), storage fill before `select_artifact`; quick resume isolation; variant title seeding; effective hardcore setting in the host and all six plugins.
   * `LibraryError::Unrecognized` and BIOS size cap; magic-byte import through `Importer` (`JobService::start` changes); chain validation.
2. **Large-disc overlays.** `PatchedFileFactory` for IPS/PPF on uncompressed disc images.
3. **Shared mod infrastructure and class 2 asset packs.**
   * Extended `exports()`; identifier election; launch resource plumbing and call-scoped resources for non-launch calls; `ReadonlyDirectory`.
   * Mod import job; pack store; `mod_bindings`; matching on game creation.
   * `ManifestVolume`; `args.mods`.
   * Formats `pcsx2.textures`, `duckstation.textures`, `dolphin.textures`, `ppsspp.textures`, `azahar.textures`.
4. **Class 1 roots.**
   * Deliver loose RomFS replacement for both `nsw.layeredfs` and `3ds.layeredfs` in the first milestone. Exercise the same ordering and isolation checks in Eden, Ryubing and Azahar.
   * Class 1 layout detection; `console-mods`; `ConsoleLaunchMod`; class 1 bindings without variants.
   * Extend `3ds.layeredfs` to ExeFS, ExHeader and `.stub` only after confirming loader behavior and capability gating.
   * `wii.riivolution` (variants; `<savegame>` stripping);
   * `wiiu.sdcafiine` through Cemu graphic packs, including `settings.xml` enabling.
5. **Device layers.**
   * Flattened `compose` for every NAND, public `ModLayer`; `ps3.usrdir` for HDD titles.
   * VFS overlay binding; `ps3.usrdir` for disc JB folders (and over installed updates).
6. **Wii SD card.**
   * Register a Wii memory card for the existing `sd` device. Reuse device selection, save profiles, history and exclusive leases.
   * `wii.sd` (CTGP-R, Project+, Project M) with the launcher booted from the card in the Dolphin plugin; save states off.
7. **Native-ordered class 2 mods and cheats.**
   * `cemu.graphicpack` (user packs only); `dolphin.graphicmods`, `dolphin.dit`; `gliden64.textures` with the RetroArch prerequisites.
   * `listCodes`/`applyCodes` and `args.codes` for PCSX2, DuckStation, Dolphin, RPCS3, PPSSPP; `code_toggles`, `code_listings`; hardcore filtering; database downloads.
8. **Deferred.** Azahar `code.ips`/`romfs_ext/*.ips`. Secondary/seed-key decryption already exists in `NcchDecryptor` (`impls/ctr/depots/cia/ncch.rs:260-391`), though `NcchHeader::exefs_file` (`:177`) uses only the primary key. Still needed:
   * ExHeader parsing and BLZ decompression;
   * update-NCCH precedence;
   * a RomFS (IVFC level 3) reader;
   * a JS API to open title files.

## TLA+ verification

The earlier verification run is historical. Its results do not cover the new combination of official content, ordered packs and launch-time profile selection. Preserve the negative configurations and record new bounds, counterexamples and outcomes with the affected model writeups.

Each model follows the existing layout (`<Name>.tla`, `MC<Name>.tla`/`.cfg`, bug-variant configs that must fail, an `UPPER_SNAKE.md` writeup) and runs through `scripts/tlc.ps1`. Each phase's code starts only after the configs it depends on pass. New spec names do not collide with existing ones (`JobStore` in library, `DownloadResume` in pluginhost).

| Model | Location | Phase | Checks | Bug configs that must fail |
|---|---|---|---|---|
| [ModStore](../crates/runtime/polymer-library/tla/MOD_STORE.md) | `polymer-library/tla` | 1 (patches), 3 (packs, class 2 roots), 4–6 (class 1 roots, layers, SD copies) | import (unpack, seal, manifest commit), GC (trash, delete), leases by launches and scrapes, import jobs, and SD copies, crash at any step, startup sweep. `NoLiveObjectDeleted`, `SealedImmutable`, `NoTornPack`, `DistinctInputsNeverAlias`, `StagingEventuallyCleared` | volatile job pin; stale GC scan after deduplication; GC without leases; lease taken after reading bindings; manifest written before rename; dedupe against unsealed packs; same filename and IPS chain on different decoded images |
| [VariantLifecycle](../crates/runtime/polymer-library/tla/VARIANT_LIFECYCLE.md) | `polymer-library/tla` | 1 (create, delete, re-identify), 3 (bindings), 3+ (pack update) | creation, failure, restart, and recreation reconnecting keyed volumes; deletion through each deliberate path and the skipping implicit paths (storage reconciliation of a missing volume, re-identify, rescan forget, post-removal forget); multi-disc rows deleted by root; mods shared between `mod_bindings` and `variant_steps`; pack update keeping the save key. `OneRootPerSaveKey`, `NoOrphanVariant`, `VariantsOnlyDeletedDeliberately`, `SaveVolumesNeverDeletedImplicitly`, `RecreatedVariantFindsItsSaves`, `UpdateKeepsSaves`, `DefaultNeverKeyed`, `SelectedLaunchableBelongsToBase`, `VariantIdentitySurvivesReidentification`, `ModsNeverDeletedImplicitly`, `MovedStateSurvives` | chain-only uniqueness; implicit path deleting a base with variants; deleting base disc N removes only variant disc N; re-identify deleting before moving; sweep of unreferenced saves; content hash in the save key; default selection picking a keyed volume; stale launchable selection; replacement UUID on re-identification; implicit mod deletion; lost bindings or toggles |
| [StackLaunch](../crates/runtime/polymer-library/tla/STACK_LAUNCH.md) | `polymer-library/tla` | 3 | stack edits and index rebuilds against concurrent launches, steps plus bindings. `LaunchSeesOneStackRevision`, `IndexMatchesStack`, `AllRequiredStepsApplied` | launch reading the index while rebuilding; edit without revision bump; stale rebuild relabelled; launch dropping an unsupported defining step |
| [SdCardWriteback](../crates/filesystem/polymer-consolestorage/tla/SD_CARD_WRITEBACK.md) | `polymer-consolestorage/tla` | 6 | lazy raw FAT view over a checkout, guest data/FAT/directory writes in any order, write-back passes, checkpoints, crash with persisted layout and dirty store, checkout recovery, next mount, pack update between sessions. `GuestViewConsistent`, `EventuallyConsistent`, `LayoutStableInSession`, `NothingDestroyed` | decode of a structurally invalid state; pass during a write burst (the `NoQuiet` analogue); orphan data clusters dropped before their chain links; replay after re-synthesizing the layout; folder-sync-like full rewrite; recovery data lost to cache cleanup |
| [SdCardPack](../crates/filesystem/polymer-consolestorage/tla/SD_CARD_PACK.md) | `polymer-consolestorage/tla` | 6 | Layer replacement, deletion, crash recovery and rebinding |
| [CheckpointRace](../crates/filesystem/polymer-consolestorage/tla/CHECKPOINT_RACE.md) config | `polymer-consolestorage/tla` | 6 | the existing writeback spec with the SD worker | checkpoint commit during a write-back pass |
| [MountedTitles](../crates/filesystem/polymer-consolestorage/tla/MOUNTED_TITLES.md) re-check | `polymer-consolestorage/tla` | 5 | the flattened composition with mod layers above `external` and `external` below keys/saves, including the PS3 configs. `ManagedWins`, `NoMixedPath`, `NoDuplicateLaunchable`, plus `ModLayerReadOnly` | mod layer below `external`; mod layer claiming a guest-writable path |
| [OverlayBinding](../crates/filesystem/polymer-vfs/tla/OVERLAY_BINDING.md) | `polymer-vfs/tla` (sibling spec) | 5 | union lookup/`read_dir` with `.stub`, rejected writes, `TreeFileCache` entries and generations across the lazily resolved lower, lower namespace changes outside the overlay. `ResolveSeesUnion`, `CacheCoherentAtRest`, `NoHiddenLowerMutation` | overlay reporting the lower's volume; missing lower as NotFound; stale cache after a lower change or late fill; immutable origin over a writable lower |

### Model revisions required by the audit (before approval)

Before changing application code, revise and rerun the affected models. The following are verification tasks, not results.

* Combine [AddonSelection](../crates/runtime/polymer-library/tla/AddonSelection.tla) and the [StackLaunch](../crates/runtime/polymer-library/tla/STACK_LAUNCH.md) launch protocol in a bounded scenario. Interleave a pinned update disappearing, switching profiles, changing stack order and suspending. Check that the started content matches the validated snapshot, resume cannot cross incompatible selections, running leases stay pinned and unmodified games retain their current keys. Include a negative case that sorts ordered steps as if they were DLC.

* `VariantLifecycle`: replace `Replace` with an in-place update and extend `MovedStateSurvives` to identity, launchable and metadata; add a second lineage (`Key(c) == 1` today); make `DefaultNeverKeyed` and `UpdateKeepsSaves` non-trivial in the reference config; model non-atomic creation (the table's "creation failure" is overstated); reach the zero-launchable base state instead of disabling `RemoveDisc(d, FALSE)` while variants exist. Fix the writeup: `VersionKey` reports `RecreatedVariantFindsItsSaves`.
* `SdCardPack` checks that unchanged files follow the next pack and game edits and deletions survive rebinding.
* `SdCardWriteback`: add rename, delete and cluster reuse with a mid-session pass, and make reads come from the mount commit; let `Close` happen with incomplete structures; replace the `~burst` oracle with what the host can observe; distinguish "linked, payload incomplete" from consistent in `Decode`; check that a replayed valid state becomes current.
* `MountedTitles`: derive the claims from the real per-platform layers so the configs show that moving `external` below keys and saves is needed and safe; today `external` is already first (`nand/mod.rs:124-133`) and `ExternalFirst` fails only because the model's external layer claims every path.
* `OverlayBinding`: nested directories and an upper directory shadowing a lower file; host-side changes to a JB folder that never bump the lower generation (`resource/prepared/state.rs:38-43`).
* `ModStore`: more than one hash; `Recover` must not discard a renamed-but-unmarked tree a resumable import still needs.
* Table: list `PublishedOnce`, `SafeOrigin` and `CorrectProvider`, and use the MountedTitles invariant names the configs use (`BelowExternal`, `ExternalFirst`, `WritableClaim`).

Not modelled: cheat toggle pruning (a `polymer-library/tests/` integration test covering independent providers, partial listings and successful empty sources), identifier election (a deterministic sort), LFN/8.3 alias generation (Kani).

## Open questions

The proposed defaults below remain reviewable. No decision on Wii SD behavior is needed for the first three examples.

* For the first Switch and 3DS release, offer a separate variant by default for console file replacements and an explicit optional binding for cosmetic packs. A title ID and folder layout alone cannot classify a translation versus a texture change.
* Treat a declared update or build requirement with unavailable metadata as unverified. Block mandatory content and explain the missing evidence. Allow unconstrained RomFS packs without manufacturing a build ID.
* Keep the variant default save volume deterministic and allow additional profiles within that variant. Do not silently reuse a base profile.

Decisions pending with the user (the plan currently follows the recommended option):

* Recreating an SD hack over a card with a different recorded pack version runs a three-way update (saves kept, pack files brought to the new version).
* Lineage is name-based; a matching name with different content asks "update or different hack?"; renamed hacks start fresh unless marked as an update.
* A base kept only for its variants is shown as missing, with its variants unlaunchable, until its last variant is deleted or the file returns.
* Applying an older pack over a self-updated card asks first.

* If a digest-only base changes identity during re-identification, its live variant keeps the stored key. After deletion and recreation, how should the old key be derived if the original digest is unavailable?

* Does the Project+ Wii console zip contain card files usable as a `wii.sd` pack, and where is its launcher on the card?
* Does Dolphin apply a launcher DOL's per-game INI? Project+'s Dolphin bundle sets `GPUDeterminismMode=fake-completion` and `MMU=False` for its launcher; the standalone `sd.raw` path relies on upstream defaults working.
* Project M launcher ELF with Brawl as default ISO failed on dual-core in Dolphin issue #11148 (closed as a duplicate of #7143). If it still reproduces, the Dolphin plugin forces single-core or deterministic dual-core for `wii.sd` launches.
* Original Project M 3.6 archive listing, replay/Stage Builder save paths, and total size were inferred from the Project-M-CC fork and Brawlback, not the release zip.
* Do Wii SD launchers care whether a ≤ 2 GiB card is FAT16 or FAT32?
* Some Riivolution mods also read the emulated SD card at runtime; Dolphin does not expose the Riivolution root as the card. Such mods would need their files on the `sdcard` volume too. Not surveyed.
* Are Git objects shared across SD volumes in one platform repository? Otherwise each SD variant costs about twice its pack size (checkout plus objects).
* What is gumshoe's `binaries()` for PSX/PSP/3DS? (gumshoe has no loose DOL/ELF identifier for Nintendo platforms; `main.dol` is only read inside discs, WADs and installed titles, `gumshoe/src/platforms/nintendo/{nod,wad,wii_title}.rs`. The class-1-first ordering for directories stays as a guard.)
* Do real PS3 games write into `dev_hdd0/game/<ID>/USRDIR`?
