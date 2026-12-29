//! The developer channel's snapshot of an editor: what it shows, written for a tool to read.
//!
//! **`MXM_DEV_SPOTS=<folder>`** makes every editor write `<folder>/<title>.json`: the window, the
//! pager's pages and cards, every control the keyboard cursor can reach with its kind, name,
//! value, reading, rectangle and cells, every leaf of the cards' layout trees (a display the
//! plugin draws, by its key), and every labelled widget egui described to screen readers. A tool that drives an editor with the mouse reads it to know where a control is and
//! what it reads (the plugin videos' capture, the workspace's `plugin-videos/`). Unset, nothing is
//! recorded and nothing is written: each control's note returns after one load of a static.
//!
//! # One frame, seen whole
//!
//! [`snapshot`] runs at the start of a frame, **before the panel draws**. At that moment the
//! cursor's registry, the notes the controls left beside it, the pager's [`Report`] and egui's
//! accessibility tree all describe the same frame, the one before; the registry
//! [`crate::navigation::spots`] hands the cursor is a frame older still, rolled by `run`.
//!
//! The controls record themselves where they join the cursor's registry
//! ([`crate::navigation::mark`]): each family notes what its own arguments hold, under the card
//! and parameter scope that is open around it, so a note and a registry entry always share a key.
//! A control drawn by a plugin itself (a surface, a drum slot's waveform) has its registry entry
//! and no note; it reads as kind `surface` or `other`, with its accessible name when it has one.
//!
//! # Written when it changes
//!
//! At most [`WRITES_PER_SECOND`] times a second, atomically (a temporary file renamed over the
//! old). Nothing in it moves by itself: a meter, a scope and a tooltip are not in it, so an editor
//! that only animates writes nothing. A change inside the interval is written once it ends, the
//! frame asked for then.
//!
//! [`Report`]: crate::paging::editor::Report

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use egui::accesskit::{NodeId, Role};
use egui::{Context, Id, Rect, Ui};
use serde_json::{Map, Value, json};

use crate::control::ParamView;

/// The environment variable naming the folder the snapshots go to.
pub const SPOTS_ENV: &str = "MXM_DEV_SPOTS";

/// How often a changing snapshot is written, at most.
pub const WRITES_PER_SECOND: u32 = 20;

/// What a control is, which decides how a pointer operates it: a knob by relative vertical drag, a
/// slider by position along its rectangle, the rest by a click on a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Knob,
    /// Horizontal: the value is the pointer's position across the control's rectangle.
    Slider,
    /// Vertical: the value is the pointer's height up the control's rectangle.
    SliderVertical,
    /// Cells side by side, one per option.
    Segmented,
    /// A caret selector, its options in a menu.
    Selector,
    Toggle,
    /// `control::remove_mark`: a click removes what it names.
    Remove,
    /// `control::mod_trigger`: a click opens the target's modulation sources.
    ModTrigger,
    /// The editor's own widget, a graph of points or a canvas (`navigation::surface`).
    Surface,
    /// A control a plugin draws itself.
    Other,
}

impl Kind {
    /// How the snapshot spells it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Knob => "knob",
            Self::Slider => "slider",
            Self::SliderVertical => "slider-vertical",
            Self::Segmented => "segmented",
            Self::Selector => "selector",
            Self::Toggle => "toggle",
            Self::Remove => "remove",
            Self::ModTrigger => "mod-trigger",
            Self::Surface => "surface",
            Self::Other => "other",
        }
    }
}

/// The folder `MXM_DEV_SPOTS` names, read once.
fn folder() -> Option<&'static PathBuf> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER
        .get_or_init(|| {
            std::env::var_os(SPOTS_ENV)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        })
        .as_ref()
}

#[cfg(test)]
static RECORDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the controls record what they draw: `MXM_DEV_SPOTS` is set.
#[must_use]
pub fn on() -> bool {
    #[cfg(test)]
    if RECORDING.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    folder().is_some()
}

/// What a control said about itself as it drew.
#[derive(Clone, Debug, Default, PartialEq)]
struct Note {
    kind: Option<Kind>,
    name: String,
    value: Option<f64>,
    reading: String,
    options: Vec<String>,
    selected: Option<usize>,
    on: Option<bool>,
}

/// What this frame's controls noted, keyed as the cursor's registry is, the bar cards drawn, and
/// every layout tree's leaf by its card and key.
#[derive(Clone, Debug, Default)]
struct Drawn {
    notes: HashMap<(u64, String), Note>,
    bar_cards: Vec<(u64, Rect)>,
    leaves: HashMap<(u64, String), Rect>,
}

fn drawn_id() -> Id {
    Id::new("mxm-dev-spots")
}

fn writer_id() -> Id {
    drawn_id().with("writer")
}

fn note(ui: &Ui, make: impl FnOnce() -> Note) {
    if !on() {
        return;
    }
    let Some(scope) = crate::navigation::scope(ui.ctx()) else {
        return;
    };
    let note = make();
    ui.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<Drawn>(drawn_id())
            .notes
            .insert(scope, note);
    });
}

/// A knob or a slider: its name, value and reading, from its [`ParamView`].
pub(crate) fn note_value(ui: &Ui, kind: Kind, param: &ParamView<'_>, normalised: f64) {
    note(ui, || Note {
        kind: Some(kind),
        name: param.name.to_owned(),
        value: Some(normalised),
        reading: param.text.to_owned(),
        ..Note::default()
    });
}

/// A segmented control or a selector: its options and the one selected.
pub(crate) fn note_choice(ui: &Ui, kind: Kind, name: &str, options: &[&str], selected: usize) {
    note(ui, || Note {
        kind: Some(kind),
        name: name.to_owned(),
        reading: options
            .get(selected)
            .copied()
            .unwrap_or_default()
            .to_owned(),
        options: options.iter().map(|option| (*option).to_owned()).collect(),
        selected: Some(selected),
        ..Note::default()
    });
}

/// A toggle: on or off.
pub(crate) fn note_toggle(ui: &Ui, name: &str, on: bool) {
    note(ui, || Note {
        kind: Some(Kind::Toggle),
        name: name.to_owned(),
        on: Some(on),
        ..Note::default()
    });
}

/// A control with nothing but a kind and a name: a remove mark.
pub(crate) fn note_kind(ui: &Ui, kind: Kind, name: &str) {
    note(ui, || Note {
        kind: Some(kind),
        name: name.to_owned(),
        ..Note::default()
    });
}

/// A card the app bar drew (`navigation::bar_card`), which the pager's report cannot see.
pub(crate) fn bar_card(ctx: &Context, key: u64, rect: Rect) {
    if !on() {
        return;
    }
    ctx.data_mut(|d| {
        let drawn = d.get_temp_mut_or_default::<Drawn>(drawn_id());
        drawn.bar_cards.retain(|(drawn, _)| *drawn != key);
        drawn.bar_cards.push((key, rect));
    });
}

/// A leaf of a card's layout tree (`tree::show`), by the plugin's key for it as `Debug` spells it:
/// a display the plugin draws itself (`FilterResponse`) has a rectangle nothing else records.
pub(crate) fn leaf(ctx: &Context, key: &dyn std::fmt::Debug, rect: Rect) {
    if !on() {
        return;
    }
    let Some(card) = crate::navigation::open_card(ctx) else {
        return;
    };
    let key = format!("{key:?}");
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Drawn>(drawn_id())
            .leaves
            .insert((card, key), rect);
    });
}

/// A widget as egui described it to screen readers on the last frame: its role, its name and its
/// value apart, where `reach` keeps one label.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Described {
    pub node: NodeId,
    pub role: Role,
    pub label: Option<String>,
    pub value: Option<String>,
    pub rect: Rect,
}

/// The editor's snapshot, written to `<MXM_DEV_SPOTS>/<title>.json` when it changed. Called once a
/// frame by the editor's window (`mxm-editor`), **before** the panel draws. Does nothing unset.
pub fn snapshot(ctx: &Context, title: &str) {
    let Some(folder) = folder() else {
        return;
    };
    let content = take(ctx, title);
    let name: String = title
        .chars()
        .map(|c| if c == '/' || c == '\\' { '_' } else { c })
        .collect();
    write_changed(ctx, &folder.join(format!("{name}.json")), content);
}

/// The last frame, described, and this frame's notes begun empty.
fn take(ctx: &Context, title: &str) -> Value {
    let drawn = ctx
        .data_mut(|d| d.remove_temp::<Drawn>(drawn_id()))
        .unwrap_or_default();
    describe(ctx, title, &drawn)
}

fn rect(rect: Rect) -> Value {
    let round = |v: f32| (f64::from(v) * 100.0).round() / 100.0;
    json!([
        round(rect.min.x),
        round(rect.min.y),
        round(rect.max.x),
        round(rect.max.y)
    ])
}

fn describe(ctx: &Context, title: &str, drawn: &Drawn) -> Value {
    let widgets = crate::reach::described(ctx);
    let by_node: HashMap<NodeId, &Described> = widgets.iter().map(|w| (w.node, w)).collect();

    let viewport = ctx.viewport_rect();
    let mut out = Map::new();
    out.insert("title".into(), json!(title));
    out.insert(
        "window".into(),
        json!({
            "width": viewport.width(),
            "height": viewport.height(),
            "pixels_per_point": ctx.pixels_per_point(),
            "zoom": ctx.zoom_factor(),
        }),
    );

    // The pager: every page with its cards, titled, and where the shown page's cards are.
    if let Some(report) = crate::paging::editor::report(ctx) {
        let titles: HashMap<u64, &str> = report
            .titles
            .iter()
            .map(|(key, title)| (key.0, title.as_str()))
            .collect();
        let shown: HashMap<u64, Rect> = report
            .visible
            .iter()
            .map(|(key, rect)| (key.0, *rect))
            .collect();
        let pages: Vec<Value> = report
            .plan
            .pages
            .iter()
            .enumerate()
            .map(|(index, page)| {
                let cards: Vec<Value> = page
                    .cards
                    .iter()
                    .map(|key| {
                        let mut card = Map::new();
                        card.insert("key".into(), json!(key.0));
                        if let Some(title) = titles.get(&key.0) {
                            card.insert("title".into(), json!(title));
                        }
                        if let Some(at) = shown.get(&key.0) {
                            card.insert("rect".into(), rect(*at));
                        }
                        Value::Object(card)
                    })
                    .collect();
                json!({
                    "label": page.label,
                    "shown": index == report.selected,
                    "cards": cards,
                })
            })
            .collect();
        out.insert("pages".into(), Value::Array(pages));
    }
    let bar_cards: Vec<Value> = drawn
        .bar_cards
        .iter()
        .map(|(key, at)| json!({"key": key, "rect": rect(*at)}))
        .collect();
    out.insert("bar_cards".into(), Value::Array(bar_cards));

    // Every leaf of the cards' layout trees, in reading order: what a control's entry does not
    // cover, a display above all.
    let mut leaves: Vec<(&(u64, String), &Rect)> = drawn.leaves.iter().collect();
    leaves.sort_by(|a, b| {
        (a.0.0, a.1.min.y, a.1.min.x)
            .partial_cmp(&(b.0.0, b.1.min.y, b.1.min.x))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let leaves: Vec<Value> = leaves
        .into_iter()
        .map(|((card, key), at)| json!({"card": card, "key": key, "rect": rect(*at)}))
        .collect();
    out.insert("leaves".into(), Value::Array(leaves));

    // Every control the cursor can reach, as the last frame drew it. None while the cursor is
    // stopped (the Parameters view), which is said rather than written as an empty editor.
    match crate::navigation::drawn(ctx) {
        None => {
            out.insert("cursor".into(), json!(false));
        }
        Some(spots) => {
            out.insert("cursor".into(), json!(true));
            let controls: Vec<Value> = spots
                .iter()
                .map(|spot| {
                    let note = drawn.notes.get(&(spot.card, spot.key.clone()));
                    let kind = note.and_then(|note| note.kind).unwrap_or(if spot.surface {
                        Kind::Surface
                    } else {
                        Kind::Other
                    });
                    let mut control = Map::new();
                    control.insert("key".into(), json!(spot.key));
                    control.insert("card".into(), json!(spot.card));
                    control.insert("kind".into(), json!(kind.name()));
                    if let Some(note) = note {
                        control.insert("name".into(), json!(note.name));
                        if let Some(value) = note.value {
                            control.insert("value".into(), json!(value));
                        }
                        if !note.reading.is_empty() {
                            control.insert("reading".into(), json!(note.reading));
                        }
                        if !note.options.is_empty() {
                            control.insert("options".into(), json!(note.options));
                        }
                        if let Some(selected) = note.selected {
                            control.insert("selected".into(), json!(selected));
                        }
                        if let Some(on) = note.on {
                            control.insert("on".into(), json!(on));
                        }
                    }
                    // A control the plugin draws itself has no note: its accessible name says what
                    // it is. A noted one's would be its first cell's.
                    if note.is_none()
                        && let Some(label) = by_node
                            .get(&spot.id.accesskit_id())
                            .and_then(|widget| widget.label.as_ref())
                    {
                        control.insert("label".into(), json!(label));
                    }
                    control.insert("rect".into(), rect(spot.rect));
                    // A segmented control's cells in the order of its options, each labelled.
                    let labels = note
                        .filter(|note| note.options.len() == spot.cells.len())
                        .map(|note| note.options.as_slice());
                    let cells: Vec<Value> = spot
                        .cells
                        .iter()
                        .enumerate()
                        .map(|(index, cell)| match labels {
                            Some(labels) => json!({"label": labels[index], "rect": rect(*cell)}),
                            None => json!({"rect": rect(*cell)}),
                        })
                        .collect();
                    control.insert("cells".into(), Value::Array(cells));
                    Value::Object(control)
                })
                .collect();
            out.insert("controls".into(), Value::Array(controls));
        }
    }

    // Every labelled widget egui described: the pager's entries, the menus and their items, the
    // preset button, plain buttons, a disclosure. Plain text is left out, a tooltip's with it.
    let described: Vec<Value> = widgets
        .iter()
        .filter(|widget| widget.role != Role::Label)
        .filter(|widget| widget.label.is_some() || widget.value.is_some())
        .map(|widget| {
            let mut entry = Map::new();
            entry.insert("role".into(), json!(format!("{:?}", widget.role)));
            if let Some(label) = &widget.label {
                entry.insert("label".into(), json!(label));
            }
            if let Some(value) = &widget.value {
                entry.insert("value".into(), json!(value));
            }
            entry.insert("rect".into(), rect(widget.rect));
            Value::Object(entry)
        })
        .collect();
    out.insert("widgets".into(), Value::Array(described));
    Value::Object(out)
}

/// When the last snapshot went out, and what it said.
#[derive(Clone, Debug, Default)]
struct Writer {
    last: Option<String>,
    at: Option<Instant>,
}

/// Writes `content` to `path` if it differs from the last written, no sooner than the interval
/// after it; a change held back asks for a frame once the interval is over. Returns whether it
/// wrote.
fn write_changed(ctx: &Context, path: &Path, content: Value) -> bool {
    let text = content.to_string();
    let mut writer = ctx
        .data(|d| d.get_temp::<Writer>(writer_id()))
        .unwrap_or_default();
    if writer.last.as_deref() == Some(text.as_str()) {
        return false;
    }
    let interval = Duration::from_secs(1) / WRITES_PER_SECOND;
    let now = Instant::now();
    if let Some(at) = writer.at {
        let since = now.saturating_duration_since(at);
        if since < interval {
            ctx.request_repaint_after(interval - since);
            return false;
        }
    }
    let mut content = content;
    if let Value::Object(map) = &mut content {
        let written = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |since| since.as_secs_f64());
        map.insert("written".into(), json!(written));
    }
    if write_atomically(path, &content).is_ok() {
        writer.last = Some(text);
        writer.at = Some(now);
        ctx.data_mut(|d| d.insert_temp(writer_id(), writer));
        true
    } else {
        false
    }
}

fn write_atomically(path: &Path, content: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(content).map_err(std::io::Error::other)?;
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, path)
}

#[cfg(test)]
pub(crate) fn record_in_tests() {
    RECORDING.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{self, Steps};
    use crate::paging::{Category, Item, Key};

    fn view<'a>(name: &'a str, text: &'a str) -> ParamView<'a> {
        ParamView {
            name,
            label: name,
            text,
            widest: "",
            description: "What it does.",
            default: 0.5,
            bipolar: false,
            read_only: false,
            modulation: 0.0,
            marked: false,
            steps: Steps::default(),
            next: None,
            quiet_label: false,
        }
    }

    /// The test panel: two cards on what may be one page or two, a knob, a slider, a segmented
    /// control, a selector and a toggle, each in its parameter's scope.
    struct Panel {
        cutoff: f64,
        level: f64,
        mode: usize,
        shape: usize,
        sync: bool,
        nav: crate::navigation::State,
    }

    const FILTER: Key = Key(1);
    const LFO: Key = Key(2);

    fn frame(ctx: &Context, panel: &mut Panel, page: Option<Key>, size: egui::Vec2) -> Value {
        let mut value = Value::Null;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            value = take(ui.ctx(), "test-editor");
            if let Some(page) = page {
                crate::paging::editor::request_card(ui.ctx(), page);
            }
            crate::navigation::paged(ui.ctx(), &mut panel.nav, false);
            let tokens = crate::theme::tokens(ui.ctx());
            let items = [
                Item {
                    key: FILTER,
                    card: crate::flow::Card::new("Filter", 240.0),
                    category: Category::Tone,
                    kind: "Filter",
                },
                Item {
                    key: LFO,
                    card: crate::flow::Card::new("LFO", 240.0),
                    category: Category::Modulators,
                    kind: "LFO",
                },
            ];
            let Panel {
                cutoff,
                level,
                mode,
                shape,
                sync,
                ..
            } = panel;
            let strings = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
            crate::paging::editor::show::<&str>(
                ui,
                tokens,
                &items,
                &[],
                false,
                &mut |_, index| {
                    use crate::tree::{Kind as Leaf, leaf, stack};
                    if index == 0 {
                        stack(vec![
                            leaf(
                                "cutoff",
                                Leaf::Knob {
                                    name: "Cutoff".into(),
                                    widest: "3.4 kHz".into(),
                                    size: control::Size::Standard,
                                    column: 80.0,
                                },
                            ),
                            leaf(
                                "level",
                                Leaf::Slider {
                                    label: "Level".into(),
                                    quiet: false,
                                    widest: "-6.0 dB".into(),
                                },
                            ),
                            leaf(
                                "mode",
                                Leaf::Segmented {
                                    label: "Mode".into(),
                                    options: strings(&["Low", "Band", "High"]),
                                    beside: None,
                                },
                            ),
                        ])
                    } else {
                        stack(vec![
                            leaf(
                                "shape",
                                Leaf::Selector {
                                    label: "Shape".into(),
                                    options: strings(&["Sine", "Triangle", "Square"]),
                                    caption: false,
                                    width: None,
                                },
                            ),
                            leaf(
                                "sync",
                                Leaf::Toggle {
                                    label: "Sync".into(),
                                },
                            ),
                        ])
                    }
                },
                &mut |ui, _, key, rect| {
                    crate::navigation::at(ui, key, |ui| match *key {
                        "cutoff" => {
                            control::knob(
                                ui,
                                tokens,
                                &view("Cutoff", "3.4 kHz"),
                                cutoff,
                                control::Size::Standard,
                                80.0,
                                &mut None,
                                control::Wheel::Off,
                            );
                        }
                        "level" => {
                            control::slider(
                                ui,
                                tokens,
                                &view("Level", "-6.0 dB"),
                                level,
                                rect.width(),
                                &mut None,
                                control::Wheel::Off,
                            );
                        }
                        "mode" => {
                            control::segmented(
                                ui,
                                tokens,
                                "Mode",
                                &["Low", "Band", "High"],
                                mode,
                                None,
                                None,
                                &["Low pass.", "Band pass.", "High pass."],
                            );
                        }
                        "shape" => {
                            control::selector(
                                ui,
                                tokens,
                                "Shape",
                                &["Sine", "Triangle", "Square"],
                                shape,
                                None,
                                None,
                                "The LFO's shape.",
                            );
                        }
                        _ => {
                            control::toggle(ui, tokens, "Sync", sync, false, "Follows tempo.");
                        }
                    });
                },
            );
        });
        output.textures_delta.clear();
        value
    }

    fn controls(snapshot: &Value) -> Vec<Value> {
        snapshot["controls"].as_array().cloned().unwrap_or_default()
    }

    fn control<'a>(controls: &'a [Value], key: &str) -> &'a Value {
        controls
            .iter()
            .find(|control| control["key"] == key)
            .unwrap_or_else(|| panic!("{key} is not in the snapshot: {controls:?}"))
    }

    fn panel() -> Panel {
        Panel {
            cutoff: 0.25,
            level: 0.75,
            mode: 1,
            shape: 2,
            sync: true,
            nav: crate::navigation::State::default(),
        }
    }

    /// Each family says what it is: kind, name, value or option, reading, and a segmented
    /// control's cells labelled in the order of its options; the cards are titled.
    #[test]
    fn the_snapshot_holds_each_controls_kind_value_reading_and_cells() {
        record_in_tests();
        let ctx = Context::default();
        ctx.set_pixels_per_point(1.0);
        let mut panel = panel();
        let mut snapshot = Value::Null;
        for _ in 0..6 {
            snapshot = frame(&ctx, &mut panel, None, egui::vec2(1200.0, 800.0));
        }
        assert_eq!(snapshot["cursor"], true);
        let leaves: Vec<&str> = snapshot["leaves"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|leaf| leaf["key"].as_str())
            .collect();
        for key in [
            "\"cutoff\"",
            "\"level\"",
            "\"mode\"",
            "\"shape\"",
            "\"sync\"",
        ] {
            assert!(
                leaves.contains(&key),
                "{key} not among the leaves {leaves:?}"
            );
        }
        let controls = controls(&snapshot);
        let shown: Vec<&str> = controls
            .iter()
            .filter_map(|control| control["key"].as_str())
            .collect();

        let titles: Vec<&str> = snapshot["pages"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|page| page["cards"].as_array().unwrap())
            .filter_map(|card| card["title"].as_str())
            .collect();
        assert!(
            titles.contains(&"Filter") && titles.contains(&"LFO"),
            "{titles:?}"
        );

        assert_eq!(shown.len(), 5, "both cards on one page: {snapshot}");
        {
            let cutoff = control(&controls, "cutoff");
            assert_eq!(cutoff["kind"], "knob");
            assert_eq!(cutoff["name"], "Cutoff");
            assert_eq!(cutoff["value"], 0.25);
            assert_eq!(cutoff["reading"], "3.4 kHz");
            assert_eq!(cutoff["card"], FILTER.0);
            let level = control(&controls, "level");
            assert_eq!(level["kind"], "slider");
            assert_eq!(level["value"], 0.75);
            let mode = control(&controls, "mode");
            assert_eq!(mode["kind"], "segmented");
            assert_eq!(mode["selected"], 1);
            assert_eq!(mode["reading"], "Band");
            let cells: Vec<&str> = mode["cells"]
                .as_array()
                .unwrap()
                .iter()
                .map(|cell| cell["label"].as_str().unwrap())
                .collect();
            assert_eq!(cells, ["Low", "Band", "High"]);
        }
        {
            let shape = control(&controls, "shape");
            assert_eq!(shape["kind"], "selector");
            assert_eq!(shape["reading"], "Square");
            assert_eq!(shape["options"], json!(["Sine", "Triangle", "Square"]));
            let sync = control(&controls, "sync");
            assert_eq!(sync["kind"], "toggle");
            assert_eq!(sync["on"], true);
        }
    }

    /// Whichever page is shown, the snapshot lists that page's controls and no other's: it is the
    /// frame's own registry, read before the next frame draws.
    #[test]
    fn after_a_page_change_the_snapshot_holds_that_pages_controls() {
        record_in_tests();
        let ctx = Context::default();
        ctx.set_pixels_per_point(1.0);
        // Narrow and short, so each card takes a page of its own.
        let mut panel = panel();
        let small = egui::vec2(300.0, 330.0);
        for page in [FILTER, LFO] {
            let mut snapshot = Value::Null;
            for _ in 0..6 {
                snapshot = frame(&ctx, &mut panel, Some(page), small);
            }
            let controls = controls(&snapshot);
            let cards: Vec<u64> = controls
                .iter()
                .filter_map(|control| control["card"].as_u64())
                .collect();
            let shown_cards: Vec<u64> = snapshot["pages"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|page| page["shown"] == true)
                .flat_map(|page| page["cards"].as_array().unwrap())
                .filter_map(|card| card["key"].as_u64())
                .collect();
            assert_eq!(snapshot["pages"].as_array().unwrap().len(), 2, "{snapshot}");
            assert!(shown_cards.contains(&page.0), "{snapshot}");
            assert!(
                cards.iter().all(|card| shown_cards.contains(card)),
                "a control of a page not shown: {cards:?} against {shown_cards:?}"
            );
            assert!(cards.contains(&page.0), "{snapshot}");
        }
    }

    /// A snapshot is written when it changes and not again while it stays the same.
    #[test]
    fn a_second_identical_snapshot_writes_nothing() {
        let ctx = Context::default();
        let folder = std::env::temp_dir().join(format!("mxm-dev-spots-{}", std::process::id()));
        let path = folder.join("test-editor.json");
        let content = json!({"title": "test-editor", "controls": []});
        assert!(write_changed(&ctx, &path, content.clone()));
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written["title"], "test-editor");
        assert!(written["written"].as_f64().unwrap() > 0.0);
        assert!(!write_changed(&ctx, &path, content));
        // A change inside the interval waits for it.
        let changed = json!({"title": "test-editor", "controls": [1]});
        assert!(!write_changed(&ctx, &path, changed.clone()));
        std::thread::sleep(Duration::from_secs(1) / WRITES_PER_SECOND);
        assert!(write_changed(&ctx, &path, changed));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&folder);
    }
}
