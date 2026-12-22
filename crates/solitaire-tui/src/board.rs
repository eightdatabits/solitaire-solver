//! Drawing a [`GameState`] into a terminal buffer.
//!
//! The board is laid out on a grid of seven card-width columns:
//!
//! ```text
//!  stock  waste(fan)   ♠  ♥  ♣  ♦
//!    1    2    3    4    5    6    7
//!  tableau columns, overlapped downwards
//! ```
//!
//! Rendering also records where every card and pile ended up, so mouse clicks
//! can be mapped back to board positions with [`BoardLayout::hit`].

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use solitaire_core::{Card, Color as SuitColor, Column, GameState, PileId, Suit, TABLEAU_COLUMNS};

/// How large cards are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardSize {
    /// Boxed cards, 7 cells wide and 5 rows tall.
    Full,
    /// One-row cards such as `[10♥]`.
    Compact,
}

/// The user's card size preference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SizePref {
    /// Full size when it fits, compact otherwise.
    #[default]
    Auto,
    Full,
    Compact,
}

impl SizePref {
    /// The next preference in the cycle Auto → Full → Compact → Auto.
    #[must_use]
    pub fn next(self) -> SizePref {
        match self {
            SizePref::Auto => SizePref::Full,
            SizePref::Full => SizePref::Compact,
            SizePref::Compact => SizePref::Auto,
        }
    }

    /// A short name for status messages.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            SizePref::Auto => "auto",
            SizePref::Full => "full",
            SizePref::Compact => "compact",
        }
    }

    /// The size to draw `state` at within `area`.
    #[must_use]
    pub fn resolve(self, state: &GameState, area: Rect) -> CardSize {
        match self {
            SizePref::Full => CardSize::Full,
            SizePref::Compact => CardSize::Compact,
            SizePref::Auto => {
                let (w, h) = required_size(state, CardSize::Full);
                if area.width >= w && area.height >= h {
                    CardSize::Full
                } else {
                    CardSize::Compact
                }
            }
        }
    }
}

/// Display options for the board.
#[derive(Debug, Clone, Copy)]
pub struct BoardOptions {
    /// Use only ASCII characters (suit letters, `+-|` borders).
    pub ascii: bool,
    /// Card size to draw at.
    pub size: CardSize,
    /// How many waste cards to fan out (the top one is always playable).
    pub waste_fan: usize,
}

/// A position on the board. For tableau columns `depth` is the index into the
/// column's face-up cards; it is zero for every other pile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spot {
    pub pile: PileId,
    pub depth: usize,
}

impl Spot {
    /// A spot on a pile other than a tableau card.
    #[must_use]
    pub const fn pile(pile: PileId) -> Spot {
        Spot { pile, depth: 0 }
    }
}

/// Cards to emphasize when drawing.
#[derive(Debug, Clone, Copy, Default)]
pub struct Highlights {
    /// The keyboard cursor.
    pub cursor: Option<Spot>,
    /// The cards picked up for a move (for a tableau spot, the card at
    /// `depth` and everything above it).
    pub selection: Option<Spot>,
    /// The pile the last move took cards from.
    pub source: Option<PileId>,
    /// The pile the last move put cards on, and how many cards it put there.
    pub moved: Option<(PileId, usize)>,
}

const CURSOR_BG: Color = Color::Yellow;
const SELECTION_BG: Color = Color::LightCyan;
const MOVED_BG: Color = Color::LightGreen;
const SOURCE_BG: Color = Color::LightMagenta;

/// One drawn element of the board.
#[derive(Debug, Clone, Copy)]
struct Region {
    rect: Rect,
    spot: Spot,
    /// Whether this region is a face-up card or empty slot that highlights
    /// apply to (rather than a face-down card or a fan backdrop).
    highlightable: bool,
}

/// Where everything was drawn, for mapping mouse clicks back to the board.
#[derive(Debug, Clone, Default)]
pub struct BoardLayout {
    regions: Vec<Region>,
}

impl BoardLayout {
    /// The board position at the given terminal cell, if any. Later (higher)
    /// cards take precedence over the cards they overlap.
    #[must_use]
    pub fn hit(&self, x: u16, y: u16) -> Option<Spot> {
        self.regions
            .iter()
            .rev()
            .find(|r| r.rect.contains(Position::new(x, y)))
            .map(|r| r.spot)
    }
}

/// Cell dimensions for a card size.
#[derive(Debug, Clone, Copy)]
struct Geometry {
    /// Card width.
    w: u16,
    /// Card height when fully visible.
    h: u16,
    /// Horizontal gap between columns.
    gap: u16,
    /// Horizontal offset between fanned waste cards.
    fan: u16,
}

impl CardSize {
    const fn geometry(self) -> Geometry {
        match self {
            CardSize::Full => Geometry {
                w: 7,
                h: 5,
                gap: 2,
                fan: 4,
            },
            CardSize::Compact => Geometry {
                w: 5,
                h: 1,
                gap: 2,
                fan: 4,
            },
        }
    }
}

fn column_rows(column: &Column, geo: Geometry) -> u16 {
    let n = u16::try_from(column.len()).unwrap_or(u16::MAX);
    n.saturating_sub(1) + geo.h
}

/// The width and height needed to draw `state` at `size` without clipping.
#[must_use]
pub fn required_size(state: &GameState, size: CardSize) -> (u16, u16) {
    let geo = size.geometry();
    let columns = TABLEAU_COLUMNS as u16;
    let width = 2 + columns * geo.w + (columns - 1) * geo.gap;
    let tallest = state
        .tableau()
        .iter()
        .map(|c| column_rows(c, geo))
        .max()
        .unwrap_or(geo.h);
    (width, geo.h + 1 + tallest)
}

/// Draws a game state.
#[derive(Debug)]
pub struct Board<'a> {
    pub state: &'a GameState,
    pub options: BoardOptions,
    pub highlights: Highlights,
}

impl Board<'_> {
    /// Draws the board into `area` of `buf` and returns where things went.
    pub fn render(self, area: Rect, buf: &mut Buffer) -> BoardLayout {
        let mut painter = Painter {
            buf,
            clip: area,
            ascii: self.options.ascii,
            size: self.options.size,
            geo: self.options.size.geometry(),
            regions: Vec::new(),
        };
        painter.board(self.state, area, self.options.waste_fan);
        painter.highlight(self.state, self.highlights);
        BoardLayout {
            regions: painter.regions,
        }
    }
}

struct Painter<'a> {
    buf: &'a mut Buffer,
    clip: Rect,
    ascii: bool,
    size: CardSize,
    geo: Geometry,
    regions: Vec<Region>,
}

/// Box-drawing characters for one card style.
struct Frame {
    tl: char,
    tr: char,
    bl: char,
    br: char,
    h: char,
    v: char,
    back: char,
}

const UNICODE_FRAME: Frame = Frame {
    tl: '╭',
    tr: '╮',
    bl: '╰',
    br: '╯',
    h: '─',
    v: '│',
    back: '░',
};
const ASCII_FRAME: Frame = Frame {
    tl: '+',
    tr: '+',
    bl: '+',
    br: '+',
    h: '-',
    v: '|',
    back: '#',
};

fn face_style() -> Style {
    Style::new().bg(Color::White).fg(Color::DarkGray)
}

fn suit_style(suit: Suit) -> Style {
    let fg = match suit.color() {
        SuitColor::Red => Color::Red,
        SuitColor::Black => Color::Black,
    };
    face_style().fg(fg).add_modifier(Modifier::BOLD)
}

fn back_style() -> Style {
    Style::new().bg(Color::Blue).fg(Color::LightBlue)
}

fn slot_style() -> Style {
    Style::new().fg(Color::DarkGray)
}

impl Painter<'_> {
    fn frame(&self) -> &'static Frame {
        if self.ascii {
            &ASCII_FRAME
        } else {
            &UNICODE_FRAME
        }
    }

    fn suit_char(&self, suit: Suit) -> char {
        if self.ascii {
            suit.letter()
        } else {
            suit.symbol()
        }
    }

    fn label(&self, card: Card) -> String {
        format!("{}{}", card.rank.label(), self.suit_char(card.suit))
    }

    /// Writes `text` starting at (x, y), clipped to the board area.
    fn put(&mut self, x: u16, y: u16, text: &str, style: Style) {
        for (i, ch) in text.chars().enumerate() {
            let Ok(offset) = u16::try_from(i) else { return };
            let pos = Position::new(x.saturating_add(offset), y);
            if !self.clip.contains(pos) {
                continue;
            }
            if let Some(cell) = self.buf.cell_mut(pos) {
                cell.set_char(ch).set_style(style);
            }
        }
    }

    fn restyle(&mut self, rect: Rect, bg: Color) {
        let rect = rect.intersection(self.clip);
        for y in rect.top()..rect.bottom() {
            for x in rect.left()..rect.right() {
                if let Some(cell) = self.buf.cell_mut(Position::new(x, y)) {
                    cell.set_bg(bg);
                }
            }
        }
    }

    fn region(&mut self, rect: Rect, spot: Spot, highlightable: bool) {
        self.regions.push(Region {
            rect,
            spot,
            highlightable,
        });
    }

    fn column_x(&self, area: Rect, column: usize) -> u16 {
        let column = u16::try_from(column).unwrap_or(0);
        area.x + 1 + column * (self.geo.w + self.geo.gap)
    }

    /// A horizontal border line of width `w` with `label` at the left
    /// (`left = true`) or right end.
    fn border_line(
        &self,
        left_corner: char,
        right_corner: char,
        label: &str,
        left: bool,
    ) -> String {
        let f = self.frame();
        let inner = usize::from(self.geo.w) - 2;
        let fill = inner.saturating_sub(label.chars().count());
        let mut s = String::new();
        s.push(left_corner);
        if left {
            s.push_str(label);
            s.extend(std::iter::repeat_n(f.h, fill));
        } else {
            s.extend(std::iter::repeat_n(f.h, fill));
            s.push_str(label);
        }
        s.push(right_corner);
        s
    }

    /// Draws the first `rows` rows of a face-up card.
    fn card_face(&mut self, x: u16, y: u16, card: Card, rows: u16) {
        let label = self.label(card);
        let text_style = suit_style(card.suit);
        if self.size == CardSize::Compact {
            self.put(x, y, &format!("[{label:>3}]"), face_style());
            self.put(x + 1, y, &format!("{label:>3}"), text_style);
            return;
        }
        let f = self.frame();
        let (w, h) = (self.geo.w, self.geo.h);
        let label_len = u16::try_from(label.chars().count()).unwrap_or(0);
        for row in 0..rows.min(h) {
            let yy = y + row;
            if row == 0 {
                let line = self.border_line(f.tl, f.tr, &label, true);
                self.put(x, yy, &line, face_style());
                self.put(x + 1, yy, &label, text_style);
            } else if row == h - 1 {
                let line = self.border_line(f.bl, f.br, &label, false);
                self.put(x, yy, &line, face_style());
                self.put(x + w - 1 - label_len, yy, &label, text_style);
            } else {
                let mut line = String::new();
                line.push(f.v);
                line.extend(std::iter::repeat_n(' ', usize::from(w) - 2));
                line.push(f.v);
                self.put(x, yy, &line, face_style());
                if row == h / 2 {
                    let suit = self.suit_char(card.suit).to_string();
                    self.put(x + w / 2, yy, &suit, text_style);
                }
            }
        }
    }

    /// Draws the first `rows` rows of a face-down card, optionally with a
    /// label (used for the stock count) on its bottom edge.
    fn card_back(&mut self, x: u16, y: u16, rows: u16, label: Option<&str>) {
        let f = self.frame();
        if self.size == CardSize::Compact {
            let inner = match label {
                Some(label) => format!("{label:>3}"),
                None => std::iter::repeat_n(f.back, 3).collect(),
            };
            self.put(x, y, &format!("[{inner}]"), back_style());
            return;
        }
        let (w, h) = (self.geo.w, self.geo.h);
        for row in 0..rows.min(h) {
            let line = if row == 0 {
                self.border_line(f.tl, f.tr, "", true)
            } else if row == h - 1 {
                self.border_line(f.bl, f.br, label.unwrap_or(""), false)
            } else {
                let mut line = String::new();
                line.push(f.v);
                line.extend(std::iter::repeat_n(f.back, usize::from(w) - 2));
                line.push(f.v);
                line
            };
            self.put(x, y + row, &line, back_style());
        }
    }

    /// Draws an empty pile outline with an optional centered marker.
    fn empty_slot(&mut self, x: u16, y: u16, marker: &str, marker_style: Style) {
        let f = self.frame();
        let (w, h) = (self.geo.w, self.geo.h);
        if self.size == CardSize::Compact {
            self.put(x, y, "[   ]", slot_style());
            self.put(x + 2, y, marker, marker_style);
            return;
        }
        for row in 0..h {
            let line = if row == 0 {
                self.border_line(f.tl, f.tr, "", true)
            } else if row == h - 1 {
                self.border_line(f.bl, f.br, "", true)
            } else {
                let mut line = String::new();
                line.push(f.v);
                line.extend(std::iter::repeat_n(' ', usize::from(w) - 2));
                line.push(f.v);
                line
            };
            self.put(x, y + row, &line, slot_style());
        }
        self.put(x + w / 2, y + h / 2, marker, marker_style);
    }

    fn board(&mut self, state: &GameState, area: Rect, waste_fan: usize) {
        let geo = self.geo;
        let card_rect = |x: u16, y: u16, rows: u16| Rect::new(x, y, geo.w, rows);

        // Stock.
        let (x, y) = (self.column_x(area, 0), area.y);
        let spot = Spot::pile(PileId::Stock);
        if state.stock().is_empty() {
            let (marker, style) = if state.waste().is_empty() {
                (" ", slot_style())
            } else if self.ascii {
                ("O", slot_style().fg(Color::Green))
            } else {
                ("↺", slot_style().fg(Color::Green))
            };
            self.empty_slot(x, y, marker, style);
        } else {
            let count = state.stock().len().to_string();
            self.card_back(x, y, geo.h, Some(&count));
        }
        self.region(card_rect(x, y, geo.h), spot, true);

        // Waste, fanned to the right.
        let x = self.column_x(area, 1);
        let spot = Spot::pile(PileId::Waste);
        let waste = state.waste();
        if waste.is_empty() {
            self.empty_slot(x, y, " ", slot_style());
            self.region(card_rect(x, y, geo.h), spot, true);
        } else {
            let shown = &waste[waste.len() - waste_fan.clamp(1, waste.len())..];
            let fan_width = geo.w + geo.fan * (u16::try_from(shown.len()).unwrap_or(1) - 1);
            self.region(Rect::new(x, y, fan_width, geo.h), spot, false);
            let mut cx = x;
            for &card in shown {
                self.card_face(cx, y, card, geo.h);
                cx += geo.fan;
            }
            self.region(card_rect(cx - geo.fan, y, geo.h), spot, true);
        }

        // Foundations, in columns 4–7.
        for suit in Suit::ALL {
            let x = self.column_x(area, 3 + suit.index());
            match state.foundations().top(suit) {
                Some(card) => self.card_face(x, y, card, geo.h),
                None => {
                    let marker = self.suit_char(suit).to_string();
                    let style = suit_style(suit)
                        .bg(Color::Reset)
                        .remove_modifier(Modifier::BOLD);
                    self.empty_slot(x, y, &marker, style);
                }
            }
            self.region(
                card_rect(x, y, geo.h),
                Spot::pile(PileId::Foundation(suit)),
                true,
            );
        }

        // Column numbers.
        let label_y = area.y + geo.h;
        for i in 0..TABLEAU_COLUMNS {
            let x = self.column_x(area, i) + geo.w / 2;
            self.put(
                x,
                label_y,
                &(i + 1).to_string(),
                Style::new().fg(Color::DarkGray),
            );
        }

        // Tableau.
        let top_y = label_y + 1;
        for (i, column) in state.tableau().iter().enumerate() {
            let x = self.column_x(area, i);
            let pile = PileId::Tableau(i);
            if column.is_empty() {
                self.empty_slot(x, top_y, " ", slot_style());
                self.region(card_rect(x, top_y, geo.h), Spot::pile(pile), true);
                continue;
            }
            let mut y = top_y;
            let top_depth = column.face_up().len() - 1;
            for _ in column.face_down() {
                self.card_back(x, y, 1, None);
                self.region(
                    card_rect(x, y, 1),
                    Spot {
                        pile,
                        depth: top_depth,
                    },
                    false,
                );
                y += 1;
            }
            for (depth, &card) in column.face_up().iter().enumerate() {
                let rows = if depth == top_depth { geo.h } else { 1 };
                self.card_face(x, y, card, rows);
                self.region(card_rect(x, y, rows), Spot { pile, depth }, true);
                y += 1;
            }
        }
    }

    /// Restyles every highlightable region of `pile` whose depth satisfies
    /// `wanted`.
    fn highlight_where(&mut self, pile: PileId, bg: Color, wanted: impl Fn(usize) -> bool) {
        let rects: Vec<Rect> = self
            .regions
            .iter()
            .filter(|r| r.highlightable && r.spot.pile == pile && wanted(r.spot.depth))
            .map(|r| r.rect)
            .collect();
        for rect in rects {
            self.restyle(rect, bg);
        }
    }

    fn highlight(&mut self, state: &GameState, highlights: Highlights) {
        let face_up_len = |pile: PileId| match pile {
            PileId::Tableau(i) => state.column(i).map_or(0, |c| c.face_up().len()),
            _ => 1,
        };
        let top_depth = |pile: PileId| face_up_len(pile).saturating_sub(1);

        if let Some(pile) = highlights.source {
            let top = top_depth(pile);
            self.highlight_where(pile, SOURCE_BG, |d| d == top);
        }
        if let Some((pile, count)) = highlights.moved {
            let first = face_up_len(pile).saturating_sub(count);
            let top = top_depth(pile);
            match pile {
                PileId::Tableau(_) => self.highlight_where(pile, MOVED_BG, |d| d >= first),
                _ => self.highlight_where(pile, MOVED_BG, |d| d == top),
            }
        }
        if let Some(spot) = highlights.selection {
            self.highlight_where(spot.pile, SELECTION_BG, |d| d >= spot.depth);
        }
        if let Some(spot) = highlights.cursor {
            let depth = spot.depth.min(top_depth(spot.pile));
            self.highlight_where(spot.pile, CURSOR_BG, |d| d == depth);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(state: &GameState, size: CardSize, ascii: bool) -> (Buffer, BoardLayout) {
        let (w, h) = required_size(state, size);
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        let layout = Board {
            state,
            options: BoardOptions {
                ascii,
                size,
                waste_fan: 3,
            },
            highlights: Highlights::default(),
        }
        .render(area, &mut buf);
        (buf, layout)
    }

    fn row_text(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect()
    }

    #[test]
    fn renders_new_game_at_both_sizes() {
        let state = GameState::new_game(1);
        for size in [CardSize::Full, CardSize::Compact] {
            for ascii in [false, true] {
                let (buf, _) = render(&state, size, ascii);
                let text: String = (0..buf.area.height)
                    .map(|y| row_text(&buf, y) + "\n")
                    .collect();
                // Every tableau top card's rank appears.
                for column in state.tableau() {
                    let top = column.top().unwrap();
                    assert!(
                        text.contains(top.rank.label()),
                        "{size:?}: missing {top}\n{text}"
                    );
                }
                assert!(text.contains("24"), "stock count shown\n{text}");
            }
        }
    }

    #[test]
    fn full_size_card_shape() {
        let state = GameState::new_game(1);
        let (buf, _) = render(&state, CardSize::Full, true);
        // Column 1 has a single face-up card at the top of the tableau.
        let top_y = CardSize::Full.geometry().h + 1;
        let card = state.tableau()[0].top().unwrap();
        let label = format!("{}{}", card.rank.label(), card.suit.letter());
        let first_line = row_text(&buf, top_y);
        assert!(
            first_line[1..].starts_with(&format!("+{label}")),
            "{first_line}"
        );
    }

    #[test]
    fn hit_testing_finds_topmost_card() {
        let state = GameState::new_game(3);
        let (_, layout) = render(&state, CardSize::Full, false);
        let top_y = CardSize::Full.geometry().h + 1;
        // Column 7: six face-down rows, then the face-up card.
        let x = 1 + 6 * 9 + 2;
        assert_eq!(
            layout.hit(x, top_y).map(|s| s.pile),
            Some(PileId::Tableau(6))
        );
        assert_eq!(
            layout.hit(x, top_y + 6),
            Some(Spot {
                pile: PileId::Tableau(6),
                depth: 0
            })
        );
        assert_eq!(layout.hit(2, 1), Some(Spot::pile(PileId::Stock)));
        assert_eq!(layout.hit(0, 0), None);
    }

    #[test]
    fn required_size_grows_with_columns() {
        let state = GameState::new_game(1);
        let (w, h) = required_size(&state, CardSize::Full);
        assert_eq!(w, 2 + 7 * 7 + 6 * 2);
        // Top row (5) + labels (1) + column 7 (6 face-down rows + a full card).
        assert_eq!(h, 5 + 1 + 6 + 5);
        let (_, h) = required_size(&state, CardSize::Compact);
        assert_eq!(h, 1 + 1 + 7);
    }
}
