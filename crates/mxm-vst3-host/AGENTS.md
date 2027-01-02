# AGENTS.md — crates/mxm-vst3-host

Parent: [`../../AGENTS.md`](../../AGENTS.md)

# Purpose

VST3 plugins in a CLAP host. A `.vst3` module is offered as an in-process CLAP plugin entry
(`Vst3Entry`), which clack-host loads with `PluginEntry::load_from_clack`; each plugin it creates
is a CLAP plugin driving one VST3 component. So MXM Player and newDAWn host VST3 with a few lines in
their loader and scanner, and everything else they do for CLAP applies unchanged. An
owner-approved exception to evidence-first extraction (the owner, 2026-10-09: "We need VST3 support
ourselves in the player and daw"), shared from the start because both hosts need it. The mapping,
CLAP to VST3, is the table in `src/lib.rs`.

# Ownership

- `module.rs`: finding a bundle's library per platform, its entry and exit functions, the factory
  and its audio classes; one load per process, shared.
- `scan.rs`: reading a module's classes out of process, in a copy of the host started with
  `PROBE_ARG` (`serve_probe`), with `PROBE_TIMEOUT`.
- `component.rs`: one instance — component and controller created, initialised, connected and torn
  down as the SDK's host does; buses; the state blob.
- `plugin.rs`: the CLAP plugin — activation, processing, parameters, ports, state, latency, tail,
  render mode. `params.rs`, `events.rs`: the fixed-size change and event lists of a block.
- `handler.rs`: `IComponentHandler`, the editor's edits and restart requests. `host_objects.rs`:
  the host application, messages, attribute lists, memory streams.
- `outputs_in_use.rs`: the MXM outputs in use, VST3 to CLAP: its own copy of the interfaces
  `IOutputsInUse` and `IOutputsInUseHandler`, and of the CLAP extension `dk.mxm.outputs-in-use/1`
  (the kit's `docs/plugin-conventions.md`, *Outputs in use*).
- `host_key.rs`: the MXM host key, VST3 to CLAP: its own copy of `IHostKey` and `IHostKeyHandler`
  and of the CLAP extension `dk.mxm.host-key/1` (the conventions, *The host's key*); the key's
  parameter id is read once at `init`.
- `ara.rs`: ARA (Celemony's Audio Random Access, SDK 2.3), VST3 to CLAP: its own copy of
  `ARAVST3.h`'s `IMainFactory`, `IPlugInEntryPoint` and `IPlugInEntryPoint2`, and of `ARACLAP.h`'s
  factory and plugin extension; ARA's own types opaque pointers, so no ARA crate.
- `gui.rs`: CLAP `gui` on `IPlugView`, embedded or floating; `window.rs` (+ `window_macos.rs`,
  `window_x11.rs`): a floating editor's window; `run_loop.rs`: Linux's `IRunLoop`.
- `module_info.rs`: a bundle's `moduleinfo.json`, the factory's own answers in the keys and order
  of the SDK's `moduleinfotool`, for mxm-xtask's bundle.
- `examples/vst3_probe.rs` and `examples/vst3_editor.rs`: checks against installed plugins. The
  probe gives every output port a buffer and reports each one's level; it lists the parameters a
  host shows and counts the hidden ones, asking them for no text:
  nice-plug's VST3 gives none to its 2080 hidden MIDI parameters, and clack logs each refusal as an
  error.

# Local Contracts

- **Scanning runs no plugin code in the host.** An entry's classes come from a probe child; the
  module is loaded into the host when its first plugin is created. A host calls `serve_probe()`
  first thing in `main`; a program that does not (a test binary) is noticed by the missing header
  and loads the module in-process. Falcon, installed but not logged in, hung its load for 27 s to
  minutes behind a login window (2026-10-09): one such plugin must never stall a host's scan.
- **`module_info` is for build tools, never a host**: it loads the module in the calling process,
  which a host's scan never does. Its class IDs are `class_id_text`'s, the SDK's `UID::toString`.
- **Why an entry failed is `load_error(bundle)`**, kept from the scan; clack's entry error carries
  no reason, and asking the module again would load it.
- **A plugin id is `vst3:` and the class ID** as the SDK prints it, the same on every platform
  (`strings::class_id_text`). It is stored in projects: never change its form.
- **The audio thread never allocates, locks or calls the controller.** Change and event lists are
  sized at activation; the editor's edits and the controller's values cross on `rtrb` queues; a
  full list or queue drops and counts (`HandlerState::lost_edits`), never grows.
- **Values:** a continuous parameter is its normalised value, a stepped one its step
  (`params::to_clap`, the SDK's rule). CLAP modulation is added before the processor hears it; the
  controller keeps showing the value.
- **A note's expressions** (CLAP `NoteExpressionEvent`) become VST3 note expression events by the
  SDK's fixed conversions (`events::note_expression`): tuning, volume, pan and brightness, and
  pressure as polyphonic pressure; vibrato, expression, an all-keys target and a value that isn't
  finite are dropped. The plugin isn't asked which types it takes (`INoteExpressionController`):
  one ignores a type it doesn't.
- **The ports are the main buses, then every other output bus with channels**, in bus order: the
  aux outputs, a drum machine's per-slot ones (newDAWn's tracks fed from a port). An instrument's
  input is not offered (hosts take an instrument as a source without one), nor an aux input (a
  sidechain): those are processed with silence in. Every output offered is activated
  (`activateBus`) at setup, as Bitwig does; an aux bus starts inactive and produces nothing. Stereo
  is asked for when a main bus is neither mono nor stereo.
- **An output port's id is its VST3 bus index**, the main bus's 0 (`plugin::output_port_id`): the
  same each load and in either configuration, never its name or its place among the ports. Hosts
  store it in projects: never change the rule.
- **A plugin with aux outputs beside a main one offers two configurations** (`audio-ports-config`,
  `plugin::CONFIGURATIONS`, ids fixed): "All outputs" first, as it starts, then "Main only", the
  main port alone, so a host that takes one output port (MXM Player's envelope) still loads it, as
  the CLAP drum machine offers its stereo layout second. Selecting one switches the aux buses off or
  on (`activateBus`, inactive). Any other plugin has no such extension, as before. **"Main only"
  only stops listening**: a plugin may ignore `activateBus` (nice-plug's VST3 does), so a voice it
  sends to an aux output is silent there, not folded into the main one.
- **The outputs in use cross as the ports do**: a plugin whose component (or controller) offers
  `IOutputsInUse` and answers `getOutputCount` with `kResultOk` at creation is offered the CLAP
  extension, each bus it names as that bus's port (`output_port_id`), a bus it doesn't have left
  out; one answering `kNotImplemented` (nice-plug's without a source) is not. `to_main` asks
  `getToMain` of the bus the port is, each value given as `params` gives it. The handler's
  `outputsInUseChanged` reaches the host's `changed` on the next main-thread callback, as a restart
  does.
- **ARA crosses as CLAP's companion API** (`ARACLAP.h`), for newDAWn's ARA hosting
  (`newdawn/plans/plan-ara-host.md`):
  - **The factory:** a module's "ARA Main Factory Class" classes are offered as
    `org.ara-audio.ara.factory/2` (and its draft id), each with its `ARAFactory` and the plugin id
    of its audio class. **Pairing:** the audio class of the same name, or the only one when the module
    has one of each, as the SDK's `VST3Loader.cpp` pairs them. A paired audio class has the feature
    `ara:supported`.
  - **The scan:** the probe prints `ara\t<cid>\t<name>` lines, so a scan still runs no plugin code.
  - **The `IMainFactory` object** is made when its `ARAFactory` is first asked for, and lives as
    long as the entry, as ARACLAP.h asks.
  - **The extension:** a component answering `IPlugInEntryPoint2` is offered
    `org.ara-audio.ara.pluginextension/2`. Its `bind_to_document_controller` is
    `bindToDocumentControllerWithRoles`, refused while active or with a null document controller;
    its `get_factory` is `IPlugInEntryPoint::getFactory`, the same `ARAFactory` as the factory's.
  - **ARA 1's `bindToDocumentController`**, binding every role, isn't offered.
  - A module without ARA classes and a component without the entry points are as they were.
- **A tail of 0 is "unknown"**, CLAP's infinite: VST3 hosts process regardless, and plugins report 0
  while ringing (a reverb ringing for seconds, say).
- **A floating editor is a window of this crate's**, the view attached inside; closing it hides it
  and tells the host (`gui.closed`) on the next main-thread callback, never from inside the window
  procedure.
- **Linux: a module's library is never unmapped** (`RTLD_NODELETE`), the workspace's rule for every
  plugin library.
- **Dependencies are pinned exactly**, except two caret requirements MXM Player and newDAWn lock
  differently: `objc2` (0.6.4 and 0.6.5) and `libc` (0.2.189 and 0.2.190).
- `#![allow(clippy::unnecessary_cast)]`: the SDK's enumerations are `int` on Windows and
  `unsigned` elsewhere, so a cast one platform needs is a no-op on another.

# Work Guidance

- Follow the SDK's own host (`public.sdk/source/vst/hosting/`) for any order of calls; say where
  it is the source.
- Unverified on macOS and Linux beyond compiling: the editor windows and the run loop there wait for
  the other platforms' batch.

# Verification

```bash
cargo test -p mxm-vst3-host
cargo clippy -p mxm-vst3-host --all-targets -- -D warnings
cargo clippy -p mxm-vst3-host --lib --target x86_64-unknown-linux-gnu -- -D warnings
cargo clippy -p mxm-vst3-host --lib --target aarch64-apple-darwin -- -D warnings
# ARA through the bridge, with the ARA SDK built at $MXM_BUILD_ROOT/ara-sdk (skips without it):
cargo test -p mxm-vst3-host --lib -- ara --ignored
# Installed plugins (Windows): configurations, parameters, a sine or a note through it, every
# output port's level, state round trip; and the editor.
cargo run -p mxm-vst3-host --example vst3_probe -- "<path.vst3>" [--config <id>]... [--note <key>] [--set <param id>=<value>]
cargo run -p mxm-vst3-host --example vst3_editor -- "<path.vst3>" floating out.bmp
```

The two cross-target checks compile only (no linker, no run): they are how the other platforms'
code is kept compiling between batches. A change to `gui.rs` or `window*.rs` gets a
`vst3_editor` run, floating and embedded. A change to the ports or their buffers gets a probe of
a multi-output instrument with a voice sent to its own output: the MXM drum machine, its first
slot's key played and that slot's Output parameter (id from the probe's list) set to 1, sounds on
port 1, "Slot 01", and not on the main, also after `--config 1 --config 0`; with `--config 1`
alone and the Output left at L+R, one port, the main, which it sounds on.

# Child DOX Index

None.
