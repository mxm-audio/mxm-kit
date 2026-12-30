//! The keyboard cursor: a card, a parameter inside it, and the value.
//!
//! It reads the keys through the keyboard language (`navigation/language.rs`): the arrows move
//! parameter to parameter inside the card, VIEW + arrows card to card and up to the bars above the
//! cards, and a step key + arrows (or VALUE's) edit the parameter the cursor is on.
//!
//! # The map is a by-product of drawing, never an authored table
//!
//! Only one editor in the collection declares which parameter sits on which card, and a layout
//! that reflows would make eight more such tables wrong the first time a disclosure opened. So no
//! table: a control [`mark`]s itself as it paints, inside a [`card`] scope the paging renderer
//! opens and an [`at`] scope its plugin's binding opens. The registry is then exactly what is on
//! screen, including what a disclosure just revealed, because it *is* what was drawn.
//!
//! The cursor therefore acts on the **previous** frame's registry, which is how
//! [`crate::flow::drawn`] already works and is not a defect: a frame that had not been drawn yet
//! has no geometry to navigate.
//!
//! # It does not own the value
//!
//! This module moves a cursor and hands egui's focus to whatever it lands on. The value edit is
//! the focused control's own [`crate::control`] keyboard path, and the *size* of a step is the
//! parameter's, carried in [`crate::control::Steps`] by the plugin that owns it. Nothing here
//! knows what a parameter is.

use std::collections::HashMap;

use egui::{Id, Pos2, Rect, Response, Stroke, StrokeKind, Ui};

use crate::control::Press;
use crate::space::{HAIRLINE, RADIUS};
use crate::theme::Tokens;

mod language;
mod sheet;

/// One control, as the frame painted it.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// The [`crate::paging::Key`] of the card it was drawn in.
    pub card: u64,
    /// The parameter's permanent id — stable across a reflow, which an index is not.
    pub key: String,
    /// The complete parameter control. Multi-cell controls union every cell here.
    pub rect: Rect,
    /// The primary focus target, so the cursor can hand egui its focus.
    pub id: Id,
    /// Every focusable widget belonging to this parameter. A segmented control has one per cell.
    pub focus_ids: Vec<Id>,
    /// Where each of `focus_ids` was painted: a segmented control's cells, each a stop for the
    /// keyboard language's arrows.
    pub cells: Vec<Rect>,
    /// The cell the pointer took, of `focus_ids`, when `pointed`.
    pub pointed_cell: usize,
    /// The pointer pressed, dragged or clicked this control in the frame that drew it.
    ///
    /// Read from the control's own [`Response`], never from where the press landed: a press on a
    /// popup drawn over a knob belongs to the popup, and only the widget can say it was pressed.
    pub pointed: bool,
    /// A value, which a step key changes without VALUE (newDAWn's owner, 2026-10-09): every
    /// control [`mark`]s itself as one, and [`mark_unclaimed`]'s remove mark is not.
    pub value: bool,
    /// The editor's own widget, which the keyboard language operates while the cursor is on it
    /// ([`surface`]): a graph of points, not a value.
    pub surface: bool,
    /// One of the editor's items ([`item`]): a stop the plain arrows walk on and off, whose
    /// actions and verbs go to the editor.
    pub item: bool,
}

/// What the cursor is on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cursor {
    pub card: Option<u64>,
    pub key: Option<String>,
}

/// The cursor, plus what it remembers about cards it has left.
///
/// Held by the editor beside `view` and the text-entry buffers rather than in egui's memory:
/// `panel` is a free function over borrowed state precisely so a test can drive it and assert
/// where the cursor went.
#[derive(Clone, Debug, Default)]
pub struct State {
    cursor: Cursor,
    /// The parameter last visited on each card, so re-entering a card resumes rather than resets.
    remembered: HashMap<u64, String>,
    /// Set for the one frame a move happened, so focus is requested then and not every frame.
    moved: bool,
    /// The pointer moved the cursor while something else held the keyboard — an inert frame, a
    /// text field, an open menu — so the focus that move owes the control has not been handed over
    /// yet. The first frame free to hand it over does; a newer cursor move supersedes it.
    owed: bool,
    /// The keyboard language's engine, which the cursor reads keys through ([`language`]).
    language: Option<mxm_keys::Engine>,
    /// The cell of the parameter the cursor is on, of its `focus_ids`: the keyboard language stops
    /// on each cell of a segmented control, and OPEN presses the one the cursor is on.
    cell: usize,
    /// VIEW + arrows left the cards for a bar: which, counted from the top.
    bar: Option<usize>,
    /// A card VIEW + an arrow asked the renderer to show from another page, and the frames left
    /// to wait for it before the cursor stops waiting.
    awaiting: Option<(u64, u8)>,
    /// The cards the app bar draws (`paged_with_bar`): always on screen, never a page.
    bar_cards: Vec<u64>,
    /// VIEW + down just brought the cursor back from the bars to the cards.
    home: bool,
    /// The cursor among a bar's widgets.
    reach: crate::reach::State<usize>,
    /// F1's sheet of the keys is open (`sheet`).
    sheet: bool,
    /// What a move after a value edit left for the next frame ([`language::read`]).
    waiting: language::Waiting,
    /// The keymap [`use_shared_keymap`] read for the window, once the engine has it.
    keymap: Option<std::sync::Arc<mxm_keys::Keymap>>,
}

impl State {
    pub fn cursor(&self) -> &Cursor {
        &self.cursor
    }

    /// The card the cursor is on, for the renderer that draws its outline.
    pub fn card(&self) -> Option<u64> {
        self.cursor.card
    }

    pub fn parameter(&self) -> Option<&str> {
        self.cursor.key.as_deref()
    }

    /// The bar the cursor is in, counted from the top, when VIEW took it out of the cards.
    pub fn bar(&self) -> Option<usize> {
        self.bar
    }

    /// The cell of the parameter the cursor is on: 0, but for a segmented control's other cells.
    pub fn cell(&self) -> usize {
        self.cell
    }

    /// **A surface hands an arrow back**: the editor's own widget had nowhere to go that way (the
    /// first item of a row and ←, say), so the cursor steps off it as from a plain stop, in the
    /// frame the arrow was typed. Called after [`paged`] or [`paged_with_bar`] and before the
    /// cards draw, with the direction of the [`mxm_keys::Output::Navigate`] the surface read from
    /// [`surface_outputs`] and did not take.
    pub fn hand_back(&mut self, ctx: &egui::Context, direction: mxm_keys::Direction) {
        if self.bar.is_some() {
            return;
        }
        let spots = spots(ctx);
        move_any(self, &spots, language::dir(direction));
        if self.moved {
            focus(ctx, self, &spots);
            publish_target(ctx, self);
        }
    }

    /// **The cursor follows what the editor moved**: an item MOVE took to another place (a pad's
    /// sound to another cell, say) takes the cursor to `key`, a stop of the card it is on, in the
    /// frame the move ended. Called, as [`State::hand_back`] is, after [`paged`] or
    /// [`paged_with_bar`] and before the cards draw. A key the card did not draw last frame
    /// leaves the cursor where it is.
    pub fn go_to(&mut self, ctx: &egui::Context, key: &str) {
        let Some(card) = self.cursor.card else {
            return;
        };
        if self.bar.is_some() {
            return;
        }
        let spots = spots(ctx);
        let Some(spot) = spots
            .iter()
            .find(|spot| spot.card == card && spot.key == key)
        else {
            return;
        };
        self.settle(spot);
        self.moved = true;
        focus(ctx, self, &spots);
        publish_target(ctx, self);
    }

    fn settle(&mut self, spot: &Spot) {
        self.settle_cell(spot, 0);
    }

    fn settle_cell(&mut self, spot: &Spot, cell: usize) {
        self.cursor.card = Some(spot.card);
        self.cursor.key = Some(spot.key.clone());
        self.cell = cell.min(spot.focus_ids.len().saturating_sub(1));
        self.remembered.insert(spot.card, spot.key.clone());
    }
}

fn registry_id() -> Id {
    Id::new("mxm-navigation")
}
fn current_id() -> Id {
    registry_id().with("current")
}
fn last_id() -> Id {
    registry_id().with("last")
}
fn type_id() -> Id {
    registry_id().with("type")
}

/// OPEN on the parameter the cursor is on asks to type its value (design system §7.1's direct
/// entry; newDAWn's keyboard-reach plan, S12): whether it asked for `key`, the parameter being
/// drawn in this card, this frame. Its control's text entry opens, which the binding owns. The
/// request lasts the frame it was made in.
pub fn take_type(ui: &Ui, key: &str) -> bool {
    let card = ui.ctx().data(|d| d.get_temp::<u64>(card_id()));
    ui.ctx().data_mut(|d| {
        let asked = d
            .get_temp::<(u64, String)>(type_id())
            .is_some_and(|(at, asked)| Some(at) == card && asked == key);
        if asked {
            d.remove::<(u64, String)>(type_id());
        }
        asked
    })
}

/// MENU on a parameter: its control's right-click menu, as in newDAWn (a knob's or slider's *Type a
/// value*; design system §7.1).
fn open_menu(ctx: &egui::Context, state: &State) {
    let spots = spots(ctx);
    if let Some(spot) = current_spot(state, &spots) {
        let id = spot.focus_ids.get(state.cell).copied().unwrap_or(spot.id);
        crate::reach::ask_menu_for(ctx, id);
    }
}

fn ask_type(ctx: &egui::Context, state: &State) {
    if let (Some(card), Some(key)) = (state.cursor.card, state.cursor.key.clone()) {
        ctx.data_mut(|d| d.insert_temp(type_id(), (card, key)));
    }
}

fn leave_id() -> Id {
    registry_id().with("leave")
}

/// VIEW past the editor's edge asks for the keys to go back to the host's window (newDAWn's
/// `plans/plan-keyboard-reach.md`, S11): whether it asked, since the last call. The language only
/// asks, knowing no windows; the window's owner takes the request and hands the keys over, each
/// frame (`mxm-editor`, through baseview's `WindowContext::focus_owner`).
pub fn take_leave(ctx: &egui::Context) -> bool {
    ctx.data_mut(|data| data.remove_temp::<bool>(leave_id()))
        .unwrap_or(false)
}

fn ask_leave(ctx: &egui::Context) {
    ctx.data_mut(|data| data.insert_temp(leave_id(), true));
}

fn card_id() -> Id {
    registry_id().with("card")
}
fn scope_id() -> Id {
    registry_id().with("scope")
}
fn outline_id() -> Id {
    registry_id().with("outline")
}
fn running_id() -> Id {
    registry_id().with("running")
}
fn target_id() -> Id {
    registry_id().with("target")
}
fn shown_id() -> Id {
    registry_id().with("shown")
}
fn bars_current_id() -> Id {
    registry_id().with("bars current")
}
fn bars_last_id() -> Id {
    registry_id().with("bars last")
}
fn keymap_id() -> Id {
    Id::new("mxm-ui navigation keymap")
}

/// The window's keys are the keymap in use in the shared folder (`crate::keymaps`), the one the
/// DAW and every MXM editor read, read once here: called where an editor's window is built, beside
/// `theme::apply`, so it is read when the window opens and a test that draws a panel keeps the
/// default keymap.
pub fn use_shared_keymap(ctx: &egui::Context) {
    if let Some(folder) = crate::keymaps::folder() {
        use_keymap_in(ctx, &folder);
    }
}

/// [`use_shared_keymap`], from another folder: a test's.
pub fn use_keymap_in(ctx: &egui::Context, folder: &std::path::Path) {
    let keymap = std::sync::Arc::new(crate::keymaps::in_use(folder).keymap);
    ctx.data_mut(|data| data.insert_temp(keymap_id(), keymap));
}

/// The keys an editor reads itself, past the keymap: F1, the sheet of keys (`navigation/sheet.rs`);
/// Home and End, a value's ends, and Command with Backspace, its default (`control.rs`). Matched as
/// `consume_key` matches them.
const OWN_KEYS: [(egui::Modifiers, egui::Key); 4] = [
    (egui::Modifiers::NONE, egui::Key::F1),
    (egui::Modifiers::NONE, egui::Key::Home),
    (egui::Modifiers::NONE, egui::Key::End),
    (egui::Modifiers::COMMAND, egui::Key::Backspace),
];

fn chords_id() -> Id {
    registry_id().with("claimed chords")
}

/// Names the Command chords the editor reads itself from now on (undo and redo, select all, the
/// clipboard, each read with `consume_key`), so [`takes_key`] claims them for its window and a host
/// hands them over instead of keeping them; an empty list gives them back. Matched as
/// `consume_key` matches them, so a pattern without Shift also claims the chord with it. An editor
/// names a chord only where it reads it, so the host keeps its own undo everywhere else. Called
/// each frame, it stores nothing while the list is unchanged.
pub fn claim_chords(ctx: &egui::Context, chords: &[(egui::Modifiers, egui::Key)]) {
    ctx.data_mut(|data| {
        let same = data
            .get_temp::<std::sync::Arc<[(egui::Modifiers, egui::Key)]>>(chords_id())
            .is_some_and(|claimed| *claimed == *chords);
        if !same {
            data.insert_temp(chords_id(), std::sync::Arc::<[_]>::from(chords));
        }
    });
}

/// Whether the editor takes `key` in this window, by the rule its own reading of the keys keeps: an
/// arrow, or a key the keymap in use gives a job, and no chord with Command or Alt; or one of the
/// keys it reads itself ([`OWN_KEYS`]), or a chord it claimed ([`claim_chords`]). What an editor
/// answers a host that offers it a key rather
/// than letting its window have it (Ableton Live 11.3.13 handed a VST3 editor its letters and Shift
/// with the arrows that way), and which keys its window keeps when it has them (Live 11.3.25 hands
/// it every key, and the rest go back: baseview's *Keys the editor ignores go to the host*). A key
/// the editor doesn't use stays the host's: Live plays it, or starts its transport.
pub fn takes_key(ctx: &egui::Context, key: egui::Key, modifiers: egui::Modifiers) -> bool {
    if OWN_KEYS
        .iter()
        .any(|(pattern, own)| *own == key && modifiers.matches_logically(*pattern))
    {
        return true;
    }
    let claimed = ctx
        .data(|data| data.get_temp::<std::sync::Arc<[(egui::Modifiers, egui::Key)]>>(chords_id()));
    if claimed.is_some_and(|claimed| {
        claimed
            .iter()
            .any(|(pattern, own)| *own == key && modifiers.matches_logically(*pattern))
    }) {
        return true;
    }
    if modifiers.command || modifiers.alt {
        return false;
    }
    let Some(key) = language::to_key(key) else {
        return false;
    };
    if key.direction().is_some() {
        return true;
    }
    match ctx.data(|data| data.get_temp::<std::sync::Arc<mxm_keys::Keymap>>(keymap_id())) {
        Some(keymap) => keymap.job(key).is_some(),
        None => mxm_keys::Keymap::default().job(key).is_some(),
    }
}

fn value_keys_id() -> Id {
    registry_id().with("value keys")
}

/// Records a bar drawn above the cards — the app bar, the view bar — so the keyboard language's
/// VIEW can reach its widgets. The shell calls it inside each bar's panel.
pub fn bar(ui: &Ui) {
    let entry = (ui.unique_id(), ui.max_rect());
    ui.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<(Id, Rect)>>(bars_current_id())
            .push(entry);
    });
}

/// The bars the last frame drew, from the top.
fn bars(ctx: &egui::Context) -> Vec<(Id, Rect)> {
    let mut bars = ctx.data(|d| {
        d.get_temp::<Vec<(Id, Rect)>>(bars_last_id())
            .unwrap_or_default()
    });
    bars.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    bars
}

/// What the keyboard language asks of the parameter the cursor is on, this frame: VALUE's steps,
/// the end of the gesture (kept or cancelled), and DELETE's reset to the default.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ValueKeys {
    pub presses: Vec<Press>,
    pub keep: bool,
    pub cancel: bool,
    pub reset: bool,
}

fn publish_value_keys(ctx: &egui::Context, keys: ValueKeys) {
    ctx.data_mut(|d| d.insert_temp(value_keys_id(), keys));
}

/// Takes this frame's value keys, for the control the cursor is on.
pub(crate) fn take_value_keys(ctx: &egui::Context) -> ValueKeys {
    ctx.data_mut(|d| d.remove_temp::<ValueKeys>(value_keys_id()))
        .unwrap_or_default()
}

/// Whether the cursor is currently *shown*, as opposed to merely positioned.
///
/// **Where the keyboard is and whether to draw it are two facts, and this crate used to have
/// one.** The cursor lands on the first control the moment an editor first paints, so every panel
/// in the collection opened with a card ringed and a knob focused that nobody had asked for, and
/// the ring stayed put through an entire session of mouse work. The owner reported it on the
/// grain-fx panel (2026-09-11): *"this should not start with a border ... the border should only
/// appear when the user starts keyboard navigation and editing."*
///
/// So the position is kept and only the paint is withheld. [`run`] hides it on any pointer press
/// and shows it on any keyboard gesture, which is the web's `:focus-visible` rule and what §11
/// means by *keyboard focus is always visible*: visible to whoever is using the keyboard.
///
/// **The position survives being hidden, and that is the point of separating them.** A knob turned
/// with the mouse is still the cursor's parameter, so the very next arrow press edits *that* value
/// and reveals the cursor already sitting on it — no keystroke is spent arriving, which is the
/// whole speed of the feature.
pub fn shown(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(shown_id()).unwrap_or(false))
}

/// Hides the cursor. Called on a pointer press, wherever the press landed.
fn conceal(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(shown_id(), false));
}

/// Shows the cursor. Called when a key that drives it is pressed.
fn reveal(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(shown_id(), true));
}

/// Whether a cursor is driving this context, set by [`run`] and read by [`crate::control`].
///
/// Where a cursor runs, the keyboard language owns the arrows: they move the cursor, and VALUE +
/// an arrow edits the value. Where none does — the player, a cardless surface such as Parameters
/// — a bare arrow edits the focused control itself, because taking that away and giving nothing
/// back would leave those surfaces with no keyboard editing at all.
pub fn running(ui: &Ui) -> bool {
    ui.ctx()
        .data(|d| d.get_temp::<bool>(running_id()).unwrap_or(false))
}

/// Whether the control being painted is the cursor's parameter target.
///
/// Keyboard behavior cannot depend solely on egui focus. A custom painted control can remain the
/// navigation target while none of its generated responses retains native focus between frames.
pub fn keyboard_target(ui: &Ui) -> bool {
    let (Some(card), Some(key)) = (
        ui.ctx().data(|d| d.get_temp::<u64>(card_id())),
        ui.ctx().data(|d| d.get_temp::<String>(scope_id())),
    ) else {
        return false;
    };
    ui.ctx()
        .data(|d| d.get_temp::<(u64, String)>(target_id()))
        .is_some_and(|target| target.0 == card && target.1 == key)
}

/// Opens the card a control is being drawn in. The paging renderer calls this; a plugin does not.
///
/// Nested cards do not exist (§3.3 nests *groups*, one level, and a group is not a card), so this
/// sets rather than pushes.
pub fn card<R>(ui: &mut Ui, key: u64, body: impl FnOnce(&mut Ui) -> R) -> R {
    ui.ctx().data_mut(|d| d.insert_temp(card_id(), key));
    let out = body(ui);
    ui.ctx().data_mut(|d| d.remove::<u64>(card_id()));
    out
}

/// Opens a card drawn in the app bar, above the paging renderer: design system §3.1 puts the master
/// output there. It is [`card`] plus a record of where it was painted, because the renderer's
/// report, which gives every other card its geometry, cannot see the bar. `body` returns the
/// painted rectangle. [`paged_with_bar`] reads it back next frame. `key` must not collide with a
/// paging card key.
pub fn bar_card(ui: &mut Ui, key: u64, body: impl FnOnce(&mut Ui) -> Rect) {
    let rect = card(ui, key, body);
    ui.ctx().data_mut(|d| d.insert_temp(bar_rect_id(key), rect));
    crate::dev::bar_card(ui.ctx(), key, rect);
}

/// Takes a bar card the bar did not draw this frame out of the cursor's sequence — one the app
/// bar moved into its `…` menu (`shell::product_actions`). Its rectangle is last frame's
/// otherwise, and the cursor would stop on a card that is no longer there.
pub fn bar_card_absent(ctx: &egui::Context, key: u64) {
    ctx.data_mut(|d| d.remove::<Rect>(bar_rect_id(key)));
}

fn bar_rect_id(key: u64) -> Id {
    registry_id().with(("bar", key))
}

/// Names the parameter whose control is about to be drawn — **or an editor control that acts on
/// parameters without being one**, keyed by what it acts on: a route slot's `‹ modulate ›`, which
/// takes a free slot for its target (`"modulate <target>"` in the slot editors). It joins the
/// cursor as a parameter's control does, and an editor's coverage list names it too.
///
/// The plugin's binding opens this, because the permanent id is the plugin's to know. Without it a
/// control paints exactly as before and simply does not join the registry — which is what keeps
/// this rollout per-editor rather than all-or-nothing.
pub fn at<R>(ui: &mut Ui, key: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    ui.ctx()
        .data_mut(|d| d.insert_temp(scope_id(), key.to_owned()));
    let out = body(ui);
    ui.ctx().data_mut(|d| d.remove::<String>(scope_id()));
    out
}

/// Draws an editor-only control inside a parameter's scope without joining the registry.
///
/// A picker that chooses *which* parameter a control edits is not itself a parameter and has no
/// permanent id, but it is drawn inside the owning parameter's [`at`] scope — mxm-mono-08's routing
/// slider carries its source menu on its own name line. Left alone it would register as a second
/// cell of that parameter and then answer the keys meant for the parameter. This closes the scope
/// for its body: nothing inside marks, and [`keyboard_target`] is false there.
pub fn aside<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    let held = ui.ctx().data(|d| d.get_temp::<String>(scope_id()));
    ui.ctx().data_mut(|d| d.remove::<String>(scope_id()));
    let out = body(ui);
    if let Some(key) = held {
        ui.ctx().data_mut(|d| d.insert_temp(scope_id(), key));
    }
    out
}

/// Records a focusable control at its painted rectangle. Called by the controls in
/// [`crate::control`], once each, on the response that carries their focus.
///
/// **It also records whether the pointer took the control this frame** — pressed it, dragged it or
/// clicked it — and [`run`] then moves the cursor there. egui gives a painted control no keyboard
/// focus when it is clicked or dragged (only its text and drag-value widgets ask for it), so a
/// cursor that followed focus alone stayed on the previous parameter, hidden, and the next arrow
/// edited that one instead of the knob just turned. The owner's report, 2026-09-23: *"When I click
/// on a parameter, or move it with the mouse it should immediately be possible to edit that
/// parameter with the arrow keys."*
///
/// Silently does nothing outside a [`card`] and an [`at`] scope, and during the paging renderer's
/// measurement pass — that pass draws into a separate, inputless context and its geometry is not
/// on screen.
pub fn mark(ui: &Ui, response: &Response, rect: Rect) {
    let pointed = response.is_pointer_button_down_on() || response.clicked();
    register(ui, response.id, rect, pointed, Kind::Value);
}

/// [`mark`], for a control a press must not select: `control::remove_mark`, whose press deletes
/// the row it sits on, so the cursor would be left on a parameter that is gone.
pub fn mark_unclaimed(ui: &Ui, id: Id, rect: Rect) {
    register(ui, id, rect, false, Kind::Plain);
}

/// Records one of the editor's **items** (a row of a list, a cell holding a sound) as a stop of
/// the cursor: **the plain arrows walk on and off it** as they do a parameter's, and MENU opens
/// the context menu its response carries, as a marked control's does. **Its actions and verbs go
/// to the editor** ([`item_outputs`]): OPEN, ADD, REMOVE, DELETE and RIPPLE, the steps of MOVE,
/// DUPLICATE and EXTENT, and the gesture's end (OUT, BACK), instead of typing a value, being
/// dropped or setting a value back. A popup or a text field opening ends an armed verb on it, as
/// on a [`surface`]. It is not a value: a step key off a verb is the language's coarse move.
/// Inside a [`card`] or [`bar_card`] and an [`at`] scope, as a control is; a press on it moves the
/// cursor there.
pub fn item(ui: &Ui, response: &Response, rect: Rect) {
    let pointed = response.is_pointer_button_down_on() || response.clicked();
    register(ui, response.id, rect, pointed, Kind::Item);
}

fn item_id() -> Id {
    registry_id().with("item")
}

/// What the keyboard language did this frame on the [`item`] the cursor is on, in the order
/// pressed: the item is the one [`State::parameter`] names. Read once a frame, after [`paged`] or
/// [`paged_with_bar`], as [`surface_outputs`] is.
pub fn item_outputs(ctx: &egui::Context) -> Vec<mxm_keys::Output> {
    ctx.data_mut(|d| d.remove_temp::<Vec<mxm_keys::Output>>(item_id()))
        .unwrap_or_default()
}

fn push_item(ctx: &egui::Context, output: mxm_keys::Output) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<mxm_keys::Output>>(item_id())
            .push(output)
    });
}

fn own_keys_id() -> Id {
    registry_id().with("own keys")
}

/// What one key does on an editor's own stops, for F1's sheet: the keys, each a job the keymap
/// places or a word such as an arrow, and what they do.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnLine {
    pub keys: Vec<KeyName>,
    pub does: String,
}

/// A key as F1's sheet names it: the key the keymap in use puts `Job` on, or the text itself.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyName {
    Job(mxm_keys::Job),
    Text(String),
}

/// **An editor's own lines for F1's sheet**: a section a title and its lines, for what its jobs do
/// on its [`item`]s and [`surface`]s, shown in place of the sheet's general *On the editor's own
/// view*, and the jobs named on the sheet's keyboard. Given each frame the editor draws, as
/// [`claim_chords`] is; an empty list gives the sheet's own lines back.
pub fn own_keys(ctx: &egui::Context, sections: &[(String, Vec<OwnLine>)]) {
    ctx.data_mut(|data| {
        let same = data
            .get_temp::<std::sync::Arc<[(String, Vec<OwnLine>)]>>(own_keys_id())
            .is_some_and(|given| *given == *sections);
        if !same {
            data.insert_temp(own_keys_id(), std::sync::Arc::<[_]>::from(sections));
        }
    });
}

fn own_keys_given(ctx: &egui::Context) -> std::sync::Arc<[(String, Vec<OwnLine>)]> {
    ctx.data(|data| data.get_temp::<std::sync::Arc<[(String, Vec<OwnLine>)]>>(own_keys_id()))
        .unwrap_or_else(|| std::sync::Arc::from(Vec::new()))
}

/// Records the editor's own widget — a graph of points, a canvas — as one stop of the cursor that
/// **the keyboard language operates directly**: while the cursor is on it, every output but VIEW
/// and `Begin` goes to the editor ([`surface_outputs`]) instead of moving the cursor or a value.
/// That is the arrows, MICRO's start and end edges (`Within`), every verb's steps (DUPLICATE's too,
/// which a value has no use for), the gesture's end, the actions and BACK; VIEW still goes card to
/// card. `Begin` is dropped here as everywhere: a gesture begins at its first step.
/// Inside a [`card`] or [`bar_card`] and an [`at`] scope, as a control is; a press on it moves the
/// cursor there. It is not a value: a step key off a verb is the language's coarse move.
pub fn surface(ui: &Ui, response: &Response, rect: Rect) {
    let pointed = response.is_pointer_button_down_on() || response.clicked();
    register(ui, response.id, rect, pointed, Kind::Surface);
}

/// What a registered stop is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Value,
    Plain,
    Surface,
    Item,
}

fn surface_id() -> Id {
    registry_id().with("surface")
}

/// What the keyboard language did this frame on the [`surface`] the cursor is on, in the order
/// pressed. Read once a frame, after [`paged`] or [`paged_with_bar`] and before the surface is
/// drawn, so its moves land in the frame they were typed.
pub fn surface_outputs(ctx: &egui::Context) -> Vec<mxm_keys::Output> {
    ctx.data_mut(|d| d.remove_temp::<Vec<mxm_keys::Output>>(surface_id()))
        .unwrap_or_default()
}

fn push_surface(ctx: &egui::Context, output: mxm_keys::Output) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<mxm_keys::Output>>(surface_id())
            .push(output)
    });
}

fn register(ui: &Ui, id: Id, rect: Rect, pointed: bool, kind: Kind) {
    let (Some(card), Some(key)) = (
        ui.ctx().data(|d| d.get_temp::<u64>(card_id())),
        ui.ctx().data(|d| d.get_temp::<String>(scope_id())),
    ) else {
        return;
    };
    ui.ctx().data_mut(|d| {
        let spots = d.get_temp_mut_or_default::<Vec<Spot>>(current_id());
        if let Some(spot) = spots
            .iter_mut()
            .find(|spot| spot.key == key && spot.card == card)
        {
            // A segmented parameter paints one response per cell. It is one navigation target:
            // keep the first cell as the target, but use the union for geometry and remember every
            // cell so clicking any of them can move the cursor to this parameter.
            spot.rect = spot.rect.union(rect);
            if !spot.focus_ids.contains(&id) {
                spot.focus_ids.push(id);
                spot.cells.push(rect);
            }
            if pointed {
                spot.pointed = true;
                spot.pointed_cell = spot.focus_ids.iter().position(|&f| f == id).unwrap_or(0);
            }
            return;
        }
        spots.push(Spot {
            card,
            key,
            rect,
            id,
            focus_ids: vec![id],
            cells: vec![rect],
            pointed,
            pointed_cell: 0,
            value: kind == Kind::Value,
            surface: kind == Kind::Surface,
            item: kind == Kind::Item,
        });
    });
}

/// The card open where something is drawing: what `dev` files a layout tree's leaf under.
pub(crate) fn open_card(ctx: &egui::Context) -> Option<u64> {
    ctx.data(|d| d.get_temp::<u64>(card_id()))
}

/// The card and parameter scope open where a control is drawing, as [`register`] reads it: what
/// `dev` keys a control's note by, so the note and the registry entry share a key.
pub(crate) fn scope(ctx: &egui::Context) -> Option<(u64, String)> {
    let card = ctx.data(|d| d.get_temp::<u64>(card_id()))?;
    let key = ctx.data(|d| d.get_temp::<String>(scope_id()))?;
    Some((card, key))
}

/// What the last frame drew, read before this frame's [`run`] rolls it into [`spots`]; `None` while
/// no cursor runs ([`stop`]). For `dev`'s snapshot, taken before the panel draws.
pub(crate) fn drawn(ctx: &egui::Context) -> Option<Vec<Spot>> {
    ctx.data(|d| d.get_temp::<bool>(running_id()))?;
    Some(ctx.data(|d| d.get_temp::<Vec<Spot>>(current_id()).unwrap_or_default()))
}

/// The registry as the previous frame left it.
pub fn spots(ctx: &egui::Context) -> Vec<Spot> {
    ctx.data(|d| d.get_temp::<Vec<Spot>>(last_id()).unwrap_or_default())
}

/// A move the keyboard language asked for. VALUE's presses are not here: they go to the control
/// the cursor is on, as [`ValueKeys`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Card(Dir),
    /// The keyboard language's bare arrow: the next parameter that way in the card, ← → only along
    /// its row.
    Any(Dir),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    const fn forward(self) -> bool {
        matches!(self, Self::Right | Self::Down)
    }
}

/// Moves the cursor, and hands egui's focus to where it lands.
///
/// `order` is every card key in the paging plan's category-first order, flattened across pages;
/// `cards` is the report's exact visible `(key, rectangle)` list. A page is where a card happens to
/// sit at this width, not a boundary the cursor respects. Crossing one returns the card that must be
/// shown, and the caller asks the paging renderer for it.
///
/// `inert` suspends the whole layer — while the preset browser is open, while a value is being
/// typed, or whenever another surface owns the keyboard.
#[must_use]
pub fn run(
    ctx: &egui::Context,
    state: &mut State,
    order: &[u64],
    cards: &[(u64, Rect)],
    inert: bool,
) -> Option<u64> {
    // Roll the registry: what the last frame drew becomes what this frame navigates. An OPEN no
    // parameter took last frame is over.
    ctx.data_mut(|d| d.remove::<(u64, String)>(type_id()));
    ctx.data_mut(|d| {
        let current = d.get_temp::<Vec<Spot>>(current_id()).unwrap_or_default();
        if !current.is_empty() {
            d.insert_temp(last_id(), current);
        }
        d.insert_temp(current_id(), Vec::<Spot>::new());
        let bars = d
            .get_temp::<Vec<(Id, Rect)>>(bars_current_id())
            .unwrap_or_default();
        d.insert_temp(bars_last_id(), bars);
        d.insert_temp(bars_current_id(), Vec::<(Id, Rect)>::new());
    });
    state.reach.begin(ctx);

    // Declared even while inert: the editor still has a cursor, it is merely suspended, and the
    // controls must not fall back to their cursorless arrow handling for one frame because the
    // preset browser happens to be open.
    ctx.data_mut(|d| d.insert_temp(running_id(), true));

    // **A pointer press puts the cursor away, wherever it landed, and it is hidden before the
    // inert check on purpose.** A click into the preset browser is still somebody reaching for the
    // mouse, and leaving a stale ring behind the browser is the very thing the owner reported.
    if ctx.input(|input| input.pointer.any_pressed()) {
        conceal(ctx);
    }

    state.moved = false;
    let spots = spots(ctx);

    // **Follow the pointer.** A control the pointer pressed, dragged or clicked in the last frame
    // is where the keyboard is now, so the next VALUE press edits the knob just turned rather than
    // the parameter the cursor was left on. egui never focuses a painted control for a click, so
    // this cannot come from the focus-follow below; the registry records it instead (see [`mark`]).
    //
    // **Before the inert return, and position only.** A gesture whose next frame is inert — a value
    // opened for typing, the preset browser in front — would otherwise be lost, because the control
    // is not redrawn while its entry is open. The focus the move owes is handed over later, on the
    // first frame nothing else holds the keyboard.
    let pointed = spots.iter().find(|spot| spot.pointed);
    if let Some(spot) = pointed {
        if state.cursor.card != Some(spot.card)
            || state.cursor.key.as_deref() != Some(&spot.key)
            || state.cell != spot.pointed_cell
        {
            state.settle_cell(spot, spot.pointed_cell);
        }
        let focused = ctx.memory(|m| m.focused());
        state.owed = !focused.is_some_and(|id| spot.focus_ids.contains(&id));
    }

    // **A text field or an open popup owns the keyboard**, exactly as the editor's own `inert`
    // surfaces do: a long selector's search field takes the arrows and the letters as text, and
    // any open list walks its rows with the arrows. The cursor neither reveals nor takes a key
    // while either is up, and the pointer's owed focus waits for them to close.
    //
    // `Popup::is_any_open` and not `Context::any_popup_open`: this runs before anything is drawn,
    // and the context's answer is built from the popups drawn so far in this pass — none yet.
    // egui's memory keeps a menu's open state from frame to frame. A menu walks with egui's own
    // focus: ↑ ↓ row to row, Enter or Space clicks the focused one, its current row taking the
    // focus as it opens (mxm-fx-eq-n's band menu, the owner, 2026-10-15; a control's *Type a
    // value*).
    let inert = inert || ctx.text_edit_focused() || egui::Popup::is_any_open(ctx);

    // **BACK during a mouse drag cancels it, before the inert return** (`crate::drag`): egui has
    // already ended a drag on `Escape` this frame, and a surface holding the keyboard — a focused
    // canvas — must not keep that drag's value either.
    // The window's keymap first, so BACK, F1's sheet and the keys read it.
    language::use_keymap(ctx, state, keymap_id());
    let back_spent = language::escape_is_back(state) && crate::drag::notice_escape(ctx);

    // **F1 shows and hides the keys** (`sheet`), whatever holds the keyboard, and `Escape` closes
    // the sheet before anything else hears it.
    let mut open = state.sheet;
    sheet::keys(ctx, &mut open);
    let surfaces = spots.iter().any(|spot| spot.surface);
    let own = own_keys_given(ctx);
    sheet::show(
        ctx,
        &mut open,
        language::engine(state).keymap(),
        surfaces,
        &own,
    );
    state.sheet = open;

    // **MENU closes an open menu, as BACK does** (newDAWn's owner, 2026-10-14): egui closes a
    // popup on `Escape` by itself, not on MENU's key, and the cursor is inert while one is open.
    // A text field with the keyboard keeps the key, as the letter it types.
    if egui::Popup::is_any_open(ctx) && !ctx.text_edit_focused() {
        let menu_keys: Vec<mxm_keys::Key> = language::engine(state)
            .keymap()
            .keys(mxm_keys::Job::Action(mxm_keys::Action::Menu))
            .collect();
        let pressed = ctx.input_mut(|input| {
            let at = input.events.iter().position(|event| {
                matches!(
                    event,
                    egui::Event::Key { key, physical_key, pressed: true, repeat: false, modifiers }
                        if !modifiers.command
                            && !modifiers.alt
                            && language::to_key(physical_key.unwrap_or(*key))
                                .is_some_and(|key| menu_keys.contains(&key))
                )
            });
            if let Some(at) = at {
                input.events.remove(at);
            }
            at.is_some()
        });
        if pressed {
            egui::Popup::close_all(ctx);
        }
    }
    if inert {
        // The interrupt keeps whatever was armed. A surface hears that end as it heard the
        // gesture's steps, so the editor's own transaction closes too.
        let surface =
            state.bar.is_none() && current_spot(state, &spots).is_some_and(|spot| spot.surface);
        let item = state.bar.is_none() && current_spot(state, &spots).is_some_and(|spot| spot.item);
        // The keys let go meanwhile are let go to the engine too, whose answers are nothing now: a
        // key held as the keyboard was taken (MENU opening its menu) must not be thought still
        // down, or its next press reads as the key repeating, and does nothing.
        let released: Vec<mxm_keys::Key> = ctx.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Key {
                        key,
                        physical_key,
                        pressed: false,
                        ..
                    } => language::to_key(physical_key.unwrap_or(*key)),
                    _ => None,
                })
                .collect()
        });
        if let Some(engine) = state.language.as_mut() {
            let ended = engine.interrupt();
            if surface {
                for output in ended {
                    push_surface(ctx, output);
                }
            } else if item {
                for output in ended {
                    push_item(ctx, output);
                }
            }
            for key in released {
                let _ = engine.release(key);
            }
        }
        clear_target(ctx);
        return None;
    }

    // A key brings it back — *after* the inert check, because while the browser is open or a
    // value is being typed the arrows are that surface's and say nothing about this cursor. The
    // keyboard language reveals it as it reads its keys.

    if spots.is_empty() {
        clear_target(ctx);
        return None;
    }

    // Follow egui's focus: a registered cell that took focus some other way moves the cursor to
    // it, so the two never disagree about where the keyboard is. **Not in a frame the pointer
    // claimed a control**: egui gives up focus on a click but not on a drag, so the knob the cursor
    // was on can still hold it while another is dragged, and following it would undo the
    // pointer's move.
    let focused = ctx.memory(|m| m.focused());
    if pointed.is_none()
        && let Some(id) = focused
        && let Some(spot) = spots.iter().find(|s| s.focus_ids.contains(&id))
    {
        let cell = spot.focus_ids.iter().position(|&f| f == id).unwrap_or(0);
        if state.cursor.card != Some(spot.card)
            || state.cursor.key.as_deref() != Some(&spot.key)
            || state.cell != cell
        {
            state.settle_cell(spot, cell);
        }
    }

    // Hand over the focus a pointer move owed, now that nothing else holds the keyboard.
    if state.owed {
        state.owed = false;
        state.moved = true;
    }

    // **The page changed under the cursor** — a tab chosen from the view bar, or with the mouse —
    // so its card is not drawn any more: it goes to the first card of the page shown, where it was
    // last on it. Not while a card asked for is on its way (the owner, 2026-10-07: back from the
    // tabs the cursor was on nothing, and a card jump started from a card off screen). Before the
    // keys, so each key moves the cursor from where it is drawn.
    if state.bar.is_none() {
        if let Some((card, left)) = state.awaiting {
            let arrived = cards.iter().any(|(key, _)| *key == card);
            state.awaiting = (!arrived && left > 0).then_some((card, left - 1));
        }
        let home = std::mem::take(&mut state.home);
        if state.awaiting.is_none()
            && let Some(card) = state.cursor.card
            && (!cards.iter().any(|(key, _)| *key == card)
                || (home && state.bar_cards.contains(&card)))
            && let Some(first) = order.iter().find(|key| {
                !state.bar_cards.contains(key) && cards.iter().any(|(visible, _)| visible == *key)
            })
        {
            enter(state, &spots, *first);
        }

        // A cursor that has never landed starts on the first thing drawn, so the first keystroke
        // is never spent arriving.
        if state.cursor.key.is_none() {
            // On the page's first card rather than a parameter in the app bar, which VIEW reaches
            // (the owner, 2026-10-07: it started on Output).
            let first = spots
                .iter()
                .find(|spot| !state.bar_cards.contains(&spot.card))
                .or(spots.first());
            if let Some(first) = first {
                state.settle(first);
                state.moved = true;
            }
        }
    }

    // The keys, one at a time: each one's moves land before the next is read, and the engine hears
    // before each whether the cursor is on a value.
    let mut show = None;
    let on_value = |state: &State| match state.bar {
        Some(bar) => bars(ctx).get(bar).is_some_and(|&(ui, _)| {
            state
                .reach
                .on_value_in(bar, crate::reach::Region::Inside(ui))
        }),
        None => current_spot(state, &spots).is_some_and(|spot| spot.value),
    };
    let mut apply = |state: &mut State, step: Step| match step {
        Step::Card(dir) => {
            if let Some(wanted) = move_card(state, &spots, order, cards, dir) {
                show = Some(wanted);
                state.awaiting = Some((wanted, 4));
            }
        }
        Step::Any(dir) => move_any(state, &spots, dir),
    };
    let on_surface = |state: &State| {
        state.bar.is_none() && current_spot(state, &spots).is_some_and(|spot| spot.surface)
    };
    let on_item = |state: &State| {
        state.bar.is_none() && current_spot(state, &spots).is_some_and(|spot| spot.item)
    };
    language::read(
        ctx,
        state,
        back_spent,
        &on_value,
        &language::Stops {
            surface: &on_surface,
            item: &on_item,
        },
        &mut apply,
    );

    // In a bar, the cards keep their place but give up the keyboard, and the bar's own cursor is
    // outlined over it while the keyboard is in use.
    if let Some(bar) = state.bar {
        clear_target(ctx);
        let region = bars(ctx)
            .get(bar)
            .map(|&(ui, _)| crate::reach::Region::Inside(ui));
        state.reach.show(bar, region);
        if shown(ctx)
            && let Some((widget, _)) = &state.reach.now
        {
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                registry_id().with("bar cursor"),
            ))
            .rect_stroke(
                widget.rect.expand(2.0),
                RADIUS,
                Stroke::new(2.0, ctx.global_style().visuals.selection.stroke.color),
                StrokeKind::Outside,
            );
        }
        return None;
    }
    focus(ctx, state, &spots);
    publish_target(ctx, state);
    show
}

fn publish_target(ctx: &egui::Context, state: &State) {
    ctx.data_mut(
        |data| match (state.cursor.card, state.cursor.key.as_ref()) {
            (Some(card), Some(key)) => {
                data.insert_temp(target_id(), (card, key.clone()));
            }
            _ => data.remove::<(u64, String)>(target_id()),
        },
    );
}

fn clear_target(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<(u64, String)>(target_id()));
}

/// Stops this context's cursor layer and gives the controls back their cursorless keyboard
/// behavior.
///
/// Used by cardless surfaces such as the developer Parameters list. Clearing the paint registry is
/// deliberate: retaining the last musician page would let invisible cards consume its arrows.
pub fn stop(ctx: &egui::Context) {
    // The reveal flag is deliberately *not* cleared, and is kept current here: a cardless surface
    // is where somebody clicks around for a while, and the card page they return to must not light
    // up because this surface stopped watching the mouse.
    if ctx.input(|input| input.pointer.any_pressed()) {
        conceal(ctx);
    }
    ctx.data_mut(|d| {
        d.remove::<bool>(running_id());
        d.remove::<Vec<Spot>>(current_id());
        d.remove::<Vec<Spot>>(last_id());
        d.remove::<(u64, String)>(target_id());
        d.remove::<u64>(outline_id());
        d.remove::<Vec<(Id, Rect)>>(bars_current_id());
        d.remove::<Vec<(Id, Rect)>>(bars_last_id());
    });
}

/// Gives egui the focus the cursor claims, and locks its own arrow travel out of it.
///
/// Only on a frame the cursor moved: requesting focus every frame would fight anything else that
/// legitimately takes it, and the lock filter is what stops a bare arrow being spent twice.
fn focus(ctx: &egui::Context, state: &State, spots: &[Spot]) {
    let Some(spot) = current_spot(state, spots) else {
        return;
    };
    let id = spot.focus_ids.get(state.cell).copied().unwrap_or(spot.id);
    ctx.memory_mut(|m| {
        if state.moved {
            m.request_focus(id);
        }
        m.set_focus_lock_filter(
            id,
            egui::EventFilter {
                tab: false,
                // `true` means the focused widget has exclusive access, so egui does not also
                // move its own focus ring after the navigation layer consumes or delegates it.
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: false,
            },
        );
    });
}

fn current_spot<'s>(state: &State, spots: &'s [Spot]) -> Option<&'s Spot> {
    let key = state.cursor.key.as_deref()?;
    let card = state.cursor.card?;
    spots.iter().find(|s| s.card == card && s.key == key)
}

/// Moves to a card painted in the requested direction.
///
/// Geometry comes from the paging renderer's exact card rectangles, not the union of whichever
/// controls happen to be inside one. At a page edge there is no geometry for the next page, so the
/// adjacent card in the paging plan is the bridge: right/down move forward, left/up move backward.
fn move_card(
    state: &mut State,
    spots: &[Spot],
    order: &[u64],
    cards: &[(u64, Rect)],
    dir: Dir,
) -> Option<u64> {
    let current = state.cursor.card?;
    let here = cards
        .iter()
        .find(|(key, _)| *key == current)
        .map(|(_, rect)| *rect);
    let geometric = here.and_then(|here| {
        directional(
            here,
            cards
                .iter()
                .filter(|(key, _)| *key != current)
                .map(|(key, rect)| (*key, *rect)),
            dir,
        )
    });

    // Geometry exists only for the selected page. At an edge, the adjacent canonical card is the
    // bridge to another page; do not use that fallback when it is visible in the wrong direction.
    // From a card in the app bar there is no page to bridge to: it is on every page.
    let bridge = !state.bar_cards.contains(&current);
    let target = geometric.or_else(|| {
        let target = sequence_target(order, current, dir).filter(|_| bridge)?;
        (!cards.iter().any(|(key, _)| *key == target)).then_some(target)
    })?;

    enter(state, spots, target);
    // A card the cursor moved to that this frame did not draw is on another page; the caller asks
    // for it, and the parameter settles when it arrives.
    (!cards.iter().any(|(key, _)| *key == target)).then_some(target)
}

fn enter(state: &mut State, spots: &[Spot], card: u64) {
    state.cursor.card = Some(card);
    state.moved = true;
    let resumed = state
        .remembered
        .get(&card)
        .filter(|key| spots.iter().any(|s| s.card == card && s.key == **key))
        .cloned();
    // Else the card's top-left parameter, as it is read, rather than whichever drew first.
    state.cursor.key = resumed.or_else(|| {
        spots
            .iter()
            .filter(|s| s.card == card)
            .min_by(|a, b| {
                (a.rect.top(), a.rect.left())
                    .partial_cmp(&(b.rect.top(), b.rect.left()))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|s| s.key.clone())
    });
    state.cell = 0;
    if let Some(key) = state.cursor.key.clone() {
        state.remembered.insert(card, key);
    }
}

/// The keyboard language's bare arrow: parameter to parameter **inside the card**, as in a synth
/// editor; VIEW + an arrow goes card to card. ← → stay on the parameter's row and stop at its
/// end, ↑ ↓ go to the nearest row that way and the parameter most in line there. (The owner,
/// 2026-10-07, of the first pilot, whose arrows went to the nearest parameter on any card: "There
/// is no logic to the order ... sometimes the lr keys jumps up or down to cards.")
fn move_any(state: &mut State, spots: &[Spot], dir: Dir) {
    let (Some(card), Some(key)) = (state.cursor.card, state.cursor.key.as_deref()) else {
        return;
    };
    let Some(from) = spots
        .iter()
        .find(|spot| spot.card == card && spot.key == key)
    else {
        return;
    };
    // Every stop in the card: a parameter, or each cell of a segmented one (the owner, 2026-10-07:
    // "It fits what I see on the screen"), whose OPEN then presses that cell.
    let stops = spots
        .iter()
        .filter(|spot| spot.card == card)
        .flat_map(|spot| {
            let cells: Vec<Rect> = if spot.cells.len() > 1 {
                spot.cells.clone()
            } else {
                vec![spot.rect]
            };
            cells
                .into_iter()
                .enumerate()
                .map(move |(cell, rect)| (spot, cell, rect))
        });
    let here = if from.cells.len() > 1 {
        from.cells.get(state.cell).copied().unwrap_or(from.rect)
    } else {
        from.rect
    };
    let horizontal = matches!(dir, Dir::Left | Dir::Right);
    let row = |rect: Rect| here.bottom() > rect.top() + 0.5 && rect.bottom() > here.top() + 0.5;
    let current = state.cell;
    let target = directional(
        here,
        stops
            .filter(|(spot, cell, _)| !(spot.key == key && *cell == current))
            .filter(|(_, _, rect)| !horizontal || row(*rect))
            .map(|(spot, cell, rect)| ((spot, cell), rect)),
        dir,
    );
    if let Some((spot, cell)) = target {
        state.settle_cell(spot, cell);
        state.moved = true;
    }
}

fn sequence_target(order: &[u64], current: u64, dir: Dir) -> Option<u64> {
    let at = order.iter().position(|key| *key == current)?;
    let next = if dir.forward() {
        at.checked_add(1).filter(|next| *next < order.len())?
    } else {
        at.checked_sub(1)?
    };
    Some(order[next])
}

/// The nearest target in the requested half-plane.
///
/// Primary-axis distance sorts first, so Down reaches the next row before a better-aligned card
/// several rows away. Perpendicular distance breaks ties within that row or column.
fn directional<T>(from: Rect, candidates: impl Iterator<Item = (T, Rect)>, dir: Dir) -> Option<T> {
    let here = from.center();
    let mut best: Option<((u8, f32, f32), T)> = None;
    for (target, rect) in candidates {
        let there: Pos2 = rect.center();
        let horizontal = matches!(dir, Dir::Left | Dir::Right);
        let (signed_primary, secondary, band) = match dir {
            Dir::Left => (here.x - there.x, (there.y - here.y).abs(), 0.5),
            Dir::Right => (there.x - here.x, (there.y - here.y).abs(), 0.5),
            Dir::Up => (
                here.y - there.y,
                (there.x - here.x).abs(),
                from.height().max(rect.height()) * 0.5,
            ),
            Dir::Down => (
                there.y - here.y,
                (there.x - here.x).abs(),
                from.height().max(rect.height()) * 0.5,
            ),
        };
        if signed_primary <= band {
            continue;
        }
        // Horizontal movement stays in an overlapping visual row when one exists. Without this,
        // a card hundreds of points lower whose centre was one point nearer in x beat the card
        // visibly beside the cursor.
        let same_row = from.bottom() > rect.top() + 0.5 && rect.bottom() > from.top() + 0.5;
        let cost = (u8::from(horizontal && !same_row), signed_primary, secondary);
        if best.as_ref().is_none_or(|(prior, _)| cost < *prior) {
            best = Some((cost, target));
        }
    }
    best.map(|(_, target)| target)
}

/// Runs the cursor over a [`crate::paging::editor`] surface, in the plan's own order.
///
/// Every editor derives the same three things from the last frame's report — the plan's flattened
/// category-first card order, the visible cards' exact rectangles, and the request that brings an
/// off-page card into view — and the pilot's own review caught the one mistake there is to make:
/// walking authored order, which the renderer has already re-sorted. Deriving it in each editor is
/// that mistake once per editor, so it is derived here instead.
///
/// **It needs no card list from the caller**, and asking for one would be ceremony for an
/// unreachable path: a spot is only registered inside a [`card`] scope, which only
/// [`crate::paging::editor::show`] opens, and `show` stores its report at the end of the same
/// frame. So a non-empty registry implies a report, and where there is no report [`run`] has
/// nothing to move anyway.
///
/// `inert` is the paging renderer's own `hold` condition: while the preset browser is open or a
/// value is being typed, the arrows belong to that surface.
pub fn paged(ctx: &egui::Context, state: &mut State, inert: bool) {
    paged_with_bar(ctx, state, inert, &[]);
}

/// [`paged`] for an editor that also draws parameters in the app bar through [`bar_card`].
///
/// The bar cards come first in the cursor's sequence, so a card step off the top of the first card
/// lands on them rather than wrapping to the end of the plan. They use last frame's painted
/// geometry, and they are never a page to turn to: they are always on screen, and asking the
/// renderer for one would request a card it has never heard of.
pub fn paged_with_bar(ctx: &egui::Context, state: &mut State, inert: bool, bar: &[u64]) {
    let (mut order, mut cards) = match crate::paging::editor::report(ctx) {
        Some(report) => (
            report
                .plan
                .pages
                .iter()
                .flat_map(|page| page.cards.iter().map(|key| key.0))
                .collect::<Vec<_>>(),
            report
                .visible
                .into_iter()
                .map(|(key, rect)| (key.0, rect))
                .collect::<Vec<_>>(),
        ),
        None => (Vec::new(), Vec::new()),
    };
    state.bar_cards = bar.to_vec();
    for (index, &key) in bar.iter().enumerate() {
        order.insert(index, key);
        if let Some(rect) = ctx.data(|d| d.get_temp::<Rect>(bar_rect_id(key))) {
            cards.push((key, rect));
        }
    }
    if let Some(wanted) = run(ctx, state, &order, &cards, inert)
        && !bar.contains(&wanted)
    {
        crate::paging::editor::request_card(ctx, crate::paging::Key(wanted));
    }
    outline(ctx, state.card().filter(|_| state.bar.is_none()));
}

/// Tells the renderer which card outline to paint. Set by the editor, read by the paging renderer.
///
/// **The reveal rule is applied here rather than at the call sites**, because there is more than
/// one: [`paged_with_bar`], which [`paged`] delegates to, and any editor that drives [`run`] itself. A rule enforced once per caller is
/// a rule that is one new editor away from being forgotten, and the editor asking for an outline
/// has no business knowing whether the mouse was the last thing touched.
pub fn outline(ctx: &egui::Context, card: Option<u64>) {
    let card = card.filter(|_| shown(ctx));
    ctx.data_mut(|d| match card {
        Some(card) => {
            d.insert_temp(outline_id(), card);
        }
        None => d.remove::<u64>(outline_id()),
    });
}

/// Paints the card cursor, if this is the card it is on.
///
/// **Painted, never laid out**, and drawn outside the card's own rectangle in the same way
/// `control`'s focus ring is drawn outside a control's: a cursor that occupied space would move
/// every card beside it the moment it arrived, which §7.1's no-resize rule forbids.
///
/// Fill *and* border, so it is not hue alone (§15) and stays distinct from a bypassed card's
/// reduced emphasis and from the focus ring inside it.
pub fn paint_card(ui: &Ui, tokens: &Tokens, card: u64, rect: Rect) {
    if ui.ctx().data(|d| d.get_temp::<u64>(outline_id())) != Some(card) {
        return;
    }
    ui.painter().rect_stroke(
        rect.expand(2.0),
        RADIUS as f32 + 2.0,
        Stroke::new(2.0 * HAIRLINE, tokens.accent),
        StrokeKind::Outside,
    );
}

/// The egui key the default keymap puts a job on, if it binds one: what a test presses for the
/// job, so a remap of the default keymap changes no test (`mxm_plugin_test::keyboard_checks`).
pub fn default_key(job: mxm_keys::Job) -> Option<egui::Key> {
    let bound = mxm_keys::Keymap::default().keys(job).next()?;
    egui::Key::ALL
        .iter()
        .copied()
        .find(|key| language::to_key(*key) == Some(bound))
}

/// [`default_key`], for this crate's tests.
#[cfg(test)]
pub(crate) fn key_of(job: mxm_keys::Job) -> egui::Key {
    default_key(job).unwrap_or_else(|| panic!("the default keymap binds {}", job.name()))
}

#[cfg(test)]
mod host_key_tests {
    use super::*;
    use egui::{Key, Modifiers};

    /// What a host is told: the keymap's keys and the arrows are the language's, a key it gives no
    /// job and every Command or Alt chord the host's.
    #[test]
    fn the_language_takes_what_its_keymap_binds_and_nothing_else() {
        let ctx = egui::Context::default();
        let none = Modifiers::NONE;
        let coarse = key_of(mxm_keys::Job::Step(mxm_keys::Step::Coarse));
        assert!(takes_key(&ctx, coarse, none));
        assert!(takes_key(&ctx, Key::ArrowUp, none));
        assert!(takes_key(&ctx, Key::ArrowLeft, Modifiers::SHIFT));
        assert!(!takes_key(&ctx, coarse, Modifiers::COMMAND));
        assert!(!takes_key(&ctx, coarse, Modifiers::ALT));
        let unbound = [
            Key::B,
            Key::G,
            Key::H,
            Key::I,
            Key::J,
            Key::K,
            Key::T,
            Key::Y,
        ]
        .into_iter()
        .find(|key| {
            language::to_key(*key).is_some_and(|key| mxm_keys::Keymap::default().job(key).is_none())
        })
        .expect("the default keymap leaves a letter alone");
        assert!(!takes_key(&ctx, unbound, none));
        // T is on note entry's piano, which is the DAW's, not a job: the host keeps it (the
        // owner's test in Ableton Live, 2026-10-16).
        assert!(!takes_key(&ctx, Key::T, none));
        // Read past the keymap, so the host must not have them too (F1 switches Live's first track).
        assert!(takes_key(&ctx, Key::F1, none));
        assert!(takes_key(&ctx, Key::Home, none));
        assert!(takes_key(&ctx, Key::End, none));
        assert!(takes_key(&ctx, Key::Backspace, Modifiers::COMMAND));
        assert!(!takes_key(&ctx, Key::F1, Modifiers::COMMAND));
    }

    /// A chord the editor claims is its window's while claimed, Shift with it too; the others, and
    /// all of them once the claim is given back, stay the host's.
    #[test]
    fn a_claimed_chord_is_the_editors_until_given_back() {
        let ctx = egui::Context::default();
        let command = Modifiers::COMMAND;
        let shift = Modifiers::COMMAND | Modifiers::SHIFT;
        assert!(!takes_key(&ctx, Key::Z, command));
        claim_chords(&ctx, &[(command, Key::Z), (command, Key::C)]);
        assert!(takes_key(&ctx, Key::Z, command));
        assert!(takes_key(&ctx, Key::Z, shift));
        assert!(takes_key(&ctx, Key::C, command));
        assert!(!takes_key(&ctx, Key::V, command));
        assert!(!takes_key(&ctx, Key::Z, Modifiers::ALT));
        claim_chords(&ctx, &[]);
        assert!(!takes_key(&ctx, Key::Z, command));
        assert!(!takes_key(&ctx, Key::C, command));
    }

    /// The keymap in use, not the default, decides: the shared one read into the window.
    #[test]
    fn the_keymap_read_into_the_window_is_the_one_asked() {
        let folder = std::env::temp_dir().join(format!("mxm-takes-key-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        crate::keymaps::seed(&folder);
        let ctx = egui::Context::default();
        use_keymap_in(&ctx, &folder);
        let in_use = crate::keymaps::in_use(&folder).keymap;
        for key in [Key::S, Key::D, Key::F, Key::E, Key::T] {
            let bound = language::to_key(key).is_some_and(|k| in_use.job(k).is_some());
            assert_eq!(takes_key(&ctx, key, Modifiers::NONE), bound, "{key:?}");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Key;

    // Tests press jobs, on the keys the default keymap gives them (`key_of`).
    const VALUE: mxm_keys::Job = mxm_keys::Job::Verb(mxm_keys::Verb::Value);
    const DUPLICATE: mxm_keys::Job = mxm_keys::Job::Verb(mxm_keys::Verb::Duplicate);
    const COARSE: mxm_keys::Job = mxm_keys::Job::Step(mxm_keys::Step::Coarse);
    const OPEN: mxm_keys::Job = mxm_keys::Job::Action(mxm_keys::Action::Open);
    const VIEW: mxm_keys::Job = mxm_keys::Job::View;
    const OUT: mxm_keys::Job = mxm_keys::Job::Out;

    fn spot(card: u64, key: &str, x: f32, y: f32) -> Spot {
        let id = Id::new((card, key));
        let rect = Rect::from_min_size(Pos2::new(x, y), egui::vec2(40.0, 40.0));
        Spot {
            card,
            key: key.to_owned(),
            rect,
            id,
            focus_ids: vec![id],
            cells: vec![rect],
            pointed: false,
            pointed_cell: 0,
            value: true,
            surface: false,
            item: false,
        }
    }

    fn cards(spots: &[Spot]) -> Vec<(u64, Rect)> {
        spots.iter().map(|spot| (spot.card, spot.rect)).collect()
    }

    #[test]
    fn a_bar_card_opens_its_card_scope_and_records_where_it_was_painted() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            bar_card(ui, 64, |ui| {
                assert_eq!(ui.ctx().data(|d| d.get_temp::<u64>(card_id())), Some(64));
                ui.allocate_exact_size(egui::vec2(96.0, 20.0), egui::Sense::hover())
                    .0
            });
            assert_eq!(ui.ctx().data(|d| d.get_temp::<u64>(card_id())), None);
        });
        output.textures_delta.clear();
        assert!(ctx.data(|d| d.get_temp::<Rect>(bar_rect_id(64))).is_some());
        assert!(ctx.data(|d| d.get_temp::<Rect>(bar_rect_id(65))).is_none());
    }

    #[test]
    fn a_multi_cell_parameter_is_one_complete_spot_with_every_focus_id() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            card(ui, 7, |ui| {
                at(ui, "mode", |ui| {
                    mark_unclaimed(
                        ui,
                        Id::new("first"),
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(20.0, 20.0)),
                    );
                    mark_unclaimed(
                        ui,
                        Id::new("second"),
                        Rect::from_min_max(Pos2::new(20.0, 0.0), Pos2::new(40.0, 20.0)),
                    );
                });
            });
        });
        output.textures_delta.clear();

        let registered = ctx.data(|data| data.get_temp::<Vec<Spot>>(current_id()).unwrap());
        assert_eq!(registered.len(), 1);
        assert_eq!(registered[0].rect.width(), 40.0);
        assert_eq!(registered[0].focus_ids.len(), 2);
    }

    #[test]
    fn arrows_follow_painted_direction_instead_of_wrapping_reading_order() {
        let spots = vec![
            spot(0, "a", 0.0, 0.0),
            spot(0, "b", 60.0, 0.0),
            spot(0, "c", 0.0, 100.0),
        ];
        let mut state = State::default();
        state.settle(&spots[0]);

        move_any(&mut state, &spots, Dir::Right);
        assert_eq!(state.parameter(), Some("b"));

        move_any(&mut state, &spots, Dir::Right);
        assert_eq!(
            state.parameter(),
            Some("b"),
            "Right must not wrap to a control painted down and left"
        );

        move_any(&mut state, &spots, Dir::Down);
        assert_eq!(state.parameter(), Some("c"));
        move_any(&mut state, &spots, Dir::Up);
        assert_eq!(state.parameter(), Some("a"));
    }

    /// One frame of an editor: the last frame's spots, `run`, and the outline the renderer reads.
    fn frame(
        ctx: &egui::Context,
        state: &mut State,
        spots: &[Spot],
        input: egui::RawInput,
    ) -> Option<u64> {
        let mut output = ctx.run_ui(input, |ui| {
            ui.ctx()
                .data_mut(|d| d.insert_temp(last_id(), spots.to_vec()));
            let order: Vec<u64> = cards(spots).into_iter().map(|(key, _)| key).collect();
            let _ = run(ui.ctx(), state, &order, &cards(spots), false);
            outline(ui.ctx(), state.card());
        });
        output.textures_delta.clear();
        ctx.data(|d| d.get_temp::<u64>(outline_id()))
    }

    /// A gesture on a surface that something else interrupts — a value typed, a menu or the browser
    /// opening with the verb still held — ends kept, and the surface hears that end once.
    #[test]
    fn a_surface_hears_the_end_of_a_gesture_the_cursor_turning_inert_keeps() {
        use mxm_keys::{Output, Verb};
        let ctx = egui::Context::default();
        let mut graph = spot(1, "graph", 0.0, 0.0);
        graph.value = false;
        graph.surface = true;
        let spots = vec![graph];
        let mut state = State::default();
        state.settle(&spots[0]);
        let read = |ctx: &egui::Context| {
            ctx.data_mut(|d| d.remove_temp::<Vec<Output>>(surface_id()))
                .unwrap_or_default()
        };
        const MOVE: mxm_keys::Job = mxm_keys::Job::Verb(Verb::Move);
        let held = egui::RawInput {
            events: [
                (key_of(MOVE), true),
                (Key::ArrowUp, true),
                (Key::ArrowUp, false),
            ]
            .into_iter()
            .map(|(key, pressed)| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
            .collect(),
            ..Default::default()
        };
        frame(&ctx, &mut state, &spots, held);
        let stepped = read(&ctx);
        assert!(
            !stepped.contains(&Output::Finish),
            "MOVE is still held: {stepped:?}"
        );

        // Something else takes the keyboard with MOVE still down: the gesture ends, kept.
        frame_inert(&ctx, &mut state, &spots, egui::RawInput::default());
        assert_eq!(read(&ctx), vec![Output::Finish]);
        frame_inert(&ctx, &mut state, &spots, egui::RawInput::default());
        assert_eq!(read(&ctx), Vec::new(), "once");
    }

    /// **A chord ends a surface's gesture as the next command does**: kept, or put back by undo;
    /// the chord itself is the editor's to read from egui's queue, so the surface hears no `Raw`
    /// for it.
    #[test]
    fn a_chord_ends_a_surfaces_gesture() {
        use mxm_keys::{Output, Verb};
        let ctx = egui::Context::default();
        let mut graph = spot(1, "graph", 0.0, 0.0);
        graph.value = false;
        graph.surface = true;
        let spots = vec![graph];
        let mut state = State::default();
        state.settle(&spots[0]);
        let read = |ctx: &egui::Context| {
            ctx.data_mut(|d| d.remove_temp::<Vec<Output>>(surface_id()))
                .unwrap_or_default()
        };
        let keys = |events: &[(Key, bool, egui::Modifiers)]| egui::RawInput {
            events: events
                .iter()
                .map(|&(key, pressed, modifiers)| egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                })
                .collect(),
            ..Default::default()
        };
        const MOVE: mxm_keys::Job = mxm_keys::Job::Verb(Verb::Move);
        let none = egui::Modifiers::NONE;
        let command = egui::Modifiers::COMMAND;
        let stepped = [
            (key_of(MOVE), true, none),
            (key_of(MOVE), false, none),
            (Key::ArrowUp, true, none),
            (Key::ArrowUp, false, none),
        ];
        for (chord, end) in [(Key::A, Output::Finish), (Key::Z, Output::Cancel)] {
            frame(&ctx, &mut state, &spots, keys(&stepped));
            assert!(!read(&ctx).contains(&Output::Finish), "MOVE armed");
            frame(
                &ctx,
                &mut state,
                &spots,
                keys(&[(chord, true, command), (chord, false, command)]),
            );
            assert_eq!(read(&ctx), vec![end], "{chord:?}");
        }
    }

    /// **The editor's own widget is operated by the language** ([`surface`]): on it, the arrows,
    /// the verbs' steps (DUPLICATE's too) and the gesture's end go to the editor, the cursor stays,
    /// and VIEW still leaves it for the next card.
    #[test]
    fn a_surface_takes_the_language_and_view_leaves_it() {
        use mxm_keys::{Direction, Output, Step as Size, Verb};
        let ctx = egui::Context::default();
        let mut graph = spot(1, "graph", 0.0, 0.0);
        graph.value = false;
        graph.surface = true;
        let spots = vec![graph, spot(2, "gain", 100.0, 0.0)];
        let mut state = State::default();
        state.settle(&spots[0]);
        let keys = |events: Vec<(Key, bool)>| egui::RawInput {
            events: events
                .into_iter()
                .map(|(key, pressed)| egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                })
                .collect(),
            ..Default::default()
        };
        let read = |ctx: &egui::Context| {
            ctx.data_mut(|d| d.remove_temp::<Vec<Output>>(surface_id()))
                .unwrap_or_default()
        };
        const MOVE: mxm_keys::Job = mxm_keys::Job::Verb(Verb::Move);

        frame(
            &ctx,
            &mut state,
            &spots,
            keys(vec![(Key::ArrowRight, true)]),
        );
        assert_eq!(
            read(&ctx),
            vec![Output::Navigate {
                direction: Direction::Right,
                coarse: false
            }]
        );
        assert_eq!(
            state.parameter(),
            Some("graph"),
            "the arrow is the surface's"
        );

        frame(
            &ctx,
            &mut state,
            &spots,
            keys(vec![
                (key_of(MOVE), true),
                (Key::ArrowUp, true),
                (key_of(MOVE), false),
            ]),
        );
        let moved = read(&ctx);
        assert!(
            moved.contains(&Output::Step {
                verb: Verb::Move,
                step: Size::Fine,
                direction: Direction::Up
            }),
            "{moved:?}"
        );
        assert!(moved.contains(&Output::Finish), "{moved:?}");

        frame(
            &ctx,
            &mut state,
            &spots,
            keys(vec![(key_of(DUPLICATE), true), (Key::ArrowRight, true)]),
        );
        let copied = read(&ctx);
        assert!(
            copied.iter().any(|output| matches!(
                output,
                Output::Step {
                    verb: Verb::Duplicate,
                    ..
                }
            )),
            "DUPLICATE stays armed on a surface: {copied:?}"
        );
        frame(
            &ctx,
            &mut state,
            &spots,
            keys(vec![(key_of(DUPLICATE), false), (key_of(OUT), true)]),
        );
        let _ = read(&ctx);

        let modifiers = egui::Modifiers::NONE;
        frame(&ctx, &mut state, &spots, press(key_of(VIEW), modifiers));
        frame(&ctx, &mut state, &spots, press(Key::ArrowRight, modifiers));
        assert_eq!(state.parameter(), Some("gain"), "VIEW leaves the surface");
        assert!(read(&ctx).is_empty(), "and nothing more is the surface's");
    }

    /// **An item takes the actions and the verbs, and the plain arrows walk on and off it** as
    /// they do a parameter's: ADD, DELETE, OPEN and MOVE's and DUPLICATE's steps go to the editor,
    /// never typing a value or setting one back; off it, on a value, ADD is nothing of the item's.
    #[test]
    fn an_item_takes_the_actions_and_the_arrows_walk_on_and_off_it() {
        use mxm_keys::{Action, Direction, Job, Output, Step as Size, Verb};
        let ctx = egui::Context::default();
        let item = |key: &str, y: f32| {
            let mut spot = spot(1, key, 0.0, y);
            spot.value = false;
            spot.item = true;
            spot
        };
        let spots = vec![
            item("row 1", 0.0),
            item("row 2", 50.0),
            spot(1, "gain", 0.0, 100.0),
        ];
        let mut state = State::default();
        state.settle(&spots[0]);
        let keys = |events: Vec<(Key, bool)>| egui::RawInput {
            events: events
                .into_iter()
                .map(|(key, pressed)| egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                })
                .collect(),
            ..Default::default()
        };
        const MOVE: Job = Job::Verb(Verb::Move);
        const ADD: Job = Job::Action(Action::Add);

        frame(&ctx, &mut state, &spots, keys(vec![(Key::ArrowDown, true)]));
        assert_eq!(state.parameter(), Some("row 2"), "the arrow walks on");
        assert!(item_outputs(&ctx).is_empty());

        frame(
            &ctx,
            &mut state,
            &spots,
            keys(vec![
                (key_of(ADD), true),
                (key_of(ADD), false),
                (key_of(Job::Action(Action::Delete)), true),
            ]),
        );
        let acted = item_outputs(&ctx);
        assert!(acted.contains(&Output::Action(Action::Add)), "{acted:?}");
        assert!(acted.contains(&Output::Action(Action::Delete)), "{acted:?}");
        assert_eq!(
            take_value_keys(&ctx),
            ValueKeys::default(),
            "no value set back"
        );

        frame(
            &ctx,
            &mut state,
            &spots,
            keys(vec![
                (key_of(MOVE), true),
                (Key::ArrowRight, true),
                (key_of(MOVE), false),
            ]),
        );
        let moved = item_outputs(&ctx);
        assert!(
            moved.contains(&Output::Step {
                verb: Verb::Move,
                step: Size::Fine,
                direction: Direction::Right
            }),
            "{moved:?}"
        );
        assert!(moved.contains(&Output::Finish), "{moved:?}");
        assert_eq!(
            state.parameter(),
            Some("row 2"),
            "MOVE's arrows are the item's"
        );

        frame(
            &ctx,
            &mut state,
            &spots,
            keys(vec![(key_of(DUPLICATE), true), (Key::ArrowLeft, true)]),
        );
        let copied = item_outputs(&ctx);
        assert!(
            copied.iter().any(|output| matches!(
                output,
                Output::Step {
                    verb: Verb::Duplicate,
                    ..
                }
            )),
            "DUPLICATE stays armed on an item: {copied:?}"
        );
        frame(
            &ctx,
            &mut state,
            &spots,
            keys(vec![(key_of(DUPLICATE), false), (key_of(OUT), true)]),
        );
        let _ = item_outputs(&ctx);

        frame(
            &ctx,
            &mut state,
            &spots,
            keys(vec![(key_of(Job::Action(Action::Open)), true)]),
        );
        assert_eq!(item_outputs(&ctx), vec![Output::Action(Action::Open)]);
        assert!(
            ctx.data(|d| d.get_temp::<(u64, String)>(type_id()))
                .is_none(),
            "OPEN types nothing on an item"
        );

        frame(&ctx, &mut state, &spots, keys(vec![(Key::ArrowDown, true)]));
        assert_eq!(state.parameter(), Some("gain"), "and walks off");
        frame(&ctx, &mut state, &spots, keys(vec![(key_of(ADD), true)]));
        assert!(
            item_outputs(&ctx).is_empty(),
            "nothing is an item's off one"
        );
    }

    /// **A surface hands back an arrow it has no use for**, and the cursor steps off it that way at
    /// once, its target and focus with it, as from a plain stop.
    #[test]
    fn a_surface_hands_an_arrow_back_and_the_cursor_steps_off_it() {
        use mxm_keys::{Direction, Output};
        let ctx = egui::Context::default();
        let mut graph = spot(1, "graph", 0.0, 0.0);
        graph.value = false;
        graph.surface = true;
        let spots = vec![graph, spot(1, "gain", 100.0, 0.0)];
        let mut state = State::default();
        state.settle(&spots[0]);
        frame(
            &ctx,
            &mut state,
            &spots,
            press(Key::ArrowRight, egui::Modifiers::NONE),
        );
        let read = surface_outputs(&ctx);
        assert_eq!(
            read,
            vec![Output::Navigate {
                direction: Direction::Right,
                coarse: false
            }]
        );
        assert_eq!(state.parameter(), Some("graph"));
        state.hand_back(&ctx, Direction::Right);
        assert_eq!(state.parameter(), Some("gain"));
        assert_eq!(
            ctx.data(|d| d.get_temp::<(u64, String)>(target_id())),
            Some((1, "gain".to_owned())),
            "the target moves in the same frame"
        );
        state.hand_back(&ctx, Direction::Right);
        assert_eq!(state.parameter(), Some("gain"), "nothing further that way");
    }

    /// **The cursor follows an item the editor moved**, to a stop of its card drawn last frame,
    /// and stays put for a key the card did not draw.
    #[test]
    fn the_cursor_goes_to_where_the_editor_moved_an_item() {
        let ctx = egui::Context::default();
        let mut one = spot(1, "pad 1", 0.0, 0.0);
        one.value = false;
        one.item = true;
        let mut two = spot(1, "pad 2", 100.0, 0.0);
        two.value = false;
        two.item = true;
        let spots = vec![one, two];
        let mut state = State::default();
        state.settle(&spots[0]);
        frame(&ctx, &mut state, &spots, egui::RawInput::default());
        state.go_to(&ctx, "pad 2");
        assert_eq!(state.parameter(), Some("pad 2"));
        assert_eq!(
            ctx.data(|d| d.get_temp::<(u64, String)>(target_id())),
            Some((1, "pad 2".to_owned())),
            "the target moves in the same frame"
        );
        state.go_to(&ctx, "pad 9");
        assert_eq!(state.parameter(), Some("pad 2"), "a stop not drawn");
    }

    fn press(key: Key, modifiers: egui::Modifiers) -> egui::RawInput {
        egui::RawInput {
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        }
    }

    fn click(pos: Pos2) -> egui::RawInput {
        egui::RawInput {
            events: vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        }
    }

    /// **The owner's report of 2026-09-11**: a panel opened with a card already ringed, and the
    /// ring stayed through a whole session of mouse work. Position and paint are two facts now,
    /// and this asserts both halves of the split at once — nothing is painted until somebody
    /// reaches for the keyboard, and the cursor is nevertheless already placed when they do, so
    /// the first press edits rather than arrives.
    #[test]
    fn no_border_until_the_keyboard_is_used_and_none_after_a_click() {
        let ctx = egui::Context::default();
        let spots = vec![spot(0, "a", 0.0, 0.0), spot(0, "b", 60.0, 0.0)];
        let mut state = State::default();

        assert_eq!(
            frame(&ctx, &mut state, &spots, egui::RawInput::default()),
            None,
            "an editor must not open with a border nobody asked for"
        );
        assert!(!shown(&ctx));
        assert_eq!(
            state.parameter(),
            Some("a"),
            "the cursor is placed even while it is invisible, or the first press is spent arriving"
        );

        assert_eq!(
            frame(
                &ctx,
                &mut state,
                &spots,
                press(Key::ArrowUp, egui::Modifiers::NONE)
            ),
            Some(0),
            "a bare arrow is the language's navigation and reveals the cursor"
        );
        assert!(shown(&ctx));

        // Move it, so what survives the click is a place the cursor was driven to.
        frame(
            &ctx,
            &mut state,
            &spots,
            press(Key::ArrowRight, egui::Modifiers::NONE),
        );
        assert_eq!(state.parameter(), Some("b"));

        assert_eq!(
            frame(&ctx, &mut state, &spots, click(Pos2::new(500.0, 500.0))),
            None,
            "a click anywhere puts the border away"
        );
        assert!(!shown(&ctx));
        assert_eq!(
            state.parameter(),
            Some("b"),
            "hidden is not lost: the mouse user's parameter is still the arrows' target"
        );

        assert_eq!(
            frame(
                &ctx,
                &mut state,
                &spots,
                press(Key::ArrowUp, egui::Modifiers::NONE)
            ),
            Some(0),
            "and the next keypress brings it back where it was"
        );
        assert_eq!(state.parameter(), Some("b"));
    }

    /// `Escape` closes and cancels; it is not navigation, and a panel must not light up because
    /// somebody dismissed a menu.
    #[test]
    fn escape_is_not_a_reveal() {
        let ctx = egui::Context::default();
        let spots = vec![spot(0, "a", 0.0, 0.0)];
        let mut state = State::default();
        frame(&ctx, &mut state, &spots, egui::RawInput::default());
        assert_eq!(
            frame(
                &ctx,
                &mut state,
                &spots,
                press(Key::Escape, egui::Modifiers::NONE)
            ),
            None
        );
        assert!(!shown(&ctx));
    }

    #[test]
    fn a_card_uses_geometry_and_reports_the_adjacent_card_on_another_page() {
        let spots = vec![spot(0, "a", 0.0, 0.0), spot(1, "b", 60.0, 0.0)];
        let visible = cards(&spots);
        let order = [0_u64, 1, 2];
        let mut state = State::default();
        state.settle(&spots[0]);

        assert_eq!(
            move_card(&mut state, &spots, &order, &visible, Dir::Right),
            None
        );
        assert_eq!(state.card(), Some(1));

        let show = move_card(&mut state, &spots, &order, &visible, Dir::Right);
        assert_eq!(
            show,
            Some(2),
            "a card this frame did not draw must be asked for"
        );
        assert_eq!(state.card(), Some(2));
    }

    #[test]
    fn down_chooses_the_next_row_before_a_better_aligned_later_row() {
        let spots = vec![
            spot(0, "a", 0.0, 0.0),
            spot(1, "b", 80.0, 100.0),
            spot(2, "c", 0.0, 200.0),
        ];
        let visible = cards(&spots);
        let mut state = State::default();
        state.settle(&spots[0]);

        move_card(&mut state, &spots, &[0, 1, 2], &visible, Dir::Down);
        assert_eq!(state.card(), Some(1), "the immediately adjacent row wins");
    }

    /// Leaving a card and coming back resumes where it was left, so a keystroke is never spent
    /// re-aiming at the control just used.
    #[test]
    fn a_card_remembers_the_parameter_it_was_left_on() {
        let spots = vec![
            spot(0, "a", 0.0, 0.0),
            spot(0, "b", 60.0, 0.0),
            spot(1, "c", 120.0, 0.0),
        ];
        let visible = vec![(0, spots[0].rect.union(spots[1].rect)), (1, spots[2].rect)];
        let order = [0_u64, 1];
        let mut state = State::default();
        state.settle(&spots[0]);
        move_any(&mut state, &spots, Dir::Right);
        assert_eq!(state.parameter(), Some("b"));

        move_card(&mut state, &spots, &order, &visible, Dir::Right);
        assert_eq!(state.parameter(), Some("c"));

        move_card(&mut state, &spots, &order, &visible, Dir::Left);
        assert_eq!(
            state.parameter(),
            Some("b"),
            "resumed, not reset to the first"
        );
    }

    /// [`frame`] with the editor's own `inert` condition, for a frame another surface owns.
    fn frame_inert(ctx: &egui::Context, state: &mut State, spots: &[Spot], input: egui::RawInput) {
        let mut output = ctx.run_ui(input, |ui| {
            ui.ctx()
                .data_mut(|d| d.insert_temp(last_id(), spots.to_vec()));
            let order: Vec<u64> = cards(spots).into_iter().map(|(key, _)| key).collect();
            let _ = run(ui.ctx(), state, &order, &cards(spots), true);
        });
        output.textures_delta.clear();
    }

    fn pointed(mut spot: Spot) -> Spot {
        spot.pointed = true;
        spot
    }

    /// **The owner's report of 2026-09-23**: a knob turned with the mouse did not become the
    /// arrows' target, because egui never focuses a painted control for a click and the cursor
    /// only followed focus. The pointer now moves the cursor itself, and hands the control focus
    /// as a cursor move would.
    #[test]
    fn a_pointer_press_moves_the_cursor_and_hands_the_control_focus() {
        let ctx = egui::Context::default();
        let (a, b) = (spot(0, "a", 0.0, 0.0), spot(0, "b", 60.0, 0.0));
        let mut state = State::default();
        frame(
            &ctx,
            &mut state,
            &[a.clone(), b.clone()],
            egui::RawInput::default(),
        );
        assert_eq!(state.parameter(), Some("a"));

        frame(
            &ctx,
            &mut state,
            &[a.clone(), pointed(b.clone())],
            egui::RawInput::default(),
        );
        assert_eq!(state.parameter(), Some("b"), "the pointer chose b");
        assert_eq!(ctx.memory(|m| m.focused()), Some(b.id));
        assert!(!shown(&ctx), "the pointer does not reveal the cursor");
    }

    /// A drag does not take focus from the knob the cursor was on — egui only surrenders focus
    /// on a click — so following focus in the same frame would undo the pointer's move.
    #[test]
    fn a_drag_is_not_undone_by_the_control_that_still_holds_focus() {
        let ctx = egui::Context::default();
        let (a, b) = (spot(0, "a", 0.0, 0.0), spot(0, "b", 60.0, 0.0));
        let mut state = State::default();
        frame(
            &ctx,
            &mut state,
            &[a.clone(), b.clone()],
            egui::RawInput::default(),
        );
        ctx.memory_mut(|m| m.request_focus(a.id));

        frame(
            &ctx,
            &mut state,
            &[a.clone(), pointed(b.clone())],
            egui::RawInput::default(),
        );
        assert_eq!(state.parameter(), Some("b"));
    }

    /// A press whose next frame is inert — a value opened for typing, the preset browser in front —
    /// still moves the cursor, and the focus it owes arrives on the first frame that is free.
    #[test]
    fn a_pointer_press_survives_an_inert_frame_and_its_focus_arrives_after() {
        let ctx = egui::Context::default();
        let (a, b) = (spot(0, "a", 0.0, 0.0), spot(0, "b", 60.0, 0.0));
        let mut state = State::default();
        frame(
            &ctx,
            &mut state,
            &[a.clone(), b.clone()],
            egui::RawInput::default(),
        );

        frame_inert(
            &ctx,
            &mut state,
            &[a.clone(), pointed(b.clone())],
            egui::RawInput::default(),
        );
        assert_eq!(state.parameter(), Some("b"), "position moves while inert");
        assert_ne!(ctx.memory(|m| m.focused()), Some(b.id), "but focus waits");

        frame(
            &ctx,
            &mut state,
            &[a.clone(), b.clone()],
            egui::RawInput::default(),
        );
        assert_eq!(ctx.memory(|m| m.focused()), Some(b.id), "and arrives");
    }

    /// The first frame's press lands where it was aimed, not on the first control drawn.
    #[test]
    fn a_pointer_press_on_the_first_frame_is_where_the_cursor_lands() {
        let ctx = egui::Context::default();
        let (a, b) = (spot(0, "a", 0.0, 0.0), spot(0, "b", 60.0, 0.0));
        let mut state = State::default();
        frame(
            &ctx,
            &mut state,
            &[a, pointed(b)],
            egui::RawInput::default(),
        );
        assert_eq!(state.parameter(), Some("b"));
    }

    /// An open menu walks its own rows with the arrows, and a search field takes the arrows and the
    /// letters as text: while either is up the cursor neither moves nor reveals.
    #[test]
    fn an_open_popup_keeps_the_keyboard_from_the_cursor() {
        let ctx = egui::Context::default();
        let spots = vec![spot(0, "a", 0.0, 0.0), spot(0, "b", 60.0, 0.0)];
        let mut state = State::default();
        frame(&ctx, &mut state, &spots, egui::RawInput::default());
        egui::Popup::open_id(&ctx, Id::new("a menu"));

        frame(
            &ctx,
            &mut state,
            &spots,
            press(Key::ArrowRight, egui::Modifiers::NONE),
        );
        assert_eq!(state.parameter(), Some("a"), "the menu's keys are its own");
        assert!(!shown(&ctx), "and the cursor does not appear behind it");

        egui::Popup::close_all(&ctx);
        frame(
            &ctx,
            &mut state,
            &spots,
            press(Key::ArrowRight, egui::Modifiers::NONE),
        );
        assert_eq!(
            state.parameter(),
            Some("b"),
            "closed, the cursor has them back"
        );
    }

    #[test]
    fn a_focused_text_field_keeps_the_keyboard_from_the_cursor() {
        let ctx = egui::Context::default();
        let spots = vec![spot(0, "a", 0.0, 0.0), spot(0, "b", 60.0, 0.0)];
        let mut state = State::default();
        let mut text = String::new();
        // Draw a text field and give it focus, then keep drawing it so it stays focused.
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let field = ui.text_edit_singleline(&mut text);
                field.request_focus();
            });
            output.textures_delta.clear();
        }
        assert!(ctx.text_edit_focused());

        let mut output = ctx.run_ui(press(Key::ArrowRight, egui::Modifiers::NONE), |ui| {
            ui.ctx()
                .data_mut(|d| d.insert_temp(last_id(), spots.clone()));
            let order: Vec<u64> = cards(&spots).into_iter().map(|(key, _)| key).collect();
            let _ = run(ui.ctx(), &mut state, &order, &cards(&spots), false);
            let _ = ui.text_edit_singleline(&mut text);
        });
        output.textures_delta.clear();
        assert_ne!(state.parameter(), Some("b"), "the field's keys are its own");
        assert!(!shown(&ctx));
    }

    /// MENU, pressed in one frame and let go in a later one while the menu it opened makes the
    /// cursor inert, opens its menu again once that one is closed: the engine heard the release.
    #[test]
    fn menu_opens_again_after_its_key_was_let_go_while_its_menu_was_open() {
        const MENU: mxm_keys::Job = mxm_keys::Job::Action(mxm_keys::Action::Menu);
        let ctx = egui::Context::default();
        let mut state = State::default();
        let opened = std::cell::Cell::new(false);
        let event = |key, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let frame = |state: &mut State, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let cards = [(
                    0,
                    Rect::from_min_size(Pos2::new(0.0, 60.0), egui::vec2(400.0, 240.0)),
                )];
                let _ = run(ui.ctx(), state, &[0], &cards, false);
                egui::Panel::top("a bar").show(ui, |ui| {
                    bar(ui);
                    let response = ui.button("Presets");
                    crate::reach::context_menu(&response, None, |ui| {
                        let _ = ui.button("Rename");
                    });
                });
                egui::CentralPanel::default().show(ui, |ui| {
                    card(ui, 0, |ui| {
                        at(ui, "a", |ui| {
                            let response = ui.button("a");
                            mark(ui, &response, response.rect);
                        });
                    });
                });
                opened.set(egui::Popup::is_any_open(ui.ctx()));
            });
            output.textures_delta.clear();
        };
        for _ in 0..3 {
            frame(&mut state, Vec::new());
        }
        let view_up = vec![
            event(key_of(VIEW), true),
            event(Key::ArrowUp, true),
            event(Key::ArrowUp, false),
            event(key_of(VIEW), false),
        ];
        frame(&mut state, view_up);
        assert_eq!(state.bar(), Some(0), "the premise: on the bar");
        frame(&mut state, Vec::new());

        // MENU down: its menu opens; MENU up a frame later, while it's open.
        frame(&mut state, vec![event(key_of(MENU), true)]);
        frame(&mut state, Vec::new());
        assert!(opened.get(), "MENU opened the bar button's menu");
        frame(&mut state, vec![event(key_of(MENU), false)]);
        // Closed otherwise, as a click elsewhere would.
        egui::Popup::close_all(&ctx);
        frame(&mut state, Vec::new());
        assert!(!opened.get());

        // MENU again: a press, not a repeat.
        frame(&mut state, vec![event(key_of(MENU), true)]);
        frame(&mut state, vec![event(key_of(MENU), false)]);
        frame(&mut state, Vec::new());
        assert!(opened.get(), "MENU opened it again");
    }

    /// **MENU on a caret selector opens its list, the chosen row taking the keyboard**: ↓ and Enter
    /// then pick from it, as a click on the selector and one on the row would. A picker that acts at
    /// once (a route slot's `‹ modulate ›`, under an `at` key of its own) is chosen this way by
    /// name, not only stepped.
    #[test]
    fn menu_opens_a_selectors_list_and_the_keys_pick_from_it() {
        const MENU: mxm_keys::Job = mxm_keys::Job::Action(mxm_keys::Action::Menu);
        let ctx = egui::Context::default();
        let mut state = State::default();
        let opened = std::cell::Cell::new(false);
        let picked = std::cell::Cell::new(None);
        let event = |key, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let frame = |state: &mut State, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let cards = [(0, Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0)))];
                let _ = run(ui.ctx(), state, &[0], &cards, false);
                egui::CentralPanel::default().show(ui, |ui| {
                    card(ui, 0, |ui| {
                        at(ui, "modulate pitch", |ui| {
                            let mut chosen = 0;
                            if crate::control::selector_named(
                                ui,
                                &crate::theme::DARK,
                                "Pitch",
                                "Pitch",
                                &["modulate", "LFO 1", "LFO 2"],
                                &mut chosen,
                                None,
                                Some(0),
                                "Adds a modulation source to Pitch.",
                            ) {
                                picked.set(Some(chosen));
                            }
                        });
                    });
                });
                opened.set(egui::Popup::is_any_open(ui.ctx()));
            });
            output.textures_delta.clear();
        };
        let tap = |key| vec![event(key, true), event(key, false)];
        for _ in 0..3 {
            frame(&mut state, Vec::new());
        }
        assert_eq!(state.parameter(), Some("modulate pitch"), "the premise");

        frame(&mut state, vec![event(key_of(MENU), true)]);
        frame(&mut state, vec![event(key_of(MENU), false)]);
        frame(&mut state, Vec::new());
        assert!(opened.get(), "MENU opened the selector's list");
        assert_eq!(picked.get(), None, "opening chose nothing");

        frame(&mut state, tap(Key::ArrowDown));
        frame(&mut state, tap(Key::Enter));
        frame(&mut state, Vec::new());
        assert_eq!(
            picked.get(),
            Some(1),
            "↓ and Enter picked the row after the chosen one"
        );
        assert!(!opened.get(), "and the list closed");
    }

    /// MENU closes an open menu in an editor, through the cursor's own path, though the cursor is
    /// inert while it's open and the menu holds nothing to choose.
    #[test]
    fn menu_closes_an_open_menu_in_an_editor() {
        const MENU: mxm_keys::Job = mxm_keys::Job::Action(mxm_keys::Action::Menu);
        let ctx = egui::Context::default();
        let mut state = State::default();
        let open_it = std::cell::Cell::new(true);
        let opened = std::cell::Cell::new(false);
        let tap = |key| {
            [true, false].map(|down| egui::Event::Key {
                key,
                physical_key: None,
                pressed: down,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
        };
        let frame = |state: &mut State, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let cards = [(
                    0,
                    Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(400.0, 300.0)),
                )];
                let _ = run(ui.ctx(), state, &[0], &cards, false);
                egui::CentralPanel::default().show(ui, |ui| {
                    card(ui, 0, |ui| {
                        at(ui, "a", |ui| {
                            let response = ui.button("Kick");
                            mark(ui, &response, response.rect);
                            let keys = open_it.replace(false).then_some(response.rect);
                            crate::reach::context_menu(&response, keys, |ui| {
                                ui.add_enabled(false, egui::Button::new("Paste here"));
                            });
                        });
                    });
                });
                opened.set(egui::Popup::is_any_open(ui.ctx()));
            });
            output.textures_delta.clear();
        };
        for _ in 0..3 {
            frame(&mut state, Vec::new());
        }
        assert!(opened.get(), "the premise: the menu is open");
        frame(&mut state, tap(key_of(MENU)).to_vec());
        frame(&mut state, Vec::new());
        assert!(!opened.get(), "MENU closed it");
    }

    /// **MENU on a card's control opens its right-click menu**, as in newDAWn: a knob's *Type a
    /// value* is reached from the keys (its row takes egui's focus, `control`'s test).
    #[test]
    fn menu_opens_the_menu_of_the_control_the_cursor_is_on() {
        const MENU: mxm_keys::Job = mxm_keys::Job::Action(mxm_keys::Action::Menu);
        let ctx = egui::Context::default();
        let mut state = State::default();
        let opened = std::cell::Cell::new(false);
        let frame = |state: &mut State, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let cards = [(
                    0,
                    Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(400.0, 300.0)),
                )];
                let _ = run(ui.ctx(), state, &[0], &cards, false);
                egui::CentralPanel::default().show(ui, |ui| {
                    card(ui, 0, |ui| {
                        at(ui, "a", |ui| {
                            let response = ui.button("Cutoff");
                            mark(ui, &response, response.rect);
                            crate::reach::context_menu(&response, None, |ui| {
                                let _ = ui.button("Type a value");
                            });
                        });
                    });
                });
                opened.set(egui::Popup::is_any_open(ui.ctx()));
            });
            output.textures_delta.clear();
        };
        for _ in 0..3 {
            frame(&mut state, Vec::new());
        }
        assert!(!opened.get(), "the premise: no menu");
        let menu = |pressed| egui::Event::Key {
            key: key_of(MENU),
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut state, vec![menu(true), menu(false)]);
        frame(&mut state, Vec::new());
        assert!(opened.get(), "MENU opened the control's menu");
    }

    /// **The keyboard language**: VIEW + ↑ leaves the cards for the bar
    /// above them, where OPEN presses the widget the cursor is on, and VIEW + ↓ comes back. Past
    /// the edge, where VIEW has nowhere to go, it asks for the host's window (S11), and only there.
    #[test]
    fn under_the_language_view_reaches_the_bar_where_open_presses() {
        let ctx = egui::Context::default();
        let mut state = State::default();
        let mut pressed = false;
        let tap = |key| {
            [true, false].map(|down| egui::Event::Key {
                key,
                physical_key: None,
                pressed: down,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
        };
        let frame = |state: &mut State, events: Vec<egui::Event>, pressed: &mut bool| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let cards = [(
                    0,
                    Rect::from_min_size(Pos2::new(0.0, 60.0), egui::vec2(400.0, 240.0)),
                )];
                let _ = run(ui.ctx(), state, &[0], &cards, false);
                egui::Panel::top("a bar").show(ui, |ui| {
                    bar(ui);
                    if ui.button("Presets").clicked() {
                        *pressed = true;
                    }
                });
                egui::CentralPanel::default().show(ui, |ui| {
                    card(ui, 0, |ui| {
                        at(ui, "a", |ui| {
                            let response = ui.button("a");
                            mark(ui, &response, response.rect);
                        });
                    });
                });
            });
            output.textures_delta.clear();
        };
        for _ in 0..3 {
            frame(&mut state, Vec::new(), &mut pressed);
        }
        let view_up: Vec<_> = tap(key_of(VIEW))
            .into_iter()
            .chain(tap(Key::ArrowUp))
            .collect();
        frame(&mut state, view_up, &mut pressed);
        assert_eq!(state.bar(), Some(0), "VIEW + up is the bar");
        frame(&mut state, Vec::new(), &mut pressed);
        frame(&mut state, tap(key_of(OPEN)).to_vec(), &mut pressed);
        assert!(pressed, "OPEN pressed the bar's button");
        let view_down: Vec<_> = tap(key_of(VIEW))
            .into_iter()
            .chain(tap(Key::ArrowDown))
            .collect();
        frame(&mut state, view_down, &mut pressed);
        assert_eq!(state.bar(), None, "VIEW + down is the cards again");
        assert!(
            !take_leave(&ctx),
            "between the cards and the bar, the keys stay"
        );

        let view = |arrow| -> Vec<_> { tap(key_of(VIEW)).into_iter().chain(tap(arrow)).collect() };
        frame(&mut state, view(Key::ArrowRight), &mut pressed);
        assert!(
            take_leave(&ctx),
            "VIEW + right from the only card asks for the host's window"
        );
        assert!(!take_leave(&ctx), "once");
        frame(&mut state, view(Key::ArrowUp), &mut pressed);
        assert!(!take_leave(&ctx), "up to the bar stays");
        frame(&mut state, view(Key::ArrowUp), &mut pressed);
        assert!(take_leave(&ctx), "up past the top bar asks too");
        assert_eq!(state.bar(), Some(0), "the cursor waits where it was");
    }

    /// **OPEN while a verb is armed ends its gesture, keeping it, and opens nothing**, as in
    /// newDAWn (the owner, 2026-10-08): its Enter isn't left for a control to start typing a
    /// value. With nothing armed, Enter is left for the control again.
    #[test]
    fn under_the_language_open_keeps_an_armed_edit_and_types_nothing() {
        let ctx = egui::Context::default();
        let mut state = State::default();
        let key = |key, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let read_with = |state: &mut State, events: Vec<egui::Event>| {
            let mut left = false;
            let mut keys = ValueKeys::default();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    language::read(
                        ui.ctx(),
                        state,
                        false,
                        &|_| false,
                        &language::Stops {
                            surface: &|_| false,
                            item: &|_| false,
                        },
                        &mut |_, _| {},
                    );
                    left = ui.input(|input| {
                        input.events.iter().any(|event| {
                            matches!(
                                event,
                                egui::Event::Key {
                                    key,
                                    pressed: true,
                                    ..
                                } if *key == key_of(OPEN)
                            )
                        })
                    });
                    keys = take_value_keys(ui.ctx());
                },
            );
            output.textures_delta.clear();
            (left, keys)
        };
        // VALUE, →: armed and stepped. Enter keeps the edit, and no control sees it.
        let value_right = vec![
            key(key_of(VALUE), true),
            key(key_of(VALUE), false),
            key(Key::ArrowRight, true),
            key(Key::ArrowRight, false),
        ];
        let _ = read_with(&mut state, value_right);
        let enter = || vec![key(key_of(OPEN), true), key(key_of(OPEN), false)];
        let (left, keys) = read_with(&mut state, enter());
        assert!(keys.keep, "the edit is kept");
        assert!(!left, "no value is typed");
        let (left, _) = read_with(&mut state, enter());
        assert!(left, "with nothing armed, Enter is the control's");
    }

    /// **DUPLICATE has nothing to copy in an editor**: a press that arms it is ended at once, so
    /// the arrows after it move the cursor, and a value edit it ends is kept, not cancelled.
    #[test]
    fn under_the_language_duplicate_ends_at_once_and_keeps_a_value_edit() {
        let ctx = egui::Context::default();
        let mut state = State::default();
        let key = |key, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let read_with = |state: &mut State, events: Vec<egui::Event>| {
            let mut keys = ValueKeys::default();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    language::read(
                        ui.ctx(),
                        state,
                        false,
                        &|_| false,
                        &language::Stops {
                            surface: &|_| false,
                            item: &|_| false,
                        },
                        &mut |_, _| {},
                    );
                    keys = take_value_keys(ui.ctx());
                },
            );
            output.textures_delta.clear();
            keys
        };
        // VALUE, →, then DUPLICATE: the edit is kept, nothing cancelled,
        // and nothing is left armed.
        let _ = read_with(
            &mut state,
            vec![
                key(key_of(VALUE), true),
                key(key_of(VALUE), false),
                key(Key::ArrowRight, true),
                key(Key::ArrowRight, false),
            ],
        );
        let keys = read_with(
            &mut state,
            vec![key(key_of(DUPLICATE), true), key(key_of(DUPLICATE), false)],
        );
        assert!(keys.keep && !keys.cancel, "the value edit is kept");
        assert_eq!(
            language::engine(&mut state).arrows(),
            mxm_keys::Arrows::Navigate,
            "nothing is left armed"
        );
    }

    /// **The keyboard language's bare arrows keep to the card**, and ← → to the row: at the end
    /// of either they stop, and VIEW + an arrow goes to the next card.
    #[test]
    fn under_the_language_the_arrows_keep_to_the_card_and_the_row() {
        let ctx = egui::Context::default();
        let mut state = State::default();
        // Card 1: a row of two, and one below them; card 2 to the right, level with the first row.
        let spots = vec![
            spot(1, "a", 0.0, 0.0),
            spot(1, "b", 50.0, 0.0),
            spot(1, "c", 0.0, 60.0),
            spot(2, "d", 120.0, 0.0),
            spot(2, "e", 120.0, 70.0),
        ];
        let cards = |state: &State| (state.card(), state.parameter().map(str::to_owned));
        frame(&ctx, &mut state, &spots, egui::RawInput::default());
        assert_eq!(cards(&state), (Some(1), Some("a".into())));
        let arrow = |key| press(key, egui::Modifiers::NONE);
        frame(&ctx, &mut state, &spots, arrow(Key::ArrowRight));
        assert_eq!(cards(&state), (Some(1), Some("b".into())));
        frame(&ctx, &mut state, &spots, arrow(Key::ArrowRight));
        assert_eq!(
            cards(&state),
            (Some(1), Some("b".into())),
            "the row ends; the card doesn't change"
        );
        frame(&ctx, &mut state, &spots, arrow(Key::ArrowDown));
        assert_eq!(
            cards(&state),
            (Some(1), Some("c".into())),
            "down is the next row, most in line"
        );
        frame(&ctx, &mut state, &spots, arrow(Key::ArrowRight));
        assert_eq!(
            cards(&state),
            (Some(1), Some("c".into())),
            "right never drops to another row"
        );
        frame(&ctx, &mut state, &spots, arrow(Key::ArrowDown));
        assert_eq!(cards(&state), (Some(1), Some("c".into())), "the card ends");
        // VIEW + right is the next card.
        frame(
            &ctx,
            &mut state,
            &spots,
            egui::RawInput {
                events: vec![
                    egui::Event::Key {
                        key: key_of(VIEW),
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::Key {
                        key: key_of(VIEW),
                        physical_key: None,
                        pressed: false,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::Key {
                        key: Key::ArrowRight,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        assert_eq!(state.card(), Some(2), "VIEW + right is the next card");
    }

    /// **A window that reads the shared keymap folder takes the keys of the keymap in use there**
    /// (the owner, 2026-10-12: "a unified key language in the daw and in the plugins"), and one
    /// that reads none keeps the default. Uses a keymap of the user's own on purpose: the default
    /// with VIEW and MICRO swapped, so VIEW's key is another job's in the default.
    #[test]
    fn a_window_reading_the_keymap_folder_takes_its_keys() {
        let default = mxm_keys::Keymap::default();
        let micro = mxm_keys::Job::Step(mxm_keys::Step::Micro);
        let (old_view, view) = (
            default.keys(VIEW).next().expect("the default binds VIEW"),
            default.keys(micro).next().expect("the default binds MICRO"),
        );
        let mine = mxm_keys::keymap::SHIPPED[0]
            .1
            .replace(&format!("view = {}", old_view.name()), "view = @")
            .replace(
                &format!("micro = {}", view.name()),
                &format!("micro = {}", old_view.name()),
            )
            .replace("view = @", &format!("view = {}", view.name()));
        let view = Key::ALL
            .iter()
            .copied()
            .find(|key| language::to_key(*key) == Some(view))
            .expect("egui has the key");
        let folder = std::env::current_exe()
            .expect("the test binary has a path")
            .parent()
            .expect("in a folder")
            .join(format!("mxm-ui-keymap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        crate::keymaps::set_wanted(&folder, "mine").expect("the choice is written");
        std::fs::write(crate::keymaps::file(&folder, "mine"), mine).expect("the keymap is written");

        let spots = vec![spot(1, "a", 0.0, 0.0), spot(2, "b", 120.0, 0.0)];
        let key = |key, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let card_after = |read: bool| {
            let ctx = egui::Context::default();
            if read {
                use_keymap_in(&ctx, &folder);
            }
            let mut state = State::default();
            frame(&ctx, &mut state, &spots, egui::RawInput::default());
            frame(
                &ctx,
                &mut state,
                &spots,
                egui::RawInput {
                    events: vec![
                        key(view, true),
                        key(view, false),
                        key(Key::ArrowRight, true),
                    ],
                    ..Default::default()
                },
            );
            state.card()
        };
        assert_eq!(card_after(true), Some(2), "VIEW + right, in the user's own");
        assert_eq!(card_after(false), Some(1), "the default's job on that key");
    }

    /// **The page changes under the cursor** (a tab chosen, with the keys or the mouse): the
    /// cursor goes to the first card of the page shown, and VIEW + an arrow starts from there.
    #[test]
    fn under_the_language_a_new_page_takes_the_cursor_to_its_first_card() {
        let ctx = egui::Context::default();
        let mut state = State::default();
        let first_page = vec![spot(1, "a", 0.0, 0.0), spot(2, "b", 100.0, 0.0)];
        let second_page = vec![spot(3, "c", 0.0, 0.0), spot(4, "d", 100.0, 0.0)];
        let order = [1, 2, 3, 4];
        let page = |ctx: &egui::Context, state: &mut State, spots: &[Spot], input| {
            let mut output = ctx.run_ui(input, |ui| {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(last_id(), spots.to_vec()));
                let _ = run(ui.ctx(), state, &order, &cards(spots), false);
            });
            output.textures_delta.clear();
        };
        page(&ctx, &mut state, &first_page, egui::RawInput::default());
        assert_eq!(state.card(), Some(1));
        // The second page is shown: the cursor follows it.
        page(&ctx, &mut state, &second_page, egui::RawInput::default());
        assert_eq!((state.card(), state.parameter()), (Some(3), Some("c")));
        // VIEW + right from there is the next card on this page.
        let view_right = egui::RawInput {
            events: [
                (key_of(VIEW), true),
                (key_of(VIEW), false),
                (Key::ArrowRight, true),
            ]
            .into_iter()
            .map(|(key, pressed)| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
            .collect(),
            ..Default::default()
        };
        page(&ctx, &mut state, &second_page, view_right);
        assert_eq!(state.card(), Some(4));
    }

    /// **On a value a step key edits, VALUE implied** (newDAWn's owner, 2026-10-09), decided key
    /// by key: a move onto a value and a step key in one frame edit it, a move off one doesn't.
    #[test]
    fn under_the_language_a_step_key_edits_the_value_the_cursor_is_on_then() {
        let ctx = egui::Context::default();
        let mut state = State::default();
        // A knob, and a remove mark (no value) to its right.
        let mut mark = spot(1, "x", 50.0, 0.0);
        mark.value = false;
        let spots = vec![spot(1, "a", 0.0, 0.0), mark];
        frame(&ctx, &mut state, &spots, egui::RawInput::default());
        assert_eq!(state.parameter(), Some("a"));
        let taps = |keys: &[Key]| egui::RawInput {
            events: keys
                .iter()
                .flat_map(|&key| {
                    [true, false].map(|pressed| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    })
                })
                .collect(),
            ..Default::default()
        };
        // → onto the mark, then COARSE ↑, in one frame: no value there, nothing to edit.
        frame(
            &ctx,
            &mut state,
            &spots,
            taps(&[Key::ArrowRight, key_of(COARSE), Key::ArrowUp]),
        );
        assert_eq!(state.parameter(), Some("x"));
        assert!(take_value_keys(&ctx).presses.is_empty());
        // ← back onto the knob, then COARSE ↑ and →, kept: a coarse step, then a snap.
        frame(
            &ctx,
            &mut state,
            &spots,
            taps(&[
                Key::ArrowLeft,
                key_of(COARSE),
                Key::ArrowUp,
                Key::ArrowRight,
                key_of(OUT),
            ]),
        );
        assert_eq!(state.parameter(), Some("a"));
        let keys = take_value_keys(&ctx);
        let coarse = |snap| Press {
            up: true,
            coarse: true,
            finer: false,
            snap,
        };
        assert_eq!(keys.presses, [coarse(false), coarse(true)]);
        assert!(keys.keep);
    }

    /// **OPEN on a parameter asks to type its value** (newDAWn's keyboard-reach plan, S12): for the
    /// cursor's parameter only, taken once as it draws, and over at the next frame if nothing took
    /// it.
    #[test]
    fn under_the_language_open_on_a_parameter_asks_to_type_it() {
        let ctx = egui::Context::default();
        let mut state = State::default();
        let spots = vec![spot(1, "a", 0.0, 0.0), spot(1, "b", 50.0, 0.0)];
        frame(&ctx, &mut state, &spots, egui::RawInput::default());
        assert_eq!(state.parameter(), Some("a"));
        let took = |key: &'static str| {
            let mut took = false;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                card(ui, 1, |ui| took = take_type(ui, key));
            });
            output.textures_delta.clear();
            took
        };
        let open = || press(key_of(OPEN), egui::Modifiers::NONE);
        frame(&ctx, &mut state, &spots, open());
        assert!(!took("b"), "only the cursor's parameter");
        assert!(took("a"), "OPEN asks to type it");
        assert!(!took("a"), "once");
        frame(&ctx, &mut state, &spots, open());
        frame(&ctx, &mut state, &spots, egui::RawInput::default());
        assert!(
            !took("a"),
            "a request nothing took is over at the next frame"
        );
    }

    /// A value edit and a move after it, in one frame, edit the parameter the edit was typed on:
    /// the move waits for the next frame, as it would have typed slowly.
    #[test]
    fn a_move_after_a_value_edit_in_one_frame_waits_so_the_edit_stays_on_its_parameter() {
        let ctx = egui::Context::default();
        let mut state = State::default();
        let spots = vec![spot(1, "a", 0.0, 0.0), spot(1, "b", 50.0, 0.0)];
        frame(&ctx, &mut state, &spots, egui::RawInput::default());
        assert_eq!(state.parameter(), Some("a"));
        let taps = |keys: &[Key]| egui::RawInput {
            events: keys
                .iter()
                .flat_map(|&key| {
                    [true, false].map(|pressed| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    })
                })
                .collect(),
            ..Default::default()
        };
        frame(
            &ctx,
            &mut state,
            &spots,
            taps(&[key_of(COARSE), Key::ArrowUp, key_of(OUT), Key::ArrowRight]),
        );
        assert_eq!(state.parameter(), Some("a"), "the edit's frame stays on a");
        let keys = take_value_keys(&ctx);
        assert_eq!(keys.presses.len(), 1);
        assert!(keys.keep);
        frame(&ctx, &mut state, &spots, egui::RawInput::default());
        assert_eq!(
            state.parameter(),
            Some("b"),
            "the move came the frame after"
        );
        assert_eq!(
            take_value_keys(&ctx),
            ValueKeys::default(),
            "b gets no edit"
        );
    }

    /// VIEW + an arrow to a card on another page, and a step key in the same frame: the step key
    /// waits for that page to be drawn, and edits the parameter the cursor lands on there.
    #[test]
    fn keys_after_a_move_to_another_page_wait_for_it_and_edit_there() {
        let ctx = egui::Context::default();
        let mut state = State::default();
        let first_page = vec![spot(1, "a", 0.0, 0.0)];
        let second_page = vec![spot(2, "b", 0.0, 0.0)];
        let order = [1, 2];
        let page = |ctx: &egui::Context, state: &mut State, spots: &[Spot], keys: &[Key]| {
            let input = egui::RawInput {
                events: keys
                    .iter()
                    .flat_map(|&key| {
                        [true, false].map(|pressed| egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        })
                    })
                    .collect(),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(last_id(), spots.to_vec()));
                let _ = run(ui.ctx(), state, &order, &cards(spots), false);
            });
            output.textures_delta.clear();
        };
        page(&ctx, &mut state, &first_page, &[]);
        assert_eq!(state.parameter(), Some("a"));
        page(
            &ctx,
            &mut state,
            &first_page,
            &[
                key_of(VIEW),
                Key::ArrowRight,
                key_of(COARSE),
                Key::ArrowUp,
                key_of(OUT),
            ],
        );
        assert_eq!(state.card(), Some(2));
        assert_eq!(
            take_value_keys(&ctx),
            ValueKeys::default(),
            "nothing edits a"
        );
        page(&ctx, &mut state, &second_page, &[]);
        assert_eq!(state.parameter(), Some("b"));
        let keys = take_value_keys(&ctx);
        assert_eq!(keys.presses.len(), 1, "COARSE ↑ edited b once it was drawn");
        assert!(keys.keep);
    }
}
