//! Interactive play: pick up cards, place them, undo, and record the game.

use std::path::PathBuf;

use ratatui::Frame;
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use solitaire_core::{
    GameRecord, GameState, Move, MoveError, PileId, ReplayError, Rules, Suit, TABLEAU_COLUMNS,
};

use crate::app::{Settings, Transition, random_seed};
use crate::board::{Board, BoardLayout, BoardOptions, Highlights, Spot, required_size};
use crate::ui::{self, Message, Prompt, PromptOutcome};

/// Popups that capture input.
#[derive(Debug)]
enum Overlay {
    None,
    Help,
    SavePrompt(Prompt),
}

/// An action waiting for the user to press its key a second time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Confirm {
    Quit,
    NewGame,
}

/// The play screen.
#[derive(Debug)]
pub struct PlayScreen {
    settings: Settings,
    /// Rules, starting position and the moves of the current line of play.
    record: GameRecord,
    /// `states[i]` is the position after `i` moves; never empty.
    states: Vec<GameState>,
    /// Undone moves, most recently undone last.
    redo: Vec<Move>,
    cursor: Spot,
    selection: Option<Spot>,
    message: Option<Message>,
    /// Where `s` saves to.
    save_path: Option<PathBuf>,
    /// Save after every move.
    autosave: bool,
    /// Moves have been made since the last save.
    dirty: bool,
    overlay: Overlay,
    confirm: Option<Confirm>,
    layout: BoardLayout,
}

const HELP: &[(&str, &str)] = &[
    ("", "Moving around"),
    (
        "←↑↓→ / hjkl",
        "move the cursor (↑↓ also pick depth in a column)",
    ),
    ("1-7 / w", "jump to a tableau column / the waste"),
    ("", "Playing"),
    (
        "Enter / Space",
        "pick up the card(s) at the cursor, or place them",
    ),
    ("", "same card again: send it wherever it fits"),
    ("Esc", "drop the picked-up cards"),
    ("d / Tab", "draw from the stock (or recycle the waste)"),
    ("f", "send the card at the cursor to its foundation"),
    ("a", "send every card that fits to the foundations"),
    ("u / Ctrl+Z", "undo"),
    ("r / Ctrl+Y", "redo"),
    ("mouse", "click a card to pick it up, click again to place"),
    ("", "Game"),
    ("s / S", "save the recording / save as"),
    ("n", "new game"),
    ("z", "cycle card size (auto, full, compact)"),
    ("q", "quit"),
];

impl PlayScreen {
    /// A play screen continuing `record` from its final position.
    ///
    /// Fails if the record contains an illegal move.
    pub fn new(
        settings: Settings,
        record: GameRecord,
        save_path: Option<PathBuf>,
        autosave: bool,
    ) -> Result<PlayScreen, ReplayError> {
        let replay = record.replay();
        if let Some(error) = replay.error {
            return Err(error);
        }
        let mut screen = PlayScreen {
            settings,
            record,
            states: replay.states,
            redo: Vec::new(),
            cursor: Spot::pile(PileId::Stock),
            selection: None,
            message: Message::info("Press ? for help."),
            save_path,
            autosave,
            dirty: false,
            overlay: Overlay::None,
            confirm: None,
            layout: BoardLayout::default(),
        };
        screen.cursor = screen.top_of(PileId::Tableau(0));
        Ok(screen)
    }

    /// A play screen for a freshly dealt game.
    pub fn new_game(settings: Settings, rules: Rules, seed: u64) -> PlayScreen {
        PlayScreen::new(settings, GameRecord::new_game(rules, seed), None, false)
            .expect("a new game has no moves to fail")
    }

    /// Replaces the status message.
    pub fn set_message(&mut self, message: Option<Message>) {
        self.message = message;
    }

    fn state(&self) -> &GameState {
        self.states.last().expect("states is never empty")
    }

    fn rules(&self) -> Rules {
        self.record.rules
    }

    /// A spot on `pile`'s top card (or the pile itself if it is not a column).
    fn top_of(&self, pile: PileId) -> Spot {
        let depth = match pile {
            PileId::Tableau(i) => self.state().tableau()[i].face_up().len().saturating_sub(1),
            _ => 0,
        };
        Spot { pile, depth }
    }

    /// Clamps the cursor to a valid card after the board changes.
    fn fix_cursor(&mut self) {
        if let PileId::Tableau(_) = self.cursor.pile {
            let top = self.top_of(self.cursor.pile).depth;
            self.cursor.depth = self.cursor.depth.min(top);
        }
    }

    // ---- moves -------------------------------------------------------------

    /// Plays a move, recording it. Clears the redo history unless `redoing`.
    fn play(&mut self, mv: Move, redoing: bool) -> Result<(), MoveError> {
        let next = self.state().after(mv, &self.rules())?;
        self.states.push(next);
        self.record.moves.push(mv);
        if !redoing {
            self.redo.clear();
        }
        self.dirty = true;
        self.selection = None;
        self.fix_cursor();
        self.message = None;
        if self.autosave {
            self.save_to_current();
        }
        if self.state().is_won() {
            let n = self.record.moves.len();
            self.message = Message::good(format!(
                "You won in {n} moves! Press s to save the game or n for a new one."
            ));
        }
        Ok(())
    }

    fn play_or_report(&mut self, mv: Move) -> bool {
        match self.play(mv, false) {
            Ok(()) => true,
            Err(e) => {
                self.message = Message::bad(capitalize(&e.to_string()));
                false
            }
        }
    }

    fn undo(&mut self) {
        let Some(mv) = self.record.moves.pop() else {
            self.message = Message::info("Nothing to undo.");
            return;
        };
        self.states.pop();
        self.redo.push(mv);
        self.dirty = true;
        self.selection = None;
        self.fix_cursor();
        self.message = Message::info(format!("Undid {mv}."));
        if self.autosave {
            self.save_to_current();
        }
    }

    fn redo(&mut self) {
        let Some(mv) = self.redo.pop() else {
            self.message = Message::info("Nothing to redo.");
            return;
        };
        if let Err(e) = self.play(mv, true) {
            // Cannot happen: redo replays a move from the same position.
            self.message = Message::bad(format!("Cannot redo {mv}: {e}"));
            self.redo.clear();
        } else if self.message.is_none() {
            self.message = Message::info(format!("Redid {mv}."));
        }
    }

    fn stock_action(&mut self) {
        self.selection = None;
        let mv = if self.state().stock().is_empty() {
            Move::Recycle
        } else {
            Move::Draw
        };
        self.play_or_report(mv);
    }

    /// The move that takes the cards at `from` to `to`, if such a move exists.
    fn move_between(&self, from: Spot, to: PileId) -> Option<Move> {
        let state = self.state();
        Some(match (from.pile, to) {
            (PileId::Waste, PileId::Foundation(_)) => Move::WasteToFoundation,
            (PileId::Waste, PileId::Tableau(t)) => Move::WasteToTableau(t),
            (PileId::Tableau(f), PileId::Foundation(_)) => {
                let len = state.tableau()[f].face_up().len();
                if from.depth + 1 != len {
                    return None;
                }
                Move::TableauToFoundation(f)
            }
            (PileId::Tableau(f), PileId::Tableau(t)) => {
                let len = state.tableau()[f].face_up().len();
                Move::TableauToTableau {
                    from: f,
                    to: t,
                    count: len.saturating_sub(from.depth),
                }
            }
            (PileId::Foundation(suit), PileId::Tableau(t)) => {
                Move::FoundationToTableau { suit, to: t }
            }
            _ => return None,
        })
    }

    /// Tries to move the cards at `from` to `to`, reporting failures.
    fn move_to(&mut self, from: Spot, to: PileId) {
        match self.move_between(from, to) {
            Some(mv) => {
                if self.play_or_report(mv) {
                    self.cursor = self.top_of(to);
                }
            }
            None => {
                let what = match (from.pile, to) {
                    (PileId::Tableau(_), PileId::Foundation(_)) => {
                        "Only the top card of a column can go to a foundation."
                    }
                    (_, PileId::Stock | PileId::Waste) => {
                        "Cards cannot be placed on the stock or waste."
                    }
                    (PileId::Foundation(_), PileId::Foundation(_)) => {
                        "Cards cannot move between foundations."
                    }
                    _ => "That move is not possible.",
                };
                self.message = Message::bad(what);
            }
        }
        self.selection = None;
    }

    /// Sends the cards at `spot` to the best legal destination: their
    /// foundation if possible, otherwise the first column that takes them.
    fn smart_move(&mut self, spot: Spot) {
        let rules = self.rules();
        let state = self.state();
        let mut targets = Vec::new();
        if let PileId::Waste | PileId::Tableau(_) = spot.pile {
            targets.push(PileId::Foundation(Suit::Spades));
        }
        // Prefer building on cards over filling empty columns.
        let (filled, empty): (Vec<usize>, Vec<usize>) =
            (0..TABLEAU_COLUMNS).partition(|&i| !state.tableau()[i].is_empty());
        targets.extend(filled.into_iter().chain(empty).map(PileId::Tableau));
        // Moving a whole column into an empty column changes nothing useful.
        let whole_column = match spot.pile {
            PileId::Tableau(i) => spot.depth == 0 && state.tableau()[i].face_down().is_empty(),
            _ => false,
        };
        let found = targets
            .into_iter()
            .filter(|&to| to != spot.pile)
            .filter(|&to| {
                let to_empty = matches!(to, PileId::Tableau(t) if state.tableau()[t].is_empty());
                !(whole_column && to_empty)
            })
            .filter_map(|to| self.move_between(spot, to).map(|mv| (to, mv)))
            .find(|&(_, mv)| state.check(mv, &rules).is_ok());
        self.selection = None;
        match found {
            Some((to, mv)) => {
                self.play_or_report(mv);
                if let PileId::Tableau(_) = to {
                    self.cursor = self.top_of(to);
                }
                self.fix_cursor();
            }
            None => self.message = Message::bad("Those cards have nowhere to go."),
        }
    }

    fn send_to_foundation(&mut self, spot: Spot) {
        let spot = match spot.pile {
            PileId::Tableau(_) => self.top_of(spot.pile),
            _ => spot,
        };
        let mv = match spot.pile {
            PileId::Waste => Move::WasteToFoundation,
            PileId::Tableau(i) => Move::TableauToFoundation(i),
            _ => {
                self.message = Message::bad("Move the cursor to the waste or a column first.");
                return;
            }
        };
        self.selection = None;
        self.play_or_report(mv);
    }

    /// Repeatedly sends any card that fits to the foundations.
    fn auto_foundation(&mut self) {
        let rules = self.rules();
        let mut count = 0;
        loop {
            let state = self.state();
            let candidates = std::iter::once(Move::WasteToFoundation)
                .chain((0..TABLEAU_COLUMNS).map(Move::TableauToFoundation));
            let Some(mv) = candidates
                .into_iter()
                .find(|&mv| state.check(mv, &rules).is_ok())
            else {
                break;
            };
            self.play(mv, false).expect("checked legal");
            count += 1;
        }
        if count == 0 {
            self.message = Message::info("No cards can go to the foundations.");
        } else if !self.state().is_won() {
            let s = if count == 1 { "" } else { "s" };
            self.message = Message::good(format!("Moved {count} card{s} to the foundations."));
        }
    }

    /// Enter / Space / click at the cursor.
    fn activate(&mut self) {
        let cursor = self.cursor;
        if cursor.pile == PileId::Stock {
            self.stock_action();
            return;
        }
        match self.selection {
            None => {
                if self.has_card_at(cursor) {
                    self.selection = Some(cursor);
                    self.message = None;
                } else {
                    self.message = Message::info("There is no card there to pick up.");
                }
            }
            Some(sel) if sel == cursor => self.smart_move(sel),
            Some(sel) if sel.pile == cursor.pile => {
                // A different card in the same column: pick that one instead.
                self.selection = Some(cursor);
            }
            Some(sel) => self.move_to(sel, cursor.pile),
        }
    }

    fn has_card_at(&self, spot: Spot) -> bool {
        let state = self.state();
        match spot.pile {
            PileId::Stock => !state.stock().is_empty(),
            PileId::Waste => !state.waste().is_empty(),
            PileId::Foundation(suit) => state.foundations().height(suit) > 0,
            PileId::Tableau(i) => spot.depth < state.tableau()[i].face_up().len(),
        }
    }

    // ---- cursor ------------------------------------------------------------

    const TOP_ROW: [PileId; 6] = [
        PileId::Stock,
        PileId::Waste,
        PileId::Foundation(Suit::Spades),
        PileId::Foundation(Suit::Hearts),
        PileId::Foundation(Suit::Clubs),
        PileId::Foundation(Suit::Diamonds),
    ];

    /// The board grid column a pile sits in.
    fn grid_column(pile: PileId) -> usize {
        match pile {
            PileId::Stock => 0,
            PileId::Waste => 1,
            PileId::Foundation(suit) => 3 + suit.index(),
            PileId::Tableau(i) => i,
        }
    }

    fn top_row_pile(grid_column: usize) -> PileId {
        match grid_column {
            0 => PileId::Stock,
            1 | 2 => PileId::Waste,
            c => PileId::Foundation(Suit::ALL[(c - 3).min(3)]),
        }
    }

    fn move_cursor(&mut self, dx: isize, dy: isize) {
        let cursor = self.cursor;
        self.cursor = match cursor.pile {
            PileId::Tableau(i) => {
                if dx != 0 {
                    let col = i.saturating_add_signed(dx).min(TABLEAU_COLUMNS - 1);
                    self.top_of(PileId::Tableau(col))
                } else if dy < 0 {
                    if cursor.depth > 0 {
                        Spot {
                            depth: cursor.depth - 1,
                            ..cursor
                        }
                    } else {
                        Spot::pile(Self::top_row_pile(i))
                    }
                } else {
                    let top = self.top_of(cursor.pile).depth;
                    Spot {
                        depth: (cursor.depth + 1).min(top),
                        ..cursor
                    }
                }
            }
            pile => {
                if dx != 0 {
                    let pos = Self::TOP_ROW.iter().position(|&p| p == pile).unwrap_or(0);
                    let pos = pos.saturating_add_signed(dx).min(Self::TOP_ROW.len() - 1);
                    Spot::pile(Self::TOP_ROW[pos])
                } else if dy > 0 {
                    self.top_of(PileId::Tableau(Self::grid_column(pile)))
                } else {
                    cursor
                }
            }
        };
    }

    // ---- saving ------------------------------------------------------------

    fn default_save_name(&self) -> String {
        match self.record.seed {
            Some(seed) => format!("solitaire-{seed}.json"),
            None => "solitaire-game.json".to_owned(),
        }
    }

    fn save_to(&mut self, path: PathBuf) {
        match self.record.save(&path) {
            Ok(()) => {
                self.dirty = false;
                self.message = Message::good(format!("Saved to {}.", path.display()));
                self.save_path = Some(path);
            }
            Err(e) => self.message = Message::bad(capitalize(&e.to_string())),
        }
    }

    fn save_to_current(&mut self) {
        if let Some(path) = self.save_path.clone() {
            let message = self.message.take();
            self.save_to(path);
            // Keep autosave quiet unless it failed.
            if self.dirty {
                return;
            }
            self.message = message;
        }
    }

    fn prompt_save(&mut self) {
        let initial = self
            .save_path
            .as_ref()
            .map_or_else(|| self.default_save_name(), |p| p.display().to_string());
        self.overlay = Overlay::SavePrompt(Prompt::new("Save game to", initial));
    }

    // ---- events ------------------------------------------------------------

    /// Handles a terminal event.
    pub fn handle_event(&mut self, event: &Event) -> Transition {
        match event {
            Event::Key(key) => self.handle_key(*key),
            Event::Mouse(mouse) => {
                self.handle_mouse(*mouse);
                Transition::Stay
            }
            _ => Transition::Stay,
        }
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) {
        if !matches!(self.overlay, Overlay::None) {
            return;
        }
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(spot) = self.layout.hit(mouse.column, mouse.row) {
                    self.cursor = spot;
                    self.activate();
                }
            }
            MouseEventKind::Down(MouseButton::Right) => self.selection = None,
            _ => {}
        }
    }

    fn handle_key(&mut self, key: KeyEvent) -> Transition {
        match &mut self.overlay {
            Overlay::None => {}
            Overlay::Help => {
                self.overlay = Overlay::None;
                return Transition::Stay;
            }
            Overlay::SavePrompt(prompt) => {
                match prompt.handle_key(key) {
                    PromptOutcome::Editing => {}
                    PromptOutcome::Cancelled => self.overlay = Overlay::None,
                    PromptOutcome::Submitted(path) => {
                        self.overlay = Overlay::None;
                        if path.is_empty() {
                            self.message = Message::bad("No file name given; not saved.");
                        } else {
                            self.save_to(PathBuf::from(path));
                        }
                    }
                }
                return Transition::Stay;
            }
        }

        let confirm = self.confirm.take();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c') if ctrl => return Transition::Quit,
            KeyCode::Char('q') => {
                if !self.dirty || confirm == Some(Confirm::Quit) {
                    return Transition::Quit;
                }
                self.confirm = Some(Confirm::Quit);
                self.message = Message::bad(
                    "The game has unsaved moves. Press q again to quit anyway, s to save.",
                );
            }
            KeyCode::Char('n') => {
                if !self.dirty || confirm == Some(Confirm::NewGame) {
                    let mut next = PlayScreen::new_game(self.settings, self.rules(), random_seed());
                    next.message = Message::info("New game dealt.");
                    return Transition::Play(Box::new(next));
                }
                self.confirm = Some(Confirm::NewGame);
                self.message = Message::bad(
                    "The game has unsaved moves. Press n again to deal a new game anyway.",
                );
            }
            KeyCode::Char('?') | KeyCode::F(1) => self.overlay = Overlay::Help,
            KeyCode::Left | KeyCode::Char('h') => self.move_cursor(-1, 0),
            KeyCode::Right | KeyCode::Char('l') => self.move_cursor(1, 0),
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(0, -1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(0, 1),
            KeyCode::Char(c @ '1'..='7') => {
                let col = usize::from(c as u8 - b'1');
                self.cursor = self.top_of(PileId::Tableau(col));
            }
            KeyCode::Char('w') => self.cursor = Spot::pile(PileId::Waste),
            KeyCode::Enter | KeyCode::Char(' ') => self.activate(),
            KeyCode::Esc => {
                self.selection = None;
                self.message = None;
            }
            KeyCode::Char('d') | KeyCode::Tab => self.stock_action(),
            KeyCode::Char('f') => self.send_to_foundation(self.selection.unwrap_or(self.cursor)),
            KeyCode::Char('a') => self.auto_foundation(),
            KeyCode::Char('z') if ctrl => self.undo(),
            KeyCode::Char('y') if ctrl => self.redo(),
            KeyCode::Char('u') | KeyCode::Backspace => self.undo(),
            KeyCode::Char('r') => self.redo(),
            KeyCode::Char('s') => match &self.save_path {
                Some(path) => self.save_to(path.clone()),
                None => self.prompt_save(),
            },
            KeyCode::Char('S') => self.prompt_save(),
            KeyCode::Char('z') => {
                self.settings.size = self.settings.size.next();
                self.message = Message::info(format!("Card size: {}.", self.settings.size.label()));
            }
            _ => {}
        }
        Transition::Stay
    }

    // ---- drawing -----------------------------------------------------------

    /// Draws the screen.
    pub fn render(&mut self, frame: &mut Frame) {
        let [board_area, status_area] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(2)]).areas(frame.area());
        let state = self.state();
        let size = self.settings.size.resolve(state, board_area);
        let (width, _) = required_size(state, size);
        let board_area = center_horizontally(board_area, width);
        let board = Board {
            state,
            options: BoardOptions {
                ascii: self.settings.ascii,
                size,
                waste_fan: self.rules().draw.count(),
            },
            highlights: Highlights {
                cursor: Some(self.cursor),
                selection: self.selection,
                ..Highlights::default()
            },
        };
        self.layout = board.render(board_area, frame.buffer_mut());
        self.render_status(frame, status_area);

        match &self.overlay {
            Overlay::None => {}
            Overlay::Help => ui::render_help(frame, frame.area(), "Play: keys", HELP),
            Overlay::SavePrompt(prompt) => prompt.render(frame, frame.area()),
        }
    }

    fn render_status(&self, frame: &mut Frame, area: Rect) {
        let state = self.state();
        let mut info = vec![
            Span::styled(" PLAY ", Style::new().fg(Color::Black).bg(Color::Green)),
            Span::raw(" "),
        ];
        let mut fields = Vec::new();
        if let Some(seed) = self.record.seed {
            fields.push(format!("Seed {seed}"));
        }
        fields.push(format!("Draw {}", self.rules().draw.count()));
        fields.push(format!("Moves {}", self.record.moves.len()));
        fields.push(format!("Foundations {}/52", state.foundations().total()));
        if let Some(path) = &self.save_path {
            let auto = if self.autosave { " (autosave)" } else { "" };
            fields.push(format!("{}{auto}", path.display()));
        }
        info.push(Span::raw(fields.join(" · ")));
        if self.dirty {
            info.push(Span::styled(
                " [unsaved]",
                Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD),
            ));
        }
        let second = match &self.message {
            Some(message) => message.line(),
            None if self.selection.is_some() => ui::hints(&[
                ("arrows", "choose destination"),
                ("Enter", "place"),
                ("Enter on same card", "auto-place"),
                ("Esc", "cancel"),
            ]),
            None => ui::hints(&[
                ("arrows", "move"),
                ("Enter", "pick up"),
                ("d", "draw"),
                ("u", "undo"),
                ("s", "save"),
                ("?", "help"),
                ("q", "quit"),
            ]),
        };
        frame.render_widget(Paragraph::new(vec![Line::from(info), second]), area);
    }
}

/// A `width`-wide slice of `area`, centered horizontally (or `area` itself if
/// it is narrower).
pub fn center_horizontally(area: Rect, width: u16) -> Rect {
    if area.width <= width {
        return area;
    }
    let x = area.x + (area.width - width) / 2;
    Rect { x, width, ..area }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::SizePref;
    use ratatui::crossterm::event::{KeyEventKind, KeyEventState};

    fn settings() -> Settings {
        Settings {
            ascii: false,
            size: SizePref::Auto,
        }
    }

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        })
    }

    #[test]
    fn draw_undo_redo() {
        let mut screen = PlayScreen::new_game(settings(), Rules::default(), 1);
        let start = screen.state().clone();
        screen.handle_event(&key(KeyCode::Char('d')));
        assert_eq!(screen.record.moves, vec![Move::Draw]);
        assert!(screen.dirty);
        screen.handle_event(&key(KeyCode::Char('u')));
        assert_eq!(screen.state(), &start);
        assert!(screen.record.moves.is_empty());
        screen.handle_event(&key(KeyCode::Char('r')));
        assert_eq!(screen.record.moves, vec![Move::Draw]);
    }

    #[test]
    fn every_legal_move_is_reachable_with_pick_and_place() {
        // For a handful of deals, perform each legal non-stock move through the
        // selection interface and check the result matches applying it.
        for seed in 0..20 {
            let base = PlayScreen::new_game(settings(), Rules::default(), seed);
            let rules = base.rules();
            for mv in base.state().legal_moves(&rules) {
                let (from, to) = match mv {
                    Move::Draw | Move::Recycle => continue,
                    Move::WasteToFoundation | Move::WasteToTableau(_) => (
                        Spot::pile(PileId::Waste),
                        base.state().destination(mv).unwrap(),
                    ),
                    Move::TableauToFoundation(f) => (
                        base.top_of(PileId::Tableau(f)),
                        base.state().destination(mv).unwrap(),
                    ),
                    Move::TableauToTableau { from, to, count } => {
                        let len = base.state().tableau()[from].face_up().len();
                        (
                            Spot {
                                pile: PileId::Tableau(from),
                                depth: len - count,
                            },
                            PileId::Tableau(to),
                        )
                    }
                    Move::FoundationToTableau { suit, to } => {
                        (Spot::pile(PileId::Foundation(suit)), PileId::Tableau(to))
                    }
                };
                assert_eq!(base.move_between(from, to), Some(mv));
            }
        }
    }

    #[test]
    fn selecting_and_placing_plays_a_move() {
        // Find a deal with a tableau-to-tableau move available at the start.
        for seed in 0..200 {
            let mut screen = PlayScreen::new_game(settings(), Rules::default(), seed);
            let rules = screen.rules();
            let Some(Move::TableauToTableau { from, to, count }) = screen
                .state()
                .legal_moves(&rules)
                .into_iter()
                .find(|m| matches!(m, Move::TableauToTableau { .. }))
            else {
                continue;
            };
            assert_eq!(count, 1);
            screen.handle_event(&key(KeyCode::Char(char::from(b'1' + from as u8))));
            screen.handle_event(&key(KeyCode::Enter));
            assert!(screen.selection.is_some());
            screen.handle_event(&key(KeyCode::Char(char::from(b'1' + to as u8))));
            screen.handle_event(&key(KeyCode::Enter));
            assert_eq!(
                screen.record.moves,
                vec![Move::TableauToTableau { from, to, count }]
            );
            assert!(screen.selection.is_none());
            return;
        }
        panic!("no deal with an opening tableau move found");
    }

    #[test]
    fn quitting_with_unsaved_moves_needs_confirmation() {
        let mut screen = PlayScreen::new_game(settings(), Rules::default(), 1);
        assert!(matches!(
            screen.handle_event(&key(KeyCode::Char('q'))),
            Transition::Quit
        ));
        screen.handle_event(&key(KeyCode::Char('d')));
        assert!(matches!(
            screen.handle_event(&key(KeyCode::Char('q'))),
            Transition::Stay
        ));
        assert!(matches!(
            screen.handle_event(&key(KeyCode::Char('q'))),
            Transition::Quit
        ));
    }

    #[test]
    fn recording_is_saved_and_reloads_identically() {
        let dir = std::env::temp_dir().join(format!("solitaire-tui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("recorded.json");

        let mut screen = PlayScreen::new_game(settings(), Rules::default(), 5);
        for _ in 0..4 {
            screen.handle_event(&key(KeyCode::Char('d')));
        }
        screen.handle_event(&key(KeyCode::Char('a')));
        screen.handle_event(&key(KeyCode::Char('S')));
        // Clear the suggested name and type the path.
        screen.handle_event(&Event::Key(KeyEvent::new(
            KeyCode::Char('u'),
            KeyModifiers::CONTROL,
        )));
        for c in path.display().to_string().chars() {
            screen.handle_event(&key(KeyCode::Char(c)));
        }
        screen.handle_event(&key(KeyCode::Enter));
        assert!(
            !screen.dirty,
            "saving clears the unsaved flag: {:?}",
            screen.message
        );

        let loaded = GameRecord::load(&path).unwrap();
        assert_eq!(loaded, screen.record);
        assert_eq!(&loaded.final_state().unwrap(), screen.state());
        assert_eq!(loaded.seed, Some(5));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cursor_navigation_stays_on_board() {
        let mut screen = PlayScreen::new_game(settings(), Rules::default(), 1);
        for code in [KeyCode::Up, KeyCode::Up, KeyCode::Left, KeyCode::Left] {
            screen.handle_event(&key(code));
        }
        assert_eq!(screen.cursor, Spot::pile(PileId::Stock));
        for _ in 0..10 {
            screen.handle_event(&key(KeyCode::Right));
        }
        assert_eq!(
            screen.cursor,
            Spot::pile(PileId::Foundation(Suit::Diamonds))
        );
        screen.handle_event(&key(KeyCode::Down));
        assert_eq!(
            screen.cursor,
            Spot {
                pile: PileId::Tableau(6),
                depth: 0
            }
        );
    }
}
