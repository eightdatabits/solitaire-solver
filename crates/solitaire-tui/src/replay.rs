//! Replaying a recorded game move by move.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ratatui::Frame;
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, List, ListItem, ListState, Paragraph};
use solitaire_core::{GameRecord, GameState, ReplayError};

use crate::app::{Settings, Transition};
use crate::board::{Board, BoardOptions, Highlights, required_size};
use crate::play::{PlayScreen, center_horizontally};
use crate::ui::{self, Message, Prompt, PromptOutcome};

const MIN_DELAY: Duration = Duration::from_millis(50);
const MAX_DELAY: Duration = Duration::from_secs(5);
const MOVE_LIST_WIDTH: u16 = 26;

#[derive(Debug)]
enum Overlay {
    None,
    Help,
    OpenPrompt(Prompt),
}

/// The replay screen.
#[derive(Debug)]
pub struct ReplayScreen {
    settings: Settings,
    record: GameRecord,
    path: Option<PathBuf>,
    /// `states[i]` is the position after `i` moves.
    states: Vec<GameState>,
    /// Set if the record contains an illegal move; replay stops before it.
    error: Option<ReplayError>,
    /// One description per playable move.
    descriptions: Vec<String>,
    /// The state being shown.
    index: usize,
    playing: bool,
    delay: Duration,
    last_step: Instant,
    list_state: ListState,
    list_area: Rect,
    overlay: Overlay,
    message: Option<Message>,
}

const HELP: &[(&str, &str)] = &[
    ("", "Stepping"),
    ("→ / l / n", "next move"),
    ("← / h / p", "previous move"),
    ("PgDn / PgUp", "ten moves forward / back"),
    ("Home / End", "start / end of the game"),
    ("Space", "play / pause"),
    ("+ / -", "faster / slower"),
    ("mouse", "click a move in the list to jump; wheel steps"),
    ("", "Files"),
    ("o", "open another game file"),
    ("R", "reload the current file"),
    ("c", "continue playing from the position shown"),
    ("", "Display"),
    ("z", "cycle card size (auto, full, compact)"),
    ("q / Esc", "quit"),
];

impl ReplayScreen {
    /// A replay of `record`, which was loaded from `path` if given.
    #[must_use]
    pub fn new(settings: Settings, record: GameRecord, path: Option<PathBuf>) -> ReplayScreen {
        let replay = record.replay();
        let descriptions = replay
            .states
            .iter()
            .zip(&record.moves)
            // Only moves that were played; an illegal move is listed separately.
            .take(replay.states.len() - 1)
            .map(|(before, &mv)| ui::describe_move(before, mv, settings.ascii))
            .collect();
        let message = match &replay.error {
            Some(error) => Message::bad(format!("Replay stops early: {error}.")),
            None => Message::info("Press → to step through the game, Space to play, ? for help."),
        };
        ReplayScreen {
            settings,
            record,
            path,
            states: replay.states,
            error: replay.error,
            descriptions,
            index: 0,
            playing: false,
            delay: Duration::from_millis(500),
            last_step: Instant::now(),
            list_state: ListState::default(),
            list_area: Rect::default(),
            overlay: Overlay::None,
            message,
        }
    }

    /// Loads a replay from a file.
    pub fn open(
        settings: Settings,
        path: PathBuf,
    ) -> Result<ReplayScreen, solitaire_core::RecordError> {
        let record = GameRecord::load(&path)?;
        Ok(ReplayScreen::new(settings, record, Some(path)))
    }

    fn last_index(&self) -> usize {
        self.states.len() - 1
    }

    fn go_to(&mut self, index: usize) {
        self.index = index.min(self.last_index());
        self.last_step = Instant::now();
    }

    fn step(&mut self, delta: isize) {
        self.go_to(self.index.saturating_add_signed(delta));
        if self.index == self.last_index() || self.index == 0 {
            self.playing = false;
        }
    }

    /// How long the event loop may wait before [`ReplayScreen::tick`] needs to
    /// run again.
    #[must_use]
    pub fn timeout(&self) -> Option<Duration> {
        self.playing
            .then(|| self.delay.saturating_sub(self.last_step.elapsed()))
    }

    /// Advances autoplay if a step is due.
    pub fn tick(&mut self) {
        if self.playing && self.last_step.elapsed() >= self.delay {
            self.step(1);
        }
    }

    fn reload(&mut self, path: PathBuf) {
        match ReplayScreen::open(self.settings, path.clone()) {
            Ok(mut next) => {
                if next.error.is_none() {
                    next.message = Message::good(format!(
                        "Loaded {} ({} moves).",
                        path.display(),
                        next.record.moves.len()
                    ));
                }
                *self = next;
            }
            Err(e) => self.message = Message::bad(e.to_string()),
        }
    }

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
            MouseEventKind::ScrollDown => self.step(1),
            MouseEventKind::ScrollUp => self.step(-1),
            MouseEventKind::Down(MouseButton::Left) => {
                let inner = self.list_area.inner(ratatui::layout::Margin::new(1, 1));
                if inner.contains(Position::new(mouse.column, mouse.row)) {
                    let row = usize::from(mouse.row - inner.y);
                    self.playing = false;
                    self.go_to(self.list_state.offset() + row);
                }
            }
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
            Overlay::OpenPrompt(prompt) => {
                match prompt.handle_key(key) {
                    PromptOutcome::Editing => {}
                    PromptOutcome::Cancelled => self.overlay = Overlay::None,
                    PromptOutcome::Submitted(path) => {
                        self.overlay = Overlay::None;
                        if !path.is_empty() {
                            self.reload(PathBuf::from(path));
                        }
                    }
                }
                return Transition::Stay;
            }
        }

        // Messages last until the next key press; an illegal-move warning stays.
        if self.error.is_none() {
            self.message = None;
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => return Transition::Quit,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                return Transition::Quit;
            }
            KeyCode::Char('?') | KeyCode::F(1) => self.overlay = Overlay::Help,
            KeyCode::Right | KeyCode::Char('l' | 'n') => self.step(1),
            KeyCode::Left | KeyCode::Char('h' | 'p') => self.step(-1),
            KeyCode::PageDown => self.step(10),
            KeyCode::PageUp => self.step(-10),
            KeyCode::Home | KeyCode::Char('g') => {
                self.playing = false;
                self.go_to(0);
            }
            KeyCode::End | KeyCode::Char('G') => {
                self.playing = false;
                self.go_to(self.last_index());
            }
            KeyCode::Char(' ') => {
                if self.index == self.last_index() {
                    self.go_to(0);
                }
                self.playing = !self.playing && self.last_index() > 0;
                self.last_step = Instant::now();
            }
            KeyCode::Char('+' | '=') => {
                self.delay = (self.delay / 2).max(MIN_DELAY);
                self.message =
                    Message::info(format!("Autoplay: {} ms per move.", self.delay.as_millis()));
            }
            KeyCode::Char('-' | '_') => {
                self.delay = (self.delay * 2).min(MAX_DELAY);
                self.message =
                    Message::info(format!("Autoplay: {} ms per move.", self.delay.as_millis()));
            }
            KeyCode::Char('o') => {
                let initial = self
                    .path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                self.overlay = Overlay::OpenPrompt(Prompt::new("Open game file", initial));
            }
            KeyCode::Char('R') => match self.path.clone() {
                Some(path) => self.reload(path),
                None => self.message = Message::bad("This game was not loaded from a file."),
            },
            KeyCode::Char('c') => {
                let mut record = self.record.clone();
                record.moves.truncate(self.index);
                let mut screen = PlayScreen::new(self.settings, record, None, false)
                    .expect("moves up to the shown state are legal");
                screen.set_message(Message::info(format!(
                    "Continuing from move {}. Press s to save this line of play.",
                    self.index
                )));
                return Transition::Play(Box::new(screen));
            }
            KeyCode::Char('z') => {
                self.settings.size = self.settings.size.next();
                self.message = Message::info(format!("Card size: {}.", self.settings.size.label()));
            }
            _ => {}
        }
        Transition::Stay
    }

    /// Draws the screen.
    pub fn render(&mut self, frame: &mut Frame) {
        let [main, status_area] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(2)]).areas(frame.area());
        let state = &self.states[self.index];
        let full_width = required_size(state, crate::board::CardSize::Full).0;
        let show_list = main.width >= full_width + MOVE_LIST_WIDTH;
        let (board_area, list_area) = if show_list {
            let [board, list] =
                Layout::horizontal([Constraint::Fill(1), Constraint::Length(MOVE_LIST_WIDTH)])
                    .areas(main);
            (board, list)
        } else {
            (main, Rect::default())
        };

        let size = self.settings.size.resolve(state, board_area);
        let board_area = center_horizontally(board_area, required_size(state, size).0);
        let highlights = if self.index > 0 {
            let before = &self.states[self.index - 1];
            let mv = self.record.moves[self.index - 1];
            let draw = self.record.rules.draw.count();
            Highlights {
                source: Some(mv.source()),
                moved: before
                    .destination(mv)
                    .map(|to| (to, ui::cards_moved(before, mv, draw))),
                ..Highlights::default()
            }
        } else {
            Highlights::default()
        };
        Board {
            state,
            options: BoardOptions {
                ascii: self.settings.ascii,
                size,
                waste_fan: self.record.rules.draw.count(),
            },
            highlights,
        }
        .render(board_area, frame.buffer_mut());

        self.list_area = list_area;
        if show_list {
            self.render_move_list(frame, list_area);
        }
        self.render_status(frame, status_area);

        match &self.overlay {
            Overlay::None => {}
            Overlay::Help => ui::render_help(frame, frame.area(), "Replay: keys", HELP),
            Overlay::OpenPrompt(prompt) => prompt.render(frame, frame.area()),
        }
    }

    fn render_move_list(&mut self, frame: &mut Frame, area: Rect) {
        let mut items = vec![ListItem::new("   0. start")];
        items.extend(
            self.descriptions
                .iter()
                .enumerate()
                .map(|(i, text)| ListItem::new(format!("{:>4}. {text}", i + 1))),
        );
        if let Some(error) = &self.error {
            items.push(
                ListItem::new(format!("{:>4}. {} (illegal)", error.index + 1, error.mv))
                    .style(Style::new().fg(Color::Red)),
            );
        }
        let list = List::new(items)
            .block(
                Block::bordered()
                    .border_type(BorderType::Rounded)
                    .title(" Moves ")
                    .border_style(Style::new().fg(Color::DarkGray)),
            )
            .highlight_style(
                Style::new()
                    .bg(Color::Yellow)
                    .fg(Color::Black)
                    .add_modifier(Modifier::BOLD),
            );
        self.list_state.select(Some(self.index));
        frame.render_stateful_widget(list, area, &mut self.list_state);
    }

    fn render_status(&self, frame: &mut Frame, area: Rect) {
        let mut spans = vec![
            Span::styled(" REPLAY ", Style::new().fg(Color::Black).bg(Color::Cyan)),
            Span::raw(" "),
        ];
        let mut fields = Vec::new();
        if let Some(path) = &self.path {
            fields.push(path.display().to_string());
        }
        if let Some(seed) = self.record.seed {
            fields.push(format!("Seed {seed}"));
        }
        fields.push(format!("Draw {}", self.record.rules.draw.count()));
        fields.push(format!("Move {}/{}", self.index, self.last_index()));
        if self.index > 0 {
            fields.push(
                self.descriptions[self.index - 1]
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        spans.push(Span::raw(fields.join(" · ")));
        if self.playing {
            spans.push(Span::styled(
                format!(" ▶ {} ms", self.delay.as_millis()),
                Style::new().fg(Color::Green).add_modifier(Modifier::BOLD),
            ));
        }
        if self.states[self.index].is_won() {
            spans.push(Span::styled(
                " ★ won",
                Style::new().fg(Color::Green).add_modifier(Modifier::BOLD),
            ));
        }
        let second = match &self.message {
            Some(message) => message.line(),
            None => ui::hints(&[
                ("←→", "step"),
                ("Space", "play/pause"),
                ("+/-", "speed"),
                ("o", "open"),
                ("c", "continue playing"),
                ("?", "help"),
                ("q", "quit"),
            ]),
        };
        frame.render_widget(Paragraph::new(vec![Line::from(spans), second]), area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::SizePref;
    use ratatui::crossterm::event::{KeyEventKind, KeyEventState};
    use solitaire_core::{Move, Rules};

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        })
    }

    fn screen(moves: Vec<Move>) -> ReplayScreen {
        let mut record = GameRecord::new_game(Rules::default(), 1);
        record.moves = moves;
        ReplayScreen::new(
            Settings {
                ascii: false,
                size: SizePref::Auto,
            },
            record,
            None,
        )
    }

    #[test]
    fn steps_within_bounds() {
        let mut s = screen(vec![Move::Draw, Move::Draw]);
        s.handle_event(&key(KeyCode::Left));
        assert_eq!(s.index, 0);
        for _ in 0..5 {
            s.handle_event(&key(KeyCode::Right));
        }
        assert_eq!(s.index, 2);
        s.handle_event(&key(KeyCode::Home));
        assert_eq!(s.index, 0);
        s.handle_event(&key(KeyCode::End));
        assert_eq!(s.index, 2);
    }

    #[test]
    fn illegal_move_truncates_replay() {
        let s = screen(vec![Move::Draw, Move::Recycle]);
        assert_eq!(s.last_index(), 1);
        assert!(s.error.is_some());
        assert_eq!(
            s.descriptions.len(),
            1,
            "the illegal move is not listed as played"
        );
    }

    #[test]
    fn continue_playing_truncates_moves() {
        let mut s = screen(vec![Move::Draw, Move::Draw, Move::Draw]);
        s.handle_event(&key(KeyCode::Right));
        match s.handle_event(&key(KeyCode::Char('c'))) {
            Transition::Play(_) => {}
            other => panic!("expected to switch to play, got {other:?}"),
        }
    }
}
