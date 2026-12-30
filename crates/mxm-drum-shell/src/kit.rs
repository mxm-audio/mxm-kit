//! The Kit card's cell: one slot drawn as its sound's waveform with the slot's controls inside it,
//! as the drum plugins' Kit cards place sixteen of them in a 4 × 4 grid (the owner, 2026-11-28:
//! the slot rows *"look like"* the kit's picture *"but still keep the functionality"*, *"the model
//! selector should be integrated into it"*, and *"Put the buttons and selector inside the waveform
//! drawing"*). `mxm-drum-machine` drew it first; `mxm-model-drums` took it the same day.
//! `mxm-chaos-drums` keeps squares of its own, its cells' charge and flow, and draws its sounds'
//! traces in them through [`Traces`] and [`paint_trace`] (the owner, 2026-11-30: *"the waveform
//! display is a nice guide to the sound"*).
//!
//! A cell is sized for its top row — the slot's name box at the top left, Mute and Solo at the top
//! right — with the model at its foot, a caption cut with "…" where the cell ends
//! (`mxm_ui::control::selector_sublabel_cut`; the owner, 2026-11-28: the card *"about the same size
//! as it was before and as the 4x4 example"*). **A click on the waveform**, or OPEN with the cursor
//! on it, selects the slot and strikes it (the owner, 2026-10-26). The waveform is the plugin's own
//! model struck alone ([`Trace::render`]), rendered off the editor frame and cached per slot by its
//! sound's signature ([`Traces`]); the cell's fill flashes with the slot's peak, the selected slot
//! is outlined, and a slot not heard (muted, or another soloed) draws its trace greyed. Mute, Solo
//! and the name's plate are see-through over the waveform ([`over_trace`], [`SEE_THROUGH`]).
//!
//! **What stays with each plugin**: how its model is struck (the closure given to
//! [`Traces::get`]), its sound's signature, its model selector (the closure given to [`show`]) and
//! the controls' cursor keys and hover text ([`Cell`]).

use std::collections::HashMap;

use egui::{Color32, Pos2, Rect, Ui, pos2, vec2};
use mxm_ui::space::{MIN_TARGET, RADIUS, SPACE_1, SPACE_2};
use mxm_ui::theme::Tokens;
use nice_plug::prelude::{BoolParam, ParamSetter};

use crate::SLOT_COUNT;
use crate::editor::{name_box, name_width};
use crate::slot_names::{self, DrumSlots};

/// **The waveform's band between the cell's two rows of controls**: the one declared number of
/// the card. The trace itself spans the whole cell, behind the controls, the name's and the
/// model's words each on a plate no larger than they are, the name's and Mute and Solo
/// see-through ([`SEE_THROUGH`]), so the band is where the trace is never covered.
pub const TRACE_BAND: f32 = 20.0;

/// Between two cells, across and down.
pub const GAP: f32 = SPACE_2;

/// Room for a model's name in the caption type with its selector's carets: the longer names of the
/// three drum machines whole. A longer one still ends in "…".
const MODEL_ROOM: f32 = 150.0;

/// The controls' inset from the cell's edge.
const INSET: f32 = SPACE_1;

/// How strongly a cell's Mute and Solo and its name's plate cover its waveform: their fills and
/// borders at this alpha (the owner, 2026-11-30: *"make the buttons background and border on the
/// cells translucent? They are covering up the waveform a bit too much"*, then *"The short name is
/// still not translucent"*). The model's plate stays whole.
pub const SEE_THROUGH: f32 = 0.5;

/// The tokens a cell's Mute and Solo are drawn with, over its waveform: every fill and border they
/// take at [`SEE_THROUGH`], their marks and the focus ring as they are.
#[must_use]
pub fn over_trace(tokens: &Tokens) -> Tokens {
    let see = |color: Color32| color.gamma_multiply(SEE_THROUGH);
    Tokens {
        surface_2: see(tokens.surface_2),
        surface_3: see(tokens.surface_3),
        selection: see(tokens.selection),
        border: see(tokens.border),
        border_strong: see(tokens.border_strong),
        accent: see(tokens.accent),
        ..*tokens
    }
}

/// How many columns a trace has: its peaks, low and high, a column each.
pub const BINS: usize = 96;
/// The rate a trace's model is struck at, whatever the host is running.
pub const TRACE_RATE: f32 = 48_000.0;
/// What a trace shows: two seconds at [`TRACE_RATE`], its first 80 ms over [`ATTACK_BINS`]
/// columns and the rest compressed into the others, ever wider towards the end.
const FRAMES: usize = 96_000;
const ATTACK_FRAMES: usize = 3_840;
/// The columns the strike's first 80 ms take.
pub const ATTACK_BINS: usize = 64;

/// How many slots' waveforms render at once. A render is two seconds of the model, so a kit or
/// preset changing all sixteen sounds renders them two at a time, off the frame.
const RENDERS: usize = 2;

/// Where a cell's controls stand inside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Places {
    pub name: Rect,
    pub mute: Rect,
    pub solo: Rect,
    /// The model selector's row, its value centred in it.
    pub model: Rect,
}

fn gap(ui: &Ui) -> f32 {
    ui.spacing().item_spacing.x
}

/// The narrowest a cell may be: its top row — name, Mute and Solo — or the model's name under it
/// ([`MODEL_ROOM`]), and the inset either side.
#[must_use]
pub fn cell_width(ui: &Ui) -> f32 {
    let toggle = mxm_ui::control::toggle_compact_size().x;
    let controls = name_width(ui) + 2.0 * toggle + 2.0 * gap(ui);
    controls.max(MODEL_ROOM) + 2.0 * INSET
}

/// A cell's height: its two rows of controls, the trace's band between them, and the inset.
#[must_use]
pub fn cell_height() -> f32 {
    2.0 * MIN_TARGET + TRACE_BAND + 2.0 * INSET
}

/// The grid's column: a cell and the gap after it. A Kit card's tree is an even grid of these.
#[must_use]
pub fn column(ui: &Ui) -> f32 {
    cell_width(ui) + GAP
}

/// Where the controls stand in a cell at `rect`.
#[must_use]
pub fn places(ui: &Ui, rect: Rect) -> Places {
    let inner = rect.shrink(INSET);
    let toggle = mxm_ui::control::toggle_compact_size();
    let solo = Rect::from_min_size(pos2(inner.right() - toggle.x, inner.top()), toggle);
    let mute = Rect::from_min_size(pos2(solo.left() - gap(ui) - toggle.x, inner.top()), toggle);
    let name = Rect::from_min_size(inner.min, vec2(name_width(ui), MIN_TARGET));
    let model = Rect::from_min_size(
        pos2(inner.left(), inner.bottom() - MIN_TARGET),
        vec2(inner.width(), MIN_TARGET),
    );
    Places {
        name,
        mute,
        solo,
        model,
    }
}

/// A slot's sound as its cell draws it: the lowest and highest sample in each column, the whole
/// scaled so its loudest sample reaches the cell's edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    /// What the sound was rendered from: a trace whose signature matches the slot's is current.
    pub signature: u64,
    pub low: [f32; BINS],
    pub high: [f32; BINS],
}

impl Trace {
    /// The trace of one strike: `tick` is the model struck at [`TRACE_RATE`], a sample a call.
    pub fn render(signature: u64, mut tick: impl FnMut() -> f32) -> Self {
        let mut low = [0.0_f32; BINS];
        let mut high = [0.0_f32; BINS];
        let mut cursor = 0;
        let mut peak = 0.0_f32;
        for bin in 0..BINS {
            let end = if bin < ATTACK_BINS {
                let progress = (bin + 1) as f32 / ATTACK_BINS as f32;
                (progress * ATTACK_FRAMES as f32).round() as usize
            } else {
                let tail_bin = bin + 1 - ATTACK_BINS;
                let tail_bins = BINS - ATTACK_BINS;
                let progress = tail_bin as f32 / tail_bins as f32;
                ATTACK_FRAMES
                    + (progress.powf(2.0) * (FRAMES - ATTACK_FRAMES) as f32).round() as usize
            }
            .max(cursor + 1)
            .min(FRAMES);
            let mut minimum = f32::INFINITY;
            let mut maximum = f32::NEG_INFINITY;
            while cursor < end {
                let sample = tick();
                minimum = minimum.min(sample);
                maximum = maximum.max(sample);
                peak = peak.max(sample.abs());
                cursor += 1;
            }
            low[bin] = if minimum.is_finite() { minimum } else { 0.0 };
            high[bin] = if maximum.is_finite() { maximum } else { 0.0 };
        }
        if peak > 1.0e-9 {
            for sample in low.iter_mut().chain(high.iter_mut()) {
                *sample /= peak;
            }
        }
        Self {
            signature,
            low,
            high,
        }
    }
}

/// The sixteen slots' traces, kept in the egui context under a plugin's own ids.
#[derive(Debug, Clone, Copy)]
pub struct Traces {
    cached: egui::Id,
    render: egui::Id,
}

impl Traces {
    /// The traces of `plugin` (its bundle name, `mxm-drum-machine`), so two plugins' editors in
    /// one host never share one.
    #[must_use]
    pub fn new(plugin: &str) -> Self {
        Self {
            cached: egui::Id::new(format!("{plugin}-kit-trace")),
            render: egui::Id::new(format!("{plugin}-kit-render")),
        }
    }

    fn render_id(&self, slot: usize) -> egui::Id {
        self.render.with(slot)
    }

    /// Slot `slot`'s trace: the one cached when its sound is unchanged — `signature` names it,
    /// `None` when the slot plays nothing to draw — otherwise the stale one (or none) while
    /// `render` renders the new sound **off the editor frame** (`mxm_ui::offthread`), the frame
    /// asking for no more than two at once and collecting each as it finishes.
    pub fn get(
        &self,
        ctx: &egui::Context,
        slot: usize,
        signature: Option<u64>,
        render: impl FnOnce() -> Trace + Send + 'static,
    ) -> Option<Trace> {
        if let Some(done) = mxm_ui::offthread::take::<Trace>(ctx, self.render_id(slot)) {
            self.put(ctx, slot, done);
        }
        let signature = signature?;
        let cached = ctx.data_mut(|d| d.get_temp::<Trace>(self.cached.with(slot)));
        if cached.as_ref().is_some_and(|t| t.signature == signature) {
            return cached;
        }
        let running = (0..SLOT_COUNT)
            .filter(|s| mxm_ui::offthread::running::<Trace>(ctx, self.render_id(*s)))
            .count();
        if running < RENDERS {
            mxm_ui::offthread::start(ctx, self.render_id(slot), move || Some(render()));
        } else {
            ctx.request_repaint();
        }
        cached
    }

    /// Keeps `trace` as slot `slot`'s, rendered on the caller's thread: a test's pictures draw a
    /// few frames and would otherwise catch the cache half filled.
    pub fn put(&self, ctx: &egui::Context, slot: usize, trace: Trace) {
        ctx.data_mut(|d| d.insert_temp(self.cached.with(slot), trace));
    }
}

/// A toggle in a cell's corner: its parameter, its cursor key and its hover text.
pub struct Toggle<'a> {
    pub id: &'static str,
    pub param: &'a BoolParam,
    pub help: &'static str,
}

/// What one cell draws, a frame at a time.
pub struct Cell<'a> {
    /// The slot, from 0.
    pub index: usize,
    /// The name box's cursor key.
    pub name_key: &'static str,
    /// The waveform's cursor key: OPEN on it strikes the slot.
    pub wave_key: &'static str,
    pub mute: Toggle<'a>,
    /// Solo selects the slot too.
    pub solo: Toggle<'a>,
    /// What the model selector shows: the model's name.
    pub model: &'a str,
    /// Whether the slot is heard: not muted, soloed when anything is, and playing a model.
    pub heard: bool,
    /// The slot's peak since the last frame.
    pub peak: f32,
    /// Its sound's trace, from [`Traces::get`].
    pub trace: Option<Trace>,
}

/// The plates under a cell's words: the name's in its box, and the model's with their carets, as
/// wide as the row lets them be. Both reach the cell's edge, so no sliver of the trace shows
/// between a plate and the edge. Mute and Solo have none: the trace shows through them.
fn plates(ui: &Ui, slots: &impl DrumSlots, cell: &Cell<'_>, places: &Places) -> [Rect; 2] {
    let words = |text: &str, style: egui::TextStyle| {
        let font = style.resolve(ui.style());
        ui.painter()
            .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
            .size()
    };
    let shown = slot_names::shown(slots)[cell.index]
        .clone()
        .unwrap_or_else(|| format!("{:02}", cell.index + 1));
    let name = words(&shown, egui::TextStyle::Button) + vec2(2.0 * SPACE_2, 2.0 * SPACE_1);
    let name = Rect::from_center_size(places.name.center(), name).intersect(places.name);
    let name = Rect::from_min_max(pos2(name.left(), places.name.top()), name.max);
    let caption = mxm_ui::typography::caption_style(ui.style());
    let width = mxm_ui::control::selector_sublabel_cut_size(ui, &[cell.model])
        .x
        .min(places.model.width());
    let height = words(cell.model, caption).y + 2.0 * SPACE_1;
    let model = Rect::from_center_size(places.model.center(), vec2(width, height));
    let model = Rect::from_min_max(model.min, pos2(model.right(), places.model.bottom()));
    [name, model]
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}

/// Draws `trace` across `plot` in `ink`, over its midline: what a cell draws behind its controls,
/// and what a drum plugin whose squares are its own (`mxm-chaos-drums`) draws in them, so every
/// drum plugin's sound looks the same.
pub fn paint_trace(
    painter: &egui::Painter,
    tokens: &Tokens,
    plot: Rect,
    trace: &Trace,
    ink: Color32,
) {
    let middle = plot.center().y;
    painter.line_segment(
        [pos2(plot.left(), middle), pos2(plot.right(), middle)],
        egui::Stroke::new(1.0, tokens.border),
    );
    let point = |index: usize, sample: f32| {
        let x = index as f32 / (BINS - 1) as f32;
        pos2(
            plot.left() + plot.width() * x,
            middle - sample * plot.height() * 0.46,
        )
    };
    let upper: Vec<Pos2> = (0..BINS).map(|i| point(i, trace.high[i])).collect();
    let lower: Vec<Pos2> = (0..BINS).map(|i| point(i, trace.low[i])).collect();
    for (top, bottom) in upper.iter().zip(&lower) {
        painter.line_segment(
            [*top, *bottom],
            egui::Stroke::new(1.0, ink.gamma_multiply(0.2)),
        );
    }
    painter.add(egui::Shape::line(upper, egui::Stroke::new(1.25, ink)));
    painter.add(egui::Shape::line(lower, egui::Stroke::new(1.25, ink)));
}

/// Draws `cell` into `rect`, in the `Ui` its leaf was given, and answers its gestures: a click on
/// the waveform or OPEN on it selects and strikes the slot; the name box, Mute, Solo and the model
/// selector do what they do, Solo and a model chosen selecting the slot too. `model_selector`
/// draws the plugin's selector into the row it is given and says whether a model was chosen.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    tokens: &Tokens,
    rect: Rect,
    slots: &impl DrumSlots,
    cell: &Cell<'_>,
    selected_slot: &mut usize,
    setter: &ParamSetter<'_>,
    entries: &mut HashMap<&'static str, Option<String>>,
    text_editing: bool,
    audition: &dyn Fn(usize),
    model_selector: impl FnOnce(&mut Ui) -> bool,
) {
    let _ = draw(
        ui,
        tokens,
        rect,
        slots,
        cell,
        selected_slot,
        setter,
        entries,
        text_editing,
        audition,
        model_selector,
        false,
    );
}

/// [`show`], **the waveform an item of the cursor's** ([`mxm_ui::navigation::item`]): the plain
/// arrows walk on and off it, and OPEN, ADD, MOVE and the rest are the editor's, read from
/// `item_outputs` with the cursor on `wave_key`. It senses drags as well as clicks, and its
/// response is given back so the editor can start a drag from it and light it as a drop target. A
/// click still selects and strikes the slot; OPEN is the editor's to answer. The name box, Mute,
/// Solo and the model selector answer as in [`show`].
#[allow(clippy::too_many_arguments)]
pub fn show_item(
    ui: &mut Ui,
    tokens: &Tokens,
    rect: Rect,
    slots: &impl DrumSlots,
    cell: &Cell<'_>,
    selected_slot: &mut usize,
    setter: &ParamSetter<'_>,
    entries: &mut HashMap<&'static str, Option<String>>,
    text_editing: bool,
    audition: &dyn Fn(usize),
    model_selector: impl FnOnce(&mut Ui) -> bool,
) -> egui::Response {
    draw(
        ui,
        tokens,
        rect,
        slots,
        cell,
        selected_slot,
        setter,
        entries,
        text_editing,
        audition,
        model_selector,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn draw(
    ui: &mut Ui,
    tokens: &Tokens,
    rect: Rect,
    slots: &impl DrumSlots,
    cell: &Cell<'_>,
    selected_slot: &mut usize,
    setter: &ParamSetter<'_>,
    entries: &mut HashMap<&'static str, Option<String>>,
    text_editing: bool,
    audition: &dyn Fn(usize),
    model_selector: impl FnOnce(&mut Ui) -> bool,
    item: bool,
) -> egui::Response {
    let index = cell.index;
    let selected = *selected_slot == index;
    let places = places(ui, rect);

    // The frame: the slot's fill, flashing with its peak.
    let peak = if cell.peak.is_finite() {
        cell.peak.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let base = if selected {
        tokens.selection
    } else {
        tokens.surface_2
    };
    let fill = mix(base, tokens.accent, 0.35 * peak);
    ui.painter().rect_filled(rect, RADIUS, fill);
    ui.painter().rect_stroke(
        rect,
        RADIUS,
        egui::Stroke::new(1.0, tokens.border),
        egui::StrokeKind::Inside,
    );

    // The waveform, across the whole cell, behind its controls.
    if let Some(trace) = &cell.trace {
        let ink = if cell.heard {
            mix(tokens.accent, tokens.text_primary, 0.6 * peak)
        } else {
            tokens.text_disabled
        };
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        paint_trace(
            &painter,
            tokens,
            rect.shrink2(vec2(2.0 * INSET, INSET)),
            trace,
            ink,
        );
    }

    // The waveform takes the pointer wherever the cell's controls do not.
    let key = cell.wave_key;
    let wave = ui
        .add_enabled_ui(!text_editing, |ui| {
            mxm_ui::navigation::at(ui, key, |ui| {
                let sense = if item {
                    egui::Sense::click_and_drag()
                } else {
                    egui::Sense::click()
                };
                let response = ui.interact(rect, ui.id().with(key), sense);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        !text_editing,
                        format!("Play {}", cell.model),
                    )
                });
                if item {
                    // The item's stop is the cell under its top row: a stop over the whole cell
                    // would hold the name, Mute and Solo inside it, its centre level with theirs,
                    // and the arrows, which go by centres, would step over it to the next row.
                    let under =
                        Rect::from_min_max(pos2(rect.left(), places.name.bottom()), rect.max);
                    mxm_ui::navigation::item(ui, &response, under);
                } else {
                    mxm_ui::navigation::mark(ui, &response, rect);
                }
                response
            })
        })
        .inner
        .on_hover_text("Plays this slot's drum and selects it for editing.");
    // A click, or OPEN with the cursor on it, selects the slot and strikes it: a test of its
    // sound while editing (the owner, 2026-10-26).
    if wave.clicked() || (!item && !text_editing && mxm_ui::navigation::take_type(ui, key)) {
        *selected_slot = index;
        audition(index);
    }

    // The name and the model on plates of the cell's fill, each no larger than its words, so the
    // trace shows round them: the model's whole, so the trace never runs through its words, the
    // name's see-through, as Mute and Solo are.
    let [name_plate, model_plate] = plates(ui, slots, cell, &places);
    ui.painter()
        .rect_filled(name_plate, 2, fill.gamma_multiply(SEE_THROUGH));
    ui.painter().rect_filled(model_plate, 2, fill);
    let child = |ui: &mut Ui, at: Rect, salt: &str, layout: egui::Layout| {
        ui.new_child(
            egui::UiBuilder::new()
                .id_salt(salt)
                .max_rect(at)
                .layout(layout),
        )
    };
    let row = egui::Layout::left_to_right(egui::Align::Center);
    let mut name_ui = child(ui, places.name, "name", row);
    if name_box(
        &mut name_ui,
        slots,
        cell.name_key,
        index,
        entries,
        text_editing,
    )
    .is_some_and(|response| response.clicked())
    {
        *selected_slot = index;
    }
    let mut toggles = child(ui, places.mute.union(places.solo), "toggles", row);
    let see_through = over_trace(tokens);
    let solo_clicked = toggles
        .add_enabled_ui(!text_editing, |ui| {
            let toggle = |ui: &mut Ui, toggle: &Toggle<'_>, mark: &str| {
                mxm_params::binding::toggle_compact(
                    ui,
                    &see_through,
                    toggle.id,
                    mark,
                    toggle.param,
                    toggle.help,
                    setter,
                )
            };
            toggle(ui, &cell.mute, "M");
            toggle(ui, &cell.solo, "S")
        })
        .inner;
    if solo_clicked {
        *selected_slot = index;
    }
    let mut model_ui = child(
        ui,
        places.model,
        "model",
        egui::Layout::top_down(egui::Align::Center),
    );
    if model_ui.add_enabled_ui(!text_editing, model_selector).inner {
        *selected_slot = index;
    }

    if selected {
        // Inward and last, over the plates: adjacent cells leave no room for a centred stroke.
        ui.painter().rect_stroke(
            rect,
            RADIUS,
            egui::Stroke::new(2.0, tokens.accent),
            egui::StrokeKind::Inside,
        );
    }
    wave
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A cell holds its controls whole and apart** at its narrowest and leaves the waveform a
    /// band between its rows: what leaves the waveform room to click and keeps every control a
    /// target of its own. Where the controls stand is a function of the cell alone, so selection
    /// moves nothing.
    #[test]
    fn a_cell_holds_its_controls_whole_and_apart_at_its_narrowest() {
        let ctx = egui::Context::default();
        mxm_ui::typography::apply(&ctx);
        for _ in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(cell_width(ui), cell_height()));
                let at = places(ui, rect);
                let all = [at.name, at.mute, at.solo, at.model];
                for (i, a) in all.iter().enumerate() {
                    assert!(rect.contains_rect(*a), "{a:?} outside");
                    for b in &all[i + 1..] {
                        assert!(!a.intersects(b.shrink(0.5)), "{a:?} on {b:?}");
                    }
                }
                assert!(
                    at.model.top() - at.name.bottom() >= TRACE_BAND - 0.5,
                    "the waveform's band"
                );
            });
            output.textures_delta.clear();
        }
    }

    struct Host;

    impl nice_plug::context::gui::GuiContextInner for Host {
        fn request_restart(&self) {}
        fn plugin_api(&self) -> nice_plug::prelude::PluginApi {
            nice_plug::prelude::PluginApi::Clap
        }
        unsafe fn raw_begin_set_parameter(&self, _: nice_plug::params::internals::ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(
            &self,
            _: nice_plug::params::internals::ParamPtr,
            _: f32,
        ) {
        }
        unsafe fn raw_end_set_parameter(&self, _: nice_plug::params::internals::ParamPtr) {}
        fn get_state(&self) -> nice_plug::prelude::PluginState {
            nice_plug::prelude::PluginState {
                version: String::new(),
                params: Default::default(),
                fields: Default::default(),
            }
        }
        fn set_state(&self, _: nice_plug::prelude::PluginState) {}
    }

    /// **A cell drawn by `show_item` is an item of the cursor and senses drags**, its stop under
    /// the cell's top row, and gives its response back; one drawn by `show` stays a marked control
    /// that senses clicks alone.
    #[test]
    fn an_item_cell_is_an_item_of_the_cursor_and_senses_drags() {
        for item in [false, true] {
            let ctx = egui::Context::default();
            mxm_ui::typography::apply(&ctx);
            let slots = crate::slot_names::tests::Slots::new();
            let mute = BoolParam::new("Mute", false);
            let solo = BoolParam::new("Solo", false);
            let setter = ParamSetter::new(&Host);
            let mut state = mxm_ui::navigation::State::default();
            let mut sensed = None;
            for _ in 0..2 {
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let rect =
                        Rect::from_min_size(pos2(10.0, 10.0), vec2(cell_width(ui), cell_height()));
                    let _ =
                        mxm_ui::navigation::run(ui.ctx(), &mut state, &[1], &[(1, rect)], false);
                    let cell = Cell {
                        index: 0,
                        name_key: "name 1",
                        wave_key: "wave 1",
                        mute: Toggle {
                            id: "mute 1",
                            param: &mute,
                            help: "",
                        },
                        solo: Toggle {
                            id: "solo 1",
                            param: &solo,
                            help: "",
                        },
                        model: "Kick",
                        heard: true,
                        peak: 0.0,
                        trace: None,
                    };
                    let mut selected = 0;
                    let mut entries = HashMap::new();
                    mxm_ui::navigation::card(ui, 1, |ui| {
                        let args = (&mxm_ui::theme::DARK, rect, &slots, &cell);
                        if item {
                            let response = show_item(
                                ui,
                                args.0,
                                args.1,
                                args.2,
                                args.3,
                                &mut selected,
                                &setter,
                                &mut entries,
                                false,
                                &|_| {},
                                |_| false,
                            );
                            sensed = Some(response.sense);
                        } else {
                            show(
                                ui,
                                args.0,
                                args.1,
                                args.2,
                                args.3,
                                &mut selected,
                                &setter,
                                &mut entries,
                                false,
                                &|_| {},
                                |_| false,
                            );
                        }
                    });
                });
                output.textures_delta.clear();
            }
            let spots = mxm_ui::navigation::spots(&ctx);
            let wave = spots
                .iter()
                .find(|spot| spot.key == "wave 1")
                .expect("drawn");
            assert_eq!(wave.item, item, "item {item}");
            assert_eq!(wave.value, !item, "item {item}");
            if item {
                assert!(sensed.is_some_and(|sense| sense.senses_drag()));
                // Its stop lies under the name, Mute and Solo, so an arrow reaches it from them.
                let others: Vec<_> = spots.iter().filter(|spot| spot.key != "wave 1").collect();
                assert!(others.len() >= 3, "{others:?}");
                for other in others {
                    assert!(wave.rect.top() >= other.rect.bottom() - 0.5, "{other:?}");
                }
            }
        }
    }

    /// A trace fills its columns from the strike, its loudest sample at the edge, and keeps the
    /// signature it was given; silence draws flat.
    #[test]
    fn a_trace_is_scaled_to_its_loudest_sample() {
        let mut n = 0_usize;
        let trace = Trace::render(7, || {
            n += 1;
            // A decaying alternation: loudest at the strike.
            let sign = if n.is_multiple_of(2) { 1.0 } else { -1.0 };
            sign * 0.5 * (-(n as f32) / 4_000.0).exp()
        });
        assert_eq!(trace.signature, 7);
        assert_eq!(n, FRAMES, "every frame of the two seconds is read");
        let loudest = trace
            .high
            .iter()
            .chain(&trace.low)
            .fold(0.0_f32, |a, s| a.max(s.abs()));
        assert!((loudest - 1.0).abs() < 1.0e-6, "{loudest}");
        assert!(trace.high[0] > trace.high[BINS - 1]);
        let silent = Trace::render(0, || 0.0);
        assert!(silent.high.iter().chain(&silent.low).all(|s| *s == 0.0));
    }
}
