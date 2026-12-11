# AGENTS.md — mxm-kit

DOX rail for this repository. Project-wide instructions, durable workflow rules, and the
top-level Child DOX Index. The detail behind them is in [NOTES.md](NOTES.md).

# Purpose

**The MXM instrument kit**: the MIT-licensed libraries every MXM instrument and effect is built
on, published so anyone can build instruments that look, feel and work the same — and work fully
in newDAWn. The crates are below; `docs/` holds the normative design system and control map, the
conventions every MXM plugin keeps ([`docs/plugin-conventions.md`](docs/plugin-conventions.md)), and the
collection's filter, oscillator and modulation theory ([NOTES.md § What the kit holds](NOTES.md#what-the-kit-holds)).

The MXM products — the instruments and effects, MXM Player, newDAWn — are GPL-3.0, each in its own
repository under [github.com/mxm-audio](https://github.com/mxm-audio), and take this kit as a git
dependency on its `main`, locked to a commit. Until 2026-10 all of it was one repository,
the monorepo. A `plans/plan-…` cited here with no repository named is one of the monorepo's
design documents, which are not in this repository.

Reference-quality open source: clarity beats cleverness, and every nontrivial algorithm names the
technique or paper it comes from.

# Ownership

Root owns `Cargo.toml`, `Cargo.lock`, `LICENSE`, `README.md`, `CONTRIBUTING.md` and `.github/`.
Each crate owns its folder and its `AGENTS.md`; `docs/` is owned by
[`docs/AGENTS.md`](docs/AGENTS.md).

**DOX goes only into folders this project authors** — never into `target/`, fetched dependency
source, or tool state.

**Dependencies are pinned exactly and `Cargo.lock` is committed.** nice-plug is patched to
[mxm-audio/nice-plug](https://github.com/mxm-audio/nice-plug) — 0.3.0 as published plus the
fixes in its `PATCHES.md` — which every repository that builds a plugin patches the same way.

## The crates

The evidence each was extracted on: [NOTES.md § The crate rules in full](NOTES.md#the-crate-rules-in-full).
**Twenty-two crate rules, deliberately different** — count the bullets before editing this number:

- `crates/ui` is **shared from day one**: design system §13 exempts the shell, theme tokens,
  typography and basic parameter controls; anything *beyond* them waits for two instruments.
- `crates/mxm-editor` is **the plugin editor's window**: the egui app every editor runs, its setup
  and lifecycle, around the `Panel` each plugin keeps (the audit's O7). The one crate that knows
  nice-plug's editor; `crates/ui` stays framework-free.
- `crates/mxm-preset` is shared on evidence from five matching implementations; a plugin supplies
  `Instrument` and nothing else. **Extract on evidence from honest copies, not ahead of it.**
- `crates/mxm-params` is **what a parameter is to a control, how an editor binds one, and how it
  reads**: `ErasedParam` and the step laws, the collection's one `binding` (eighteen copies made
  one, 2026-09-24), and `text`, the readings the plugins carried as identical copies — never a new
  policy (the architecture audit's O9, owner-approved 2026-10-13). No shared crate re-exports it.
- `crates/mxm-telemetry` is **what every plugin's DSP→editor channel shares**: the peak meter with
  its one clip and non-finite policy, and the developer channel's request slots, held as fields of
  each plugin's `Telemetry` (the audit's O10). Zero dependencies and MSRV 1.87.
- `crates/mxm-modulation`: **every instrument uses it** (the owner, 2026-09-15). It owns *when a value
  is readable*, *which routes are live* and **what a performance source means**; an instrument keeps
  its machine's values and *how they are applied*. Its bounded publication is load-bearing, and it
  has zero dependencies.
- `crates/mxm-tempo` owns musical time only — the division ladder, a control's position → its
  division, the reach clamp and the tempo in force — never a plugin's range, smoothing or transition
  law. Zero dependencies and MSRV 1.87.
- `crates/mxm-part-routing` is an **owner-approved exception to evidence-first extraction**
  (2026-09-18): policy-neutral part assignment and note-ownership mechanics; consumers keep musical
  policy, event translation, parameter IDs and CLAP layouts. Zero dependencies and MSRV 1.87.
- `crates/mxm-drum-engine` is **what the sixteen-slot drum engines share**, moved verbatim (the audit's
  O4): the kit LFO, the modulation and output frames, the trigger group, the seeds. An engine, a voice
  or anything one instrument alone uses stays with it. MSRV 1.87; its dependencies have none.
- `crates/mxm-drum-shell` is **what the sixteen-slot drum plugins share on the plugin side**, moved
  from their copies (2026-10-26): slot names, the outputs in use (written here for all three at once,
  2026-11-19), Resample's capture thread, handover and state machine,
  the sample pack, and the editor's Resample, Export, name box and Kit card cell (2026-11-28). A
  capture, a frozen reader, a parameter or an editor's layout stays with its instrument and enters
  through a trait or a closure. MSRV 1.95.
- `crates/mxm-audio-file` and `crates/mxm-audio-file-decode` own bytes ↔ samples and nothing a
  consumer decides. **Two crates, not a feature**: the decoder holds MPL-2.0 symphonia, so an
  export-only consumer never carries it.
- `crates/mxm-control-map` is **the control-map standard and its schema**: the data and how a file is
  read and validated, never how a host applies a map.
- **The unshipped measurement crates** — `crates/mxm-measure` here, `dsp-lab` and `mxm-listening` in
  `mxm-tools` — are **not shared DSP and not an exception**: no shipped DSP moves in and none
  appears in a shipped graph (`crates/mxm-measure/AGENTS.md`'s Verification); how the three split
  the job is in NOTES.
- `crates/mxm-xtask` is **the build tooling every repository's `xtask` shares** — bundling, each
  VST3's `moduleinfo.json`, control-map staging, installing each bundle, CLAP and VST3, in the standard plugin folders
  (2026-10-13, 2026-10-16) and `fetch`;
  mxm-player's root `xtask` adds only `fixtures`.
- `crates/mxm-plugin-test` is **the checks every plugin's tests share** — neither shared DSP nor
  shared interface; a `[dev-dependencies]` entry only, held by the same leak check.
- `crates/mxm-keys` is **the shared keyboard language's engine**, an owner-approved exception to
  evidence-first extraction (2026-10-05): keys in, gestures out, and the keymap format; it never
  knows what a gesture changes, and every editor's cursor reads it. Zero dependencies, MSRV 1.87.
- `crates/mxm-vst3-host` is **VST3 hosting for the CLAP hosts**, an owner-approved exception
  (2026-10-09): a `.vst3` module as an in-process CLAP plugin entry. It knows CLAP and VST3, never
  what a host does with a plugin.
- `crates/mxm-fft` is **the collection's one FFT** (the owner, 2026-10-12): it wraps `rustfft` and
  `realfft`, pinned, and owns the conventions (its `AGENTS.md`). An FFT written anywhere else is a
  defect; the remaining copies move to it one consumer at a time. MSRV 1.87.
- `crates/mxm-ara` is **the collection's one set of ARA 2 bindings** (Celemony's Audio Random Access,
  SDK 2.3; moved from mxm-fx-pitch, the owner, 2026-11-23: "yes, move mxm-ara to mxm-kit under
  MIT"): the plug-in side (a `Controller`, the document controller and its model graph, the
  host's readers, bound instances, the renderer guard) for mxm-fx-pitch's Studio, a Rust test host,
  and the host's half (`mxm_ara::hosting`) for newDAWn's ARA host. Zero dependencies.
- `crates/mxm-rng` is **the collection's pseudo-random generators**: five families, each bit-exact
  to the copies it replaced (the audit's O3, owner-approved 2026-10-13). A consumer keeps its seeds,
  its seeding rule and its own mappings, and never changes family; a copy written elsewhere is a
  defect (which remain, and when a sixth family arrives: NOTES). Zero dependencies, MSRV 1.87.
- `crates/mxm-lfo` is **the collection's standard LFO**, for every LFO that copies no machine: MXM
  Modal Synth's general LFO, relicensed MIT and lifted (the owner, 2026-11-25); its shape's stored
  ids are `mxm-modulation-params`' `lfo::LfoShapeChoice`. A machine's LFO stays with its
  instrument. No dependency but `mxm-rng`, MSRV 1.87.
- `crates/mxm-dsp` is **the collection's shared DSP primitives**: verbatim from byte-identical copies,
  but for the delay line, the copies' common part proved bit-identical per consumer (the audit's O1
  and O2; its AGENTS lists them), and the rate converter, two copies differing in their rates made
  arguments on the owner's ruling (2026-11-05). An item moves here when its copies are
  byte-identical, or on the owner's ruling for one that differs; a copy that differs stays with its
  instrument. Zero dependencies, MSRV 1.87.
- `crates/mxm-stretch` is **a recording stretched to an exact length, or through a map of points,
  its pitch kept**, an
  owner-approved exception to evidence-first extraction (2026-10-16): the creative sampler's WSOLA
  made a whole-buffer stretch for newDAWn, its search, period track, onsets and sinc read
  relicensed MIT by their author. Zero dependencies, MSRV 1.87.
- `crates/mxm-chords` is **chord theory for a tracker**, an owner-approved exception to
  evidence-first extraction (2026-10-29): tutti's qualities, names typed and spelled, notes named,
  voicing with voice leading, a key's chords and the ladders, so newDAWn and the web tracker (in
  WebAssembly) read chords alike. Pitch classes and pitches only, never a host's types; `serde`
  behind a feature, MSRV 1.87.

# Local Contracts

## DOX

The full wording, with the hierarchy and a child doc's shape: [NOTES.md § The DOX framework in full](NOTES.md#the-dox-framework-in-full).

- **AGENTS.md files are binding work contracts for their subtrees.** Work products, sources,
  instructions, records, assets and durable docs stay understandable from the nearest AGENTS.md plus
  every parent above it.
- **Before editing**, re-read in this session, not from memory, the root AGENTS.md and every
  AGENTS.md on the route from the root to each path you will touch, following a parent's index into
  the child whose scope holds it. The nearest is the local contract; a closer doc controls local
  detail, but no child may weaken DOX.
- **Every meaningful change gets a DOX pass.** Update the closest owning AGENTS.md when purpose,
  scope, ownership, structure, contracts, workflows, inputs, outputs, permissions, constraints, side
  effects, artifacts, the owner's preferences, or AGENTS.md files and indexes change, and the
  parents and children it affects; correct stale or contradictory text at once, moving its history
  to `NOTES.md` rather than deleting it, but deleting a discarded idea or replaced design outright
  (git keeps it; the owner, 2026-10-08): no copied old tables, no "until <date> it was…" asides. A small edit that changes no behaviour may leave docs
  unchanged, but the pass still happens.
- **An AGENTS.md is the contract and stays under about 200 lines.** History, measurements, rationale
  and worked examples go in the `NOTES.md` beside it, linked from the rule they explain.

## MSRV is per crate, not per workspace

`egui` 0.36.1 declares `rust-version = "1.95"`, so anything with a GUI needs 1.95. Framework-free
crates stay lower and say so explicitly rather than inheriting.

**Every floor in this table has been compiled against**: Cargo never checks your own crate's
`rust-version`, so verify a floor with the toolchain itself whenever a crate takes a language feature
it did not have before ([NOTES.md § Why](NOTES.md#why-every-msrv-floor-is-compiled-against)):

```bash
rustup toolchain install 1.87.0
cargo +1.87.0 build -p <crate>          # and `test`, which is the harder floor
```

| Crate | MSRV | Why |
|---|---|---|
| `crates/mxm-modulation` | **1.87** | Zero dependencies, so every DSP crate can take it without inheriting the GUI floor |
| `crates/mxm-tempo` | **1.87** | Zero dependencies, so a plugin's audio half and any DSP crate can take it without inheriting the GUI floor. **Verified on 1.87**, library and tests |
| `crates/mxm-modulation-params` | **1.95** | nice-plug and egui: the parameter and interface half, which is why it is a second crate rather than a feature |
| `crates/mxm-control-map` | **1.95** | Inherited, not lowered: serde alone would allow less, but every consumer (the player, the plugins' tests) is at the GUI floor and none needs lower |
| `crates/mxm-keys` | **1.87** | Zero dependencies and no egui, so any editor or host can take it without inheriting the GUI floor. **Verified on 1.87**, library and tests |
| `crates/mxm-part-routing` | **1.87** | Zero dependencies; framework-free part assignments, claimed-channel matching, fixed-capacity arbitration, owner matching and bounded destination transfer. **Verified on 1.87**, library and tests |
| `crates/mxm-drum-shell` | **1.95** | nice-plug and egui: the plugin side of the drums, beside the 1.87 engine side. **Verified on 1.95**, library and tests |
| `crates/mxm-drum-engine` | **1.87** | Its dependencies are the kit's dependency-free `mxm-dsp`, `mxm-modulation` and `mxm-rng`, so a drum DSP crate takes it without the GUI floor. **Verified on 1.87**, library and tests |
| `crates/mxm-measure` | **1.87** | No dependency but `mxm-rng` (zero-dependency, 1.87), so every crate that measures sound can dev-depend on it without inheriting the GUI floor. **Verified on 1.87**, library and tests |
| `crates/mxm-xtask` | **1.95** | Build tooling, inherited: it runs on the developer's toolchain, never in a plugin |
| `crates/mxm-plugin-test` | **1.95** | Every check paints a real panel through egui; a dev-dependency of the plugins, which are at this floor already |
| `crates/mxm-audio-file` | **1.87** | hound, aifc and flacenc build there, so a DSP crate's harness can dev-depend on it without inheriting the GUI floor. **Verified on 1.87**, library and tests — the run caught a `let` chain stable had accepted |
| `crates/mxm-audio-file-decode` | **1.87** | symphonia declares 1.85. **Verified on 1.87**, library, unit and fixture tests |
| `crates/ui` | **1.95** | egui |
| `crates/mxm-editor` | **1.95** | The GUI floor: nice-plug-egui and egui, with `egui-baseview` patched to the plugins' fork |
| `crates/mxm-preset` | **1.95** | egui, for the app-bar controls; the format and the library alone would stand at 1.87 |
| `crates/mxm-params` | **1.95** | The binding draws with egui; no DSP crate needs anything in it |
| `crates/mxm-telemetry` | **1.87** | Zero dependencies, atomics only, so a plugin's audio half takes it without the GUI floor. **Verified on 1.87**, library and tests |
| `crates/mxm-vst3-host` | **1.95** | Inherited, not lowered: its two consumers, MXM Player and newDAWn, are at the GUI floor |
| `crates/mxm-rng` | **1.87** | Zero dependencies, so every DSP crate takes it without the GUI floor. **Verified on 1.87**, library and tests |
| `crates/mxm-lfo` | **1.87** | No dependency but the zero-dependency `mxm-rng`, so every DSP crate takes it without the GUI floor. **Verified on 1.87**, library and tests |
| `crates/mxm-dsp` | **1.87** | Zero dependencies, so every DSP crate takes it without the GUI floor. **Verified on 1.87**, library and tests |
| `crates/mxm-stretch` | **1.87** | Zero dependencies, so a DSP crate or a host takes it without the GUI floor. **Verified on 1.87**, library and tests |
| `crates/mxm-chords` | **1.87** | No dependency but `serde`, behind a feature, so a host and the web tracker's WebAssembly take it without the GUI floor. **Verified on 1.87**, library and tests, with the feature |
| `crates/mxm-ara` | **1.95** | Zero dependencies; the workspace's, not verified lower |
| `crates/mxm-fft` | **1.87** | `rustfft` 6.4.1 (MSRV 1.61) and `realfft` 3.5.0, pinned, so a DSP crate can take it. **Verified on 1.87**, library and tests |

## Licensing

**MIT** for everything here (`LICENSE`), so the kit can be used by any instrument, open or closed.

- **MPL-2.0 is accepted** for symphonia, in `crates/mxm-audio-file-decode` only, used unmodified.
  It is file-level copyleft: the notice is compiled into that crate and travels with every binary
  that links it. **Never vendor, patch or modify an MPL crate.**
- The Inter fonts in `crates/ui/assets/inter/` are under the SIL Open Font License
  (`LICENSE.txt` beside them).
- nice-plug is ISC; its fork carries the upstream licence.
- The ARA API header vendored in `crates/mxm-ara/ara_api/` and the bindings generated from it are
  Celemony's, Apache 2.0, their licence and notice beside them (`crates/mxm-ara/NOTICE.md`).
- Check the licence before porting any algorithm, and record source and licence in a comment at
  the top of the file. Cite techniques (TPT/ZDF, PolyBLEP) even when the implementation is original.
- The MIT licence covers code, not the MXM name (see the products' `TRADEMARKS.md`).

## Research citations

A citation written `` `research:<path>` `` names a page in MXM's private research repository. It
is plain text in a code span, never a link, and nothing here depends on that repository at build
or test time. Facts, numbers, our own measurements and short quotations cross into this
repository; third-party files, images and verbatim text never do.

## Windows, Linux and macOS — all three, always

Everything here runs on all three. Anything platform-specific is `cfg`-gated with every arm
implemented. A dependency that does not support all three cannot be taken.

# Work Guidance

- **Style**: concise, current, operational; stable contracts, not diary entries; broad rules in
  parents, concrete detail in children; direct bullets with explicit names; no rule repeated across
  files unless each scope needs it; stale text handled as *DOX* says.
- **A value the code holds is named, not copied** (the owner, 2026-09-24): a size a test derives or a
  constant the code declares is stated as its rule, its constant and the test that holds it, never
  its number. Two exceptions: the design system's own tokens and rules, and a plan's dated revision
  history.
- **Closeout**: the steps in [NOTES.md § Closeout](NOTES.md#closeout), stale text handled as *DOX* says.

# Verification

```bash
cargo fmt --all -- --check
cargo clippy -p <crate> --all-targets -- -D warnings   # each crate the change reaches
cargo test -p <crate>                                   # likewise; the workspace only when it reaches all
```

Test a minimum, on Windows, before a push (the owner, 2026-10-06); Linux and macOS are checked
later, together. CI runs the workspace on all three only when started by hand.
Each crate's own `AGENTS.md` names its narrower checks; the check that no test-only crate
(`mxm-measure`, `mxm-plugin-test`) reaches a shipped graph runs in the product repositories, over
their own shipped packages.

# Child DOX Index

| Doc | Scope |
|---|---|
| [`crates/mxm-modulation/AGENTS.md`](crates/mxm-modulation/AGENTS.md) | Shared source frames, route compaction, combination laws and bounded publication |
| [`crates/mxm-tempo/AGENTS.md`](crates/mxm-tempo/AGENTS.md) | Tempo sync: the one sixteen-step division ladder, a control's span and direction, position → division, the clamp-never-rescale reach law, and the tempo in force |
| [`crates/mxm-keys/AGENTS.md`](crates/mxm-keys/AGENTS.md) | The shared keyboard language's engine: physical keys, the jobs, the plain-text keymap and its refusals, held and tapped gestures and their rules, and why no keymap can take a standard shortcut |
| [`crates/mxm-part-routing/AGENTS.md`](crates/mxm-part-routing/AGENTS.md) | Shared part assignments, claimed-channel matching, fixed-capacity arbitration, note ownership across parts, CLAP-style note-owner matching and bounded destination transfer |
| [`crates/mxm-drum-shell/AGENTS.md`](crates/mxm-drum-shell/AGENTS.md) | What the sixteen-slot drum plugins share on the plugin side: slot names and the host's note names, the outputs in use, Resample's capture thread, bank and state machine, the sample pack, the signals, the editor's Resample, Export, name box and Kit card cell; the four traits a plugin implements, and what stays with each |
| [`crates/mxm-drum-engine/AGENTS.md`](crates/mxm-drum-engine/AGENTS.md) | What the sixteen-slot drum engines share: the kit LFO, the frames, the trigger group, the seeds; and what stays with each engine |
| [`crates/mxm-modulation-params/AGENTS.md`](crates/mxm-modulation-params/AGENTS.md) | The routing's parameter and interface half: why it is a second crate rather than a feature, removal as one parameter write with the amount left alone, rows derived from values rather than editor state, and the source as a label because a row *is* its source |
| [`crates/mxm-measure/AGENTS.md`](crates/mxm-measure/AGENTS.md) | The measurement rulers every test and harness shares: a named computation and never a verdict, the dev-dependency-only rule and its check, the result forms, the extraction gate (its **declined register** in that folder's `NOTES.md`), and the closed-form controls that keep a shared ruler honest |
| [`crates/mxm-control-map/AGENTS.md`](crates/mxm-control-map/AGENTS.md) | The control-map standard (`control-map.json`) and its schema — layout, instrument maps, parsing, validation and the parameter id hash — read by MXM Player and the plugins' tests |
| [`crates/mxm-plugin-test/AGENTS.md`](crates/mxm-plugin-test/AGENTS.md) | The checks every plugin's tests share — keyboard coverage, paging, the opening size, layout-tree cards, route parameters, time readings, the bundle's name in `bundler.toml`, the words a player reads (with their word lists) and the VST3 identity held to the CLAP one — one copy for all, dev-dependency only |
| [`crates/mxm-xtask/AGENTS.md`](crates/mxm-xtask/AGENTS.md) | The build tooling every repository's `xtask` shares: bundling through `nice_plug_xtask`, each VST3's `moduleinfo.json`, control-map staging, installing every bundle, CLAP and VST3, in the standard plugin folders, and the outermost-workspace trap |
| [`crates/mxm-audio-file/AGENTS.md`](crates/mxm-audio-file/AGENTS.md) | Writing WAV, AIFF and FLAC through established encoders: the formats and their limits, no MPL code, quantisation as a published definition equal to `mxm-measure`'s at 16 bits, refusal of non-finite samples, reported clipping, atomic writes, the 32-bit WAV size bound, the `acid` exception, the flacenc STREAMINFO correction, and FLAC frames written plain where flacenc's Rice search overflows |
| [`crates/mxm-audio-file-decode/AGENTS.md`](crates/mxm-audio-file-decode/AGENTS.md) | Reading audio through symphonia (MPL-2.0): the formats it reads, a WAV, AIFF or FLAC stream read in pieces from any frame, a second crate rather than a feature, the compiled-in notice, Great-or-Excellent components only, what is bounded and what is not, what is refused and how skipped audio is found, per-file gapless reporting, and fixtures that are our own work |
| [`crates/ui/AGENTS.md`](crates/ui/AGENTS.md) | The shared interface foundation and its design-system contract |
| [`crates/mxm-stretch/AGENTS.md`](crates/mxm-stretch/AGENTS.md) | A recording stretched to an exact length, its pitch kept: the sampler's WSOLA offline, its cases in order, attacks read once, no ramps, every input-sized buffer fallible, and what was relicensed from the sampler |
| [`crates/mxm-editor/AGENTS.md`](crates/mxm-editor/AGENTS.md) | The plugin editor's window: create, the app and its lifecycle, the `Panel` each plugin implements |
| [`crates/mxm-preset/AGENTS.md`](crates/mxm-preset/AGENTS.md) | Shared preset format, library, browser, identity, authored-model Init and durable-content transaction |
| [`crates/mxm-params/AGENTS.md`](crates/mxm-params/AGENTS.md) | `ErasedParam` and the step laws, the collection's one parameter binding, and the shared value text |
| [`crates/mxm-telemetry/AGENTS.md`](crates/mxm-telemetry/AGENTS.md) | The plugin's DSP→editor channel: the peak meter and its one policy, and the developer channel's request slots |
| [`crates/mxm-fft/AGENTS.md`](crates/mxm-fft/AGENTS.md) | The one FFT: its conventions, planning ahead and allocation-free execution, the scoped hardware flush of subnormals, determinism, and the finding that planning cannot fail cleanly |
| [`crates/mxm-rng/AGENTS.md`](crates/mxm-rng/AGENTS.md) | The five pseudo-random generators: bit-exact for ever, seeding and mappings left to the consumer, the zero-seed rule, the exact laws and the two kept inexact ones |
| [`crates/mxm-lfo/AGENTS.md`](crates/mxm-lfo/AGENTS.md) | The standard LFO: for an LFO that copies no machine, its relicensing, the caller's contract, the stored shapes, draws bit-exact to Modal Synth's |
| [`crates/mxm-dsp/AGENTS.md`](crates/mxm-dsp/AGENTS.md) | The shared DSP primitives: the byte-identical gate, bit-exact for ever, and which differing copies stay with their instruments |
| [`crates/mxm-ara/AGENTS.md`](crates/mxm-ara/AGENTS.md) | ARA 2's one set of bindings: the plug-in side (the factory, the document controller and its model graph, the host's readers, the bound instances, the renderer guard), the test host, the host's half |
| [`crates/mxm-vst3-host/AGENTS.md`](crates/mxm-vst3-host/AGENTS.md) | VST3 plugins in a CLAP host: a module as an in-process CLAP entry, the CLAP-to-VST3 mapping, the ports (aux outputs included), their stable ids and configurations, the MXM outputs in use, threads and the fixed-size block lists, embedded and floating editors, Linux's run loop, a bundle's `moduleinfo.json`, and the checks against installed plugins |
| [`crates/mxm-chords/AGENTS.md`](crates/mxm-chords/AGENTS.md) | Chord theory for a tracker: tutti's qualities, `parse` and `spell` and their round trip, `name`, the voicing's ranges and voice leading, `next_in_key` always ending, and the ladders |
| [`docs/AGENTS.md`](docs/AGENTS.md) | The normative design system and control map, the plugin conventions, the measured `mxm-measure` page, and the filter, oscillator and modulation theory |
