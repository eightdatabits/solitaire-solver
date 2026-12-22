//! Widgets shared by the play and replay screens.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Wrap};
use solitaire_core::{GameState, Move};

/// A one-line text input shown in a popup.
#[derive(Debug, Clone)]
pub struct Prompt {
    title: String,
    input: String,
    /// Cursor position, in characters.
    cursor: usize,
}

/// What a key press did to a [`Prompt`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptOutcome {
    Editing,
    Submitted(String),
    Cancelled,
}

impl Prompt {
    /// A prompt pre-filled with `initial`.
    #[must_use]
    pub fn new(title: impl Into<String>, initial: impl Into<String>) -> Prompt {
        let input = initial.into();
        let cursor = input.chars().count();
        Prompt {
            title: title.into(),
            input,
            cursor,
        }
    }

    fn byte_index(&self, char_index: usize) -> usize {
        self.input
            .char_indices()
            .nth(char_index)
            .map_or(self.input.len(), |(i, _)| i)
    }

    /// Handles a key press.
    pub fn handle_key(&mut self, key: KeyEvent) -> PromptOutcome {
        let len = self.input.chars().count();
        match key.code {
            KeyCode::Enter => return PromptOutcome::Submitted(self.input.trim().to_owned()),
            KeyCode::Esc => return PromptOutcome::Cancelled,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                return PromptOutcome::Cancelled;
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.input.clear();
                self.cursor = 0;
            }
            KeyCode::Char(c) => {
                let at = self.byte_index(self.cursor);
                self.input.insert(at, c);
                self.cursor += 1;
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                let at = self.byte_index(self.cursor);
                self.input.remove(at);
            }
            KeyCode::Delete if self.cursor < len => {
                let at = self.byte_index(self.cursor);
                self.input.remove(at);
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(len),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = len,
            _ => {}
        }
        PromptOutcome::Editing
    }

    /// Draws the prompt centered over `area`.
    pub fn render(&self, frame: &mut Frame, area: Rect) {
        let width = area.width.saturating_sub(4).clamp(20, 70);
        let popup = area.centered(Constraint::Length(width), Constraint::Length(4));
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .title(format!(" {} ", self.title))
            .title_bottom(Line::from(" Enter: OK · Esc: cancel ").right_aligned());
        let inner = block.inner(popup);
        // Scroll horizontally so the cursor stays visible.
        let visible = usize::from(inner.width.saturating_sub(1));
        let skip = self.cursor.saturating_sub(visible);
        let shown: String = self.input.chars().skip(skip).collect();
        frame.render_widget(Clear, popup);
        frame.render_widget(Paragraph::new(shown).block(block), popup);
        let cursor_x = inner.x + u16::try_from(self.cursor - skip).unwrap_or(0);
        frame.set_cursor_position(Position::new(cursor_x, inner.y));
    }
}

/// Draws a help popup listing key bindings.
pub fn render_help(frame: &mut Frame, area: Rect, title: &str, bindings: &[(&str, &str)]) {
    let key_width = bindings
        .iter()
        .map(|(k, _)| k.chars().count())
        .max()
        .unwrap_or(0);
    let lines: Vec<Line> = bindings
        .iter()
        .map(|(key, what)| {
            if key.is_empty() {
                Line::from(Span::styled(
                    *what,
                    Style::new().add_modifier(Modifier::BOLD),
                ))
            } else {
                Line::from(vec![
                    Span::styled(
                        format!("{key:>key_width$}  "),
                        Style::new().fg(Color::Yellow),
                    ),
                    Span::raw(*what),
                ])
            }
        })
        .collect();
    let height = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .saturating_add(2);
    let popup = area.centered(
        Constraint::Length(64.min(area.width)),
        Constraint::Length(height),
    );
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .title(format!(" {title} "))
        .title_bottom(Line::from(" any key to close ").right_aligned());
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(block),
        popup,
    );
}

/// Severity of a status message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Info,
    Good,
    Bad,
}

/// A transient status-bar message.
#[derive(Debug, Clone)]
pub struct Message {
    pub text: String,
    pub tone: Tone,
}

impl Message {
    pub fn info(text: impl Into<String>) -> Option<Message> {
        Some(Message {
            text: text.into(),
            tone: Tone::Info,
        })
    }

    pub fn good(text: impl Into<String>) -> Option<Message> {
        Some(Message {
            text: text.into(),
            tone: Tone::Good,
        })
    }

    pub fn bad(text: impl Into<String>) -> Option<Message> {
        Some(Message {
            text: text.into(),
            tone: Tone::Bad,
        })
    }

    /// The message as a styled line.
    #[must_use]
    pub fn line(&self) -> Line<'_> {
        let color = match self.tone {
            Tone::Info => Color::Cyan,
            Tone::Good => Color::Green,
            Tone::Bad => Color::Red,
        };
        Line::styled(
            self.text.as_str(),
            Style::new().fg(color).add_modifier(Modifier::BOLD),
        )
    }
}

/// Key hints for the status bar, as `key action` pairs.
#[must_use]
pub fn hints(pairs: &[(&str, &str)]) -> Line<'static> {
    let mut spans = Vec::new();
    for (i, (key, action)) in pairs.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(" · ", Style::new().fg(Color::DarkGray)));
        }
        spans.push(Span::styled(
            (*key).to_owned(),
            Style::new().fg(Color::Yellow),
        ));
        spans.push(Span::raw(format!(" {action}")));
    }
    Line::from(spans)
}

/// The number of cards a move carries, as seen from the state before it.
#[must_use]
pub fn cards_moved(before: &GameState, mv: Move, draw_count: usize) -> usize {
    match mv {
        Move::Draw => draw_count.min(before.stock().len()),
        Move::Recycle => before.waste().len(),
        Move::TableauToTableau { count, .. } => count,
        _ => 1,
    }
}

/// A short description of a move including the card it moves, such as
/// `T1-T4x3  K♦…` or `W-F  A♠`.
#[must_use]
pub fn describe_move(before: &GameState, mv: Move, ascii: bool) -> String {
    let card = match mv {
        Move::Draw | Move::Recycle => None,
        Move::WasteToFoundation | Move::WasteToTableau(_) => before.waste().last().copied(),
        Move::TableauToFoundation(from) => before.column(from).and_then(|c| c.top()),
        Move::TableauToTableau { from, count, .. } => before
            .column(from)
            .and_then(|c| c.face_up().len().checked_sub(count).map(|i| c.face_up()[i])),
        Move::FoundationToTableau { suit, .. } => before.foundations().top(suit),
    };
    match card {
        Some(card) => {
            let suit = if ascii {
                card.suit.letter()
            } else {
                card.suit.symbol()
            };
            format!("{mv:<8} {}{suit}", card.rank.label())
        }
        None => mv.to_string(),
    }
}
