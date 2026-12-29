//! Grid sheets: what fills the room a page's cards leave empty.
//!
//! A page whose cards do not reach the window's edges leaves bare canvas: to the right of a short
//! row, and below the last one. A **grid sheet** fills each such room with a blueprint's grid
//! (the owner, 2026-11-29: *"Remove the diagrams, keep the blueprint grids, but make it more
//! subdued than the real modules so the dont take the attention"*) and a made-up circuit over it
//! ([`circuit`]; *"fake electronic circuits that just looks buzy, but does not mean anything ... As
//! faint as the grid"*), framed as a card is (*"the same border color as the real modules"*).
//! The grid is `sheet_grid` and the circuit `sheet_circuit` (a shade darker in the light theme),
//! both fainter against the canvas than a card's border
//! (`a_sheets_grid_and_circuit_are_fainter_than_a_cards_border`); the frame is `border`. No paper, no
//! lettering, nothing that reads as a control, and the same however the instrument is patched or
//! played.
//!
//! **One tile, drawn once, shown through every room** (the owner, 2026-11-29: *"would it save cpu
//! to just make a single 4K circuit on window open, and then just reveal parts of it? Or a 2K
//! circuit that can be tiled?"*). The grid and the circuit are drawn into one image of about 2048
//! pixels a side ([`TILE`]), a texture uploaded once for a scale and a theme; a room is a few
//! textured rectangles cut from it, the tile repeating across the window. So the rooms are windows
//! onto one sheet lying under the cards, its squares running on from one room to the next, and a
//! frame costs four corners a room. The circuit's board wraps round ([`circuit`]), so the tile
//! repeats without a seam.
//!
//! **It is not a card the layout knows.** It is never a paging [`super::Item`], never in
//! [`super::editor::Report::visible`], never a widget and never part of the content the pager
//! allocates: the planner, the opening size and the keyboard see exactly the page they saw
//! without it. It takes only room nothing else wanted, and none while the page scrolls.

use std::hash::{Hash, Hasher};

use egui::emath::GuiRounding;
use egui::epaint::Mesh;
use egui::{Color32, ColorImage, Painter, Rect, Shape, Stroke, TextureId, pos2};

use crate::flow::GAP;
use crate::space::{HAIRLINE, SPACE_3};
use crate::theme::Tokens;

mod circuit;

/// A grid square in points, about: in pixels, the nearest whole number. Every fourth line is a
/// major one.
const GRID: f32 = SPACE_3;
/// The narrowest or shallowest empty strip that still gets a grid sheet: one grid square (`GRID`,
/// equal to `flow::GAP`), so any visible blank area wider than a card gutter carries the circuit
/// board pattern without drawing a crushed sub-square sliver.
pub const MIN_SIDE: f32 = GRID;
/// How many squares a major line spans.
const MAJOR: i32 = 4;
/// How far a fine line is from the canvas toward `sheet_grid`.
const FINE: f32 = 0.4;
/// The tile's side at most, in pixels: the owner's *"2K circuit that can be tiled"*. At 1× it is
/// 256 squares, 2048 points, before it repeats; its image is 16 MB.
const TILE: i32 = 2048;

/// One drawn row of a page: where it starts, how tall it is, and where its last card ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub top: f32,
    pub height: f32,
    pub end: f32,
}

/// The rectangles of `viewport` no card is in, each a gap ([`GAP`]) clear of every card: to the
/// right of each row, and below the last one, each at least `least` across and down.
///
/// Below the last row when at least `least` of height remains: if the last row also leaves at
/// least `least` to its right, that right-hand sheet runs down to the viewport's bottom and the
/// bottom band stops at `last.end`; otherwise the bottom band spans the full viewport width so no
/// blank bottom-right corner is left behind. Empty when there are no rows.
#[must_use]
pub fn free_space(viewport: Rect, rows: &[Row], least: f32) -> Vec<Rect> {
    let Some(last) = rows.last() else {
        return Vec::new();
    };
    let below = last.top + last.height + GAP;
    let deep = viewport.bottom() - below >= least;
    let last_has_right = viewport.right() - (last.end + GAP) >= least;
    let mut free = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let bottom = if deep && index + 1 == rows.len() {
            viewport.bottom()
        } else {
            row.top + row.height
        };
        free.push(Rect::from_min_max(
            pos2(row.end + GAP, row.top),
            pos2(viewport.right(), bottom),
        ));
    }
    if deep {
        let right = if last_has_right {
            last.end
        } else {
            viewport.right()
        };
        free.push(Rect::from_min_max(
            pos2(viewport.left(), below),
            pos2(right, viewport.bottom()),
        ));
    }
    free.retain(|rect| rect.width() >= least && rect.height() >= least);
    free
}

/// A grid square in pixels at `ppp`, and how many squares the tile is across: whole major squares,
/// as many as [`TILE`] holds.
fn geometry(ppp: f32) -> (i32, i32) {
    let pitch = ((GRID * ppp).round() as i32).max(MAJOR);
    (pitch, TILE / pitch / MAJOR * MAJOR)
}

/// Draws a grid sheet over `rect`: the tile ([`tile`]) seen through it, and a frame round it in a
/// card's `border`.
pub fn paint(painter: &Painter, tokens: &Tokens, rect: Rect) {
    let ppp = painter.pixels_per_point();
    let (texture, side) = tile(painter.ctx(), tokens, ppp);
    let mut mesh = Mesh::with_texture(texture);
    for (piece, uv) in pieces(rect, ppp, side) {
        mesh.add_rect_with_uv(piece, uv, Color32::WHITE);
    }
    painter.add(Shape::mesh(mesh));
    painter.add(frame(tokens, rect, ppp));
}

/// The tile's texture and its side in pixels: from the cache while the scale and the theme are
/// the ones it was drawn for, else drawn and uploaded now.
fn tile(ctx: &egui::Context, tokens: &Tokens, ppp: f32) -> (TextureId, i32) {
    let signature = {
        let mut hasher = std::hash::DefaultHasher::new();
        let inks = (tokens.sheet_grid, tokens.sheet_circuit, tokens.canvas);
        (ppp.to_bits(), inks).hash(&mut hasher);
        hasher.finish()
    };
    let id = egui::Id::new("mxm-ui-sheet-tile");
    if let Some((_, texture, side)) = ctx
        .data(|d| d.get_temp::<(u64, egui::TextureHandle, i32)>(id))
        .filter(|(drawn_for, _, _)| *drawn_for == signature)
    {
        return (texture.id(), side);
    }
    let (pitch, squares) = geometry(ppp);
    let texture = ctx.load_texture(
        "mxm-ui-sheet-tile",
        draw(tokens, pitch, squares),
        egui::TextureOptions::NEAREST,
    );
    let side = pitch * squares;
    let drawn = texture.id();
    ctx.data_mut(|d| d.insert_temp(id, (signature, texture, side)));
    (drawn, side)
}

/// `rect` cut where the tile repeats, each piece with the part of the tile it shows, a texel to a
/// pixel: the tile's corner at the window's, so every room shows the same sheet.
fn pieces(rect: Rect, ppp: f32, side: i32) -> Vec<(Rect, Rect)> {
    let (x0, x1) = ((rect.left() * ppp).round(), (rect.right() * ppp).round());
    let (y0, y1) = ((rect.top() * ppp).round(), (rect.bottom() * ppp).round());
    let side = side as f32;
    let spans = |from: f32, to: f32| {
        let mut spans = Vec::new();
        let mut at = from;
        while at < to {
            let start = (at / side).floor() * side;
            let end = to.min(start + side);
            spans.push((at, end, (at - start) / side, (end - start) / side));
            at = end;
        }
        spans
    };
    let mut out = Vec::new();
    for &(top, bottom, v0, v1) in &spans(y0, y1) {
        for &(left, right, u0, u1) in &spans(x0, x1) {
            out.push((
                Rect::from_min_max(pos2(left, top) / ppp, pos2(right, bottom) / ppp),
                Rect::from_min_max(pos2(u0, v0), pos2(u1, v1)),
            ));
        }
    }
    out
}

/// The frame round `rect`, a card's border.
fn frame(tokens: &Tokens, rect: Rect, ppp: f32) -> Shape {
    let snap = |v: f32| v.round_to_pixel_center(ppp);
    Shape::rect_stroke(
        Rect::from_min_max(
            pos2(snap(rect.left()), snap(rect.top())),
            pos2(snap(rect.right()), snap(rect.bottom())),
        ),
        0,
        Stroke::new(HAIRLINE, tokens.border),
        egui::StrokeKind::Middle,
    )
}

/// An image that wraps round: whatever is drawn past an edge comes in at the other.
struct Raster {
    side: i32,
    pixels: Vec<Color32>,
}

impl Raster {
    fn at(&mut self, x: i32, y: i32) -> &mut Color32 {
        let index = y.rem_euclid(self.side) * self.side + x.rem_euclid(self.side);
        &mut self.pixels[index as usize]
    }

    /// Pixels `x0..x1` × `y0..y1` in `colour`.
    fn fill(&mut self, [x0, y0]: [i32; 2], [x1, y1]: [i32; 2], colour: Color32) {
        for y in y0..y1 {
            for x in x0..x1 {
                *self.at(x, y) = colour;
            }
        }
    }

    /// A one-pixel outline round pixels `min..=max`.
    fn outline(&mut self, min: [i32; 2], max: [i32; 2], colour: Color32) {
        self.fill(min, [max[0] + 1, min[1] + 1], colour);
        self.fill([min[0], max[1]], [max[0] + 1, max[1] + 1], colour);
        self.fill(min, [min[0] + 1, max[1] + 1], colour);
        self.fill([max[0], min[1]], [max[0] + 1, max[1] + 1], colour);
    }

    /// A one-pixel line from pixel `a` to pixel `b`, straight or at 45°.
    fn line(&mut self, a: [i32; 2], b: [i32; 2], colour: Color32) {
        let d = [(b[0] - a[0]).signum(), (b[1] - a[1]).signum()];
        let steps = (b[0] - a[0]).abs().max((b[1] - a[1]).abs());
        for i in 0..=steps {
            *self.at(a[0] + i * d[0], a[1] + i * d[1]) = colour;
        }
    }

    /// A disc of `radius` round `centre` (in pixels, a pixel's centre at its index + ½), its edge
    /// smoothed: each pixel moved toward `colour` by how much of it the disc covers.
    fn disc(&mut self, centre: [f32; 2], radius: f32, colour: Color32) {
        let reach = radius.ceil() as i32 + 1;
        let (cx, cy) = (centre[0].floor() as i32, centre[1].floor() as i32);
        for y in cy - reach..=cy + reach {
            for x in cx - reach..=cx + reach {
                let d = ((x as f32 + 0.5 - centre[0]).powi(2)
                    + (y as f32 + 0.5 - centre[1]).powi(2))
                .sqrt();
                let cover = (radius + 0.5 - d).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let pixel = self.at(x, y);
                    *pixel = pixel.lerp_to_gamma(colour, cover);
                }
            }
        }
    }
}

/// The tile: the canvas, the grid's lines every `pitch` pixels, and over them a board of `squares`
/// a side ([`circuit::make`]), a node at each square's centre: the grid in `sheet_grid` (a fine line
/// [`FINE`] of the way to it), the circuit in `sheet_circuit`, a chip's body and a via's eye the
/// canvas.
fn draw(tokens: &Tokens, pitch: i32, squares: i32) -> ColorImage {
    use circuit::End;
    let side = pitch * squares;
    let (grid, ink, paper) = (tokens.sheet_grid, tokens.sheet_circuit, tokens.canvas);
    let mut raster = Raster {
        side,
        pixels: vec![paper; (side * side) as usize],
    };
    // The fine lines first, so a major one crossing them is never broken.
    for major in [false, true] {
        let colour = if major {
            grid
        } else {
            paper.lerp_to_gamma(grid, FINE)
        };
        for i in (0..squares).filter(|i| (i % MAJOR == 0) == major) {
            raster.fill([i * pitch, 0], [i * pitch + 1, side], colour);
            raster.fill([0, i * pitch], [side, i * pitch + 1], colour);
        }
    }
    let unit = pitch as f32;
    let centre = |p: [i32; 2]| [p[0] * pitch + pitch / 2, p[1] * pitch + pitch / 2];
    let middle = |p: [i32; 2]| {
        let c = centre(p);
        [c[0] as f32 + 0.5, c[1] as f32 + 0.5]
    };
    let size = |share: f32| ((share * unit).round() as i32).max(2);
    let board = circuit::make(squares);
    for trace in &board.traces {
        for pair in trace.corners.windows(2) {
            raster.line(centre(pair[0]), centre(pair[1]), ink);
        }
        let ends = [trace.corners[0], trace.corners[trace.corners.len() - 1]];
        for (end, node) in trace.ends.iter().zip(ends) {
            match end {
                End::Pad => raster.disc(middle(node), 0.28 * unit, ink),
                End::Via => {
                    raster.disc(middle(node), 0.3 * unit, ink);
                    raster.disc(middle(node), 0.3 * unit - 1.0, paper);
                }
                End::Pin => {}
            }
        }
    }
    for chip in &board.chips {
        let inset = size(0.3);
        let (lo, hi) = (centre(chip.min), centre(chip.max));
        let (lo, hi) = (
            [lo[0] - inset, lo[1] - inset],
            [hi[0] + inset, hi[1] + inset],
        );
        raster.fill(lo, [hi[0] + 1, hi[1] + 1], paper);
        raster.outline(lo, hi, ink);
        raster.disc(
            [lo[0] as f32 + 0.5 * unit, lo[1] as f32 + 0.5 * unit],
            (0.14 * unit).max(0.8),
            ink,
        );
        for pin in &chip.pins {
            let above_or_below = (chip.min[0]..=chip.max[0]).contains(&pin[0]);
            let (w, h) = if above_or_below {
                (size(0.45), size(0.8))
            } else {
                (size(0.8), size(0.45))
            };
            let c = centre(*pin);
            let min = [c[0] - w / 2, c[1] - h / 2];
            raster.fill(min, [min[0] + w, min[1] + h], ink);
        }
    }
    for part in &board.parts {
        let pad = size(0.6);
        for node in part.pads {
            let c = centre(node);
            let min = [c[0] - pad / 2, c[1] - pad / 2];
            raster.fill(min, [min[0] + pad, min[1] + pad], ink);
        }
        let (a, b) = (centre(part.pads[0]), centre(part.pads[1]));
        let margin = size(0.5);
        raster.outline(
            [a[0].min(b[0]) - margin, a[1].min(b[1]) - margin],
            [a[0].max(b[0]) + margin, a[1].max(b[1]) + margin],
            ink,
        );
    }
    ColorImage::new([side as usize, side as usize], raster.pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    fn viewport() -> Rect {
        Rect::from_min_size(pos2(16.0, 60.0), vec2(1868.0, 1100.0))
    }

    /// The drum machine's page as the owner saw it: a full top row, a short second one.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                top: 60.0,
                height: 532.0,
                end: 1840.0,
            },
            Row {
                top: 600.0,
                height: 422.0,
                end: 532.0,
            },
        ]
    }

    fn cards(viewport: Rect, rows: &[Row]) -> Vec<Rect> {
        rows.iter()
            .map(|r| {
                Rect::from_min_max(pos2(viewport.left(), r.top), pos2(r.end, r.top + r.height))
            })
            .collect()
    }

    #[test]
    fn free_space_is_inside_the_viewport_and_a_gap_clear_of_every_card() {
        let (viewport, rows) = (viewport(), rows());
        let free = free_space(viewport, &rows, 30.0);
        assert!(!free.is_empty());
        for room in &free {
            assert!(
                viewport.contains_rect(*room),
                "{room:?} leaves the viewport"
            );
            for card in cards(viewport, &rows) {
                assert!(
                    !room.expand(GAP - 0.01).intersects(card),
                    "{room:?} is within a gap of {card:?}"
                );
            }
        }
        for (i, a) in free.iter().enumerate() {
            for b in &free[i + 1..] {
                assert!(!a.intersects(*b), "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn the_last_rows_room_reaches_the_bottom_and_the_band_lies_under_its_cards() {
        let (viewport, rows) = (viewport(), rows());
        let free = free_space(viewport, &rows, 30.0);
        let last = rows.last().unwrap();
        assert!(free.iter().any(|r| r.left() == last.end + GAP
            && r.top() == last.top
            && r.bottom() == viewport.bottom()));
        assert!(free.iter().any(|r| r.right() == last.end
            && r.top() == last.top + last.height + GAP
            && r.bottom() == viewport.bottom()));
    }

    #[test]
    fn a_band_too_shallow_for_a_card_leaves_every_room_ending_with_its_row() {
        let (viewport, rows) = (viewport(), rows());
        let last = rows.last().unwrap();
        let free = free_space(viewport, &rows, 140.0);
        assert!(!free.is_empty());
        for room in &free {
            assert!(rows.iter().any(|row| room.bottom() == row.top + row.height));
        }
        assert!(free.iter().all(|r| r.bottom() <= last.top + last.height));
    }

    #[test]
    fn a_room_narrower_than_a_card_holds_no_sheet() {
        let (viewport, rows) = (viewport(), rows());
        // The top row ends 44 short of the viewport's right edge: 36 of room after the gap.
        let free = free_space(viewport, &rows, 40.0);
        assert_eq!(free.len(), 2, "{free:?}");
        assert!(free.iter().all(|r| r.top() != rows[0].top), "{free:?}");
    }

    #[test]
    fn a_narrow_last_row_margin_lets_the_bottom_band_span_the_viewport() {
        let viewport = viewport();
        // Last row ends 44 short of the right edge: 36 after the gap, narrower than `least = 40`.
        let rows = vec![Row {
            top: 60.0,
            height: 400.0,
            end: viewport.right() - 44.0,
        }];
        let free = free_space(viewport, &rows, 40.0);
        assert_eq!(free.len(), 1, "{free:?}");
        assert_eq!(free[0].left(), viewport.left());
        assert_eq!(free[0].right(), viewport.right());
        assert_eq!(free[0].bottom(), viewport.bottom());
    }

    #[test]
    fn no_rows_leave_no_room_to_fill() {
        assert!(free_space(viewport(), &[], 30.0).is_empty());
    }

    /// **About as faint as the grid** (the owner, 2026-11-29): every pixel of the tile is the
    /// canvas, the circuit's ink, or between the two — the grid, a smoothed edge, a fine line — in
    /// both themes.
    #[test]
    fn a_tile_is_drawn_in_the_sheets_inks_alone() {
        for tokens in [crate::LIGHT, crate::DARK] {
            let image = draw(&tokens, 8, 64);
            let (paper, ink) = (tokens.canvas, tokens.sheet_circuit);
            let between = |c: Color32| {
                (0..3).all(|i| {
                    let (a, b) = (paper.to_array()[i], ink.to_array()[i]);
                    (a.min(b)..=a.max(b)).contains(&c.to_array()[i])
                })
            };
            assert!(image.pixels.iter().all(|c| between(*c)));
            let inked = image
                .pixels
                .iter()
                .filter(|c| **c == ink || **c == tokens.sheet_grid)
                .count();
            assert!(
                inked * 10 > image.pixels.len(),
                "{inked} of {} pixels inked",
                image.pixels.len()
            );
        }
    }

    /// The tile is whole major squares, as many as 2048 pixels hold, at every scale.
    #[test]
    fn a_tile_is_whole_major_squares() {
        for ppp in [0.75, 1.0, 1.25, 1.5, 2.0, 3.0] {
            let (pitch, squares) = geometry(ppp);
            assert_eq!(squares % MAJOR, 0, "{ppp}");
            assert!(pitch * squares <= TILE, "{ppp}");
            assert!(pitch * (squares + MAJOR) > TILE, "{ppp}");
        }
    }

    /// **A texel to a pixel**: a room's pieces cover it whole, each showing as much of the tile as
    /// it is large; a room's corner shows the tile where the window's sheet has it, so a room that
    /// grows keeps what it showed.
    #[test]
    fn a_room_shows_the_tile_a_texel_to_a_pixel() {
        for ppp in [1.0, 1.5, 2.0] {
            let side = 2048;
            for rect in [
                Rect::from_min_size(pos2(40.0, 40.0), egui::vec2(400.0, 240.0)),
                Rect::from_min_size(pos2(1000.0, 600.0), egui::vec2(2900.0, 1700.0)),
            ] {
                let pieces = pieces(rect, ppp, side);
                let area: f32 = pieces.iter().map(|(p, _)| p.area()).sum();
                assert!((area - rect.area()).abs() < rect.width() + rect.height() + 2.0);
                for (piece, uv) in &pieces {
                    assert!(Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)).contains_rect(*uv));
                    let texels = uv.size() * side as f32;
                    let pixels = piece.size() * ppp;
                    assert!(
                        (texels - pixels).length() < 0.01,
                        "{texels:?} for {pixels:?}"
                    );
                }
                let grown = Rect::from_min_size(rect.min, rect.size() + egui::vec2(80.0, 40.0));
                assert_eq!(pieces[0].1.min, super::pieces(grown, ppp, side)[0].1.min);
            }
        }
    }

    /// What two frames of a page with two rooms drew: each room's textures and its frames.
    fn frames(tokens: &[Tokens; 2]) -> Vec<(Vec<TextureId>, usize)> {
        let ctx = egui::Context::default();
        tokens
            .iter()
            .map(|tokens| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            pos2(0.0, 0.0),
                            egui::vec2(1200.0, 900.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        for min in [pos2(40.0, 40.0), pos2(500.0, 300.0)] {
                            let room = Rect::from_min_size(min, egui::vec2(400.0, 240.0));
                            paint(ui.painter(), tokens, room);
                        }
                    },
                );
                output.textures_delta.clear();
                let mut textures = Vec::new();
                let mut borders = 0;
                for clipped in output.shapes {
                    match clipped.shape {
                        Shape::Mesh(mesh) => textures.push(mesh.texture_id),
                        Shape::Rect(r) if r.stroke.color == tokens.border => borders += 1,
                        other => panic!("a sheet draws no {other:?}"),
                    }
                }
                (textures, borders)
            })
            .collect()
    }

    /// **Drawn once, shown by every room**: two rooms and two frames show one texture; a theme
    /// draws its own. Each room is framed in a card's border.
    #[test]
    fn one_tile_is_drawn_once_and_shown_by_every_room() {
        let same = frames(&[crate::LIGHT, crate::LIGHT]);
        let texture = same[0].0[0];
        for (textures, borders) in &same {
            assert_eq!(textures, &[texture, texture]);
            assert_eq!(*borders, 2);
        }
        let themed = frames(&[crate::LIGHT, crate::DARK]);
        assert_ne!(themed[0].0[0], themed[1].0[0]);
    }
}
