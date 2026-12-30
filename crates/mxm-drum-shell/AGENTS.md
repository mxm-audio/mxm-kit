# AGENTS.md — crates/mxm-drum-shell

Parent: [`../../AGENTS.md`](../../AGENTS.md)

# Purpose

What the collection's sixteen-slot drum plugins share on the plugin side, moved from the copies
`mxm-drum-machine` and `mxm-model-drums` carried (`plans/plan-drum-shell.md` in the workspace's
ops, owner-approved 2026-10-26): each slot's name and the host's note names, Resample's capture
thread, its handover to the audio thread and its state machine, the sample pack, the signals
between them, and the editor's Resample, Export, name box and Kit card cell. The evidence is in the
kit's [`NOTES.md`](../../NOTES.md#the-crate-rules-in-full). `mxm-drum-engine` is the engine side.

# Ownership

Owns `src/` and `Cargo.toml`:

- `src/slot_names.rs`: the names' rules, the persistent field (`slot-names`), `filter`, `announce`,
  `HostNames`; a plugin's parameters implement `DrumSlots`.
- `src/outputs.rs`: which outputs the slots are routed to, and their names, for the host
  (`HostOutputs`, the MXM CLAP extension `dk.mxm.outputs-in-use/1` and VST3 interface
  `IOutputsInUse`; the kit's `docs/plugin-conventions.md`, *Outputs in use*); a plugin's
  parameters implement `DrumOutputs`, and it returns the same `HostOutputs` for both formats.
  Back to main (`to_main`) is every slot on the output set to `L+R`, playing or not.
- `src/bank.rs`: `CaptureBank<K>`, the lock-free handover of a kit.
- `src/capture.rs`: the capture thread (`CaptureWorker`, `Gate`, `Heard`) and `Resample`, the
  state machine `activate` and `process` run; a plugin implements `Capturer`.
- `src/pack.rs`: the pack's writer, its manifest, `slug`, `root`; a plugin implements `OneShots`.
- `src/signals.rs`: `Signals`, a field of each plugin's `Telemetry`.
- `src/editor.rs`: the app bar's pair, its `…` menu rows and status, the name box.
- `src/kit.rs`: the Kit card's cell — its size (`cell_width`, `cell_height`, the one declared
  `TRACE_BAND`), where its controls stand (`places`), its trace (`Trace::render`, from a strike the
  plugin gives) rendered off the editor's frame two at a time and cached per slot (`Traces`), and
  `show`; a plugin passes its cursor keys, hover text and model selector (`Cell`, a closure).
  Mute, Solo and the name's plate are see-through over the waveform, the model's plate whole
  (`over_trace`, `SEE_THROUGH`; the owner, 2026-11-30). `mxm-chaos-drums` draws the same trace in squares of its own (`Traces`,
  `paint_trace`, `over_trace`).

**Does not own** a capture, a frozen reader, a model, a parameter or its ID, a preset, or an
editor's layout: those stay with each instrument, and enter through the four traits (the cell's
strike through `kit::Traces::get`'s closure, its selector through `kit::show`'s). `kit::show_item`
draws the same cell as an item stop of the cursor that senses drags and gives its response back,
for an editor that drags sounds between cells (MXM Pad Sampler); its stop is the cell under its
top row, so the name, Mute and Solo stay stops of their own. The drum plugins use `kit::show`.

# Local Contracts

- **The outputs in use were written here, not moved**: the three drum plugins took them at once
  (2026-11-19), so no copy came first.
- **A body moves here when both plugins' copies are the same**; what differs enters through a trait
  method or a field the plugin passes. A trait carries only what the two already decide, never a
  method for a consumer that does not exist (a sample-drums voice is not one yet).
- **No saved state changes**: the `slot-names` field and every parameter ID stay each plugin's,
  spelled as before; the editor's egui ids are each plugin's, from its name (`editor::Ids`).
- **Realtime**: `Resample::service`, `CaptureBank::take` and `retire` and every `Signals` method the
  audio thread calls allocate, lock and drop nothing. The capture runs on the plugin's own thread,
  never nice-plug's `AsyncExecutor::execute_background` (`capture`'s module documentation).
- **Teardown is bounded**: the worker stops between a start's steps, a render's chunks, a
  one-shot's chunks (`pack::CANCEL_CHECK_FRAMES`) and a file's mebibytes.
- **An existing pack is never overwritten**; each write stages on its own and the rename takes the
  name. **A test writes its packs under the build's folder** (`pack::tests::scratch`), never the
  real pack root, never on C:.
- MSRV **1.95** (nice-plug and egui). MIT.

# Verification

```bash
cargo +1.95.0 test -p mxm-drum-shell
cargo clippy -p mxm-drum-shell --all-targets -- -D warnings
```

Each drum plugin's own tests hold what needs a plugin: its Init's names, a kit load emptying them,
the names restored through the real wrapper, a capture through its engine, its one-shots.

# Child DOX Index

None.
