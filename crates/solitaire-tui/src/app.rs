//! The event loop and the switch between play and replay screens.

use std::io;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};

use crate::board::SizePref;
use crate::play::PlayScreen;
use crate::replay::ReplayScreen;

/// Display settings shared by all screens.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// Draw with ASCII characters only.
    pub ascii: bool,
    /// Preferred card size.
    pub size: SizePref,
}

/// What a screen wants to happen after handling an event.
#[derive(Debug)]
pub enum Transition {
    Stay,
    Quit,
    Play(Box<PlayScreen>),
}

/// The active screen.
#[derive(Debug)]
pub enum Screen {
    Play(Box<PlayScreen>),
    Replay(Box<ReplayScreen>),
}

/// How long to wait for input when nothing is animating. Waking up
/// occasionally is harmless and keeps the loop simple.
const IDLE_POLL: Duration = Duration::from_millis(500);

/// Runs `screen` until the user quits.
pub fn run(terminal: &mut DefaultTerminal, mut screen: Screen) -> io::Result<()> {
    loop {
        terminal.draw(|frame| match &mut screen {
            Screen::Play(s) => s.render(frame),
            Screen::Replay(s) => s.render(frame),
        })?;

        let timeout = match &screen {
            Screen::Replay(s) => s.timeout().unwrap_or(IDLE_POLL),
            Screen::Play(_) => IDLE_POLL,
        };
        if event::poll(timeout)? {
            let event = event::read()?;
            // Windows reports key releases too; act on presses (and repeats) only.
            if let Event::Key(key) = &event
                && key.kind == KeyEventKind::Release
            {
                continue;
            }
            let transition = match &mut screen {
                Screen::Play(s) => s.handle_event(&event),
                Screen::Replay(s) => s.handle_event(&event),
            };
            match transition {
                Transition::Stay => {}
                Transition::Quit => return Ok(()),
                Transition::Play(next) => screen = Screen::Play(next),
            }
        }
        if let Screen::Replay(s) = &mut screen {
            s.tick();
        }
    }
}

/// A seed for a new game, from the system clock.
#[must_use]
pub fn random_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    // Keep seeds short enough to type comfortably.
    u64::try_from(nanos % 1_000_000_000).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};
    use solitaire_core::{DrawMode, GameRecord, Rules};

    use super::*;

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        })
    }

    /// Renders a screen into an in-memory terminal and returns its text.
    fn draw(screen: &mut Screen, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| match screen {
                Screen::Play(s) => s.render(frame),
                Screen::Replay(s) => s.render(frame),
            })
            .unwrap();
        terminal.backend().to_string()
    }

    fn screens() -> Vec<Screen> {
        let settings = |ascii| Settings {
            ascii,
            size: SizePref::Auto,
        };
        let mut record = GameRecord::new_game(
            Rules {
                draw: DrawMode::Three,
            },
            11,
        );
        let mut state = record.initial.clone();
        for _ in 0..40 {
            let moves = state.legal_moves(&record.rules);
            let Some(&mv) = moves
                .iter()
                .rev()
                .find(|m| !matches!(m, solitaire_core::Move::Recycle))
            else {
                break;
            };
            state.apply(mv, &record.rules).unwrap();
            record.moves.push(mv);
        }
        let mut replay = ReplayScreen::new(settings(false), record.clone(), None);
        for _ in 0..25 {
            replay.handle_event(&key(KeyCode::Right));
        }
        vec![
            Screen::Play(Box::new(PlayScreen::new_game(
                settings(false),
                Rules::default(),
                7,
            ))),
            Screen::Play(Box::new(
                PlayScreen::new(settings(true), record, None, false).unwrap(),
            )),
            Screen::Replay(Box::new(replay)),
        ]
    }

    #[test]
    fn renders_at_any_terminal_size() {
        for mut screen in screens() {
            for (w, h) in [
                (1, 1),
                (10, 5),
                (40, 12),
                (64, 24),
                (80, 24),
                (100, 30),
                (160, 50),
            ] {
                draw(&mut screen, w, h);
            }
            // Overlays too.
            for code in [
                KeyCode::Char('?'),
                KeyCode::Esc,
                KeyCode::Char('S'),
                KeyCode::Char('o'),
            ] {
                let event = key(code);
                match &mut screen {
                    Screen::Play(s) => s.handle_event(&event),
                    Screen::Replay(s) => s.handle_event(&event),
                };
                for (w, h) in [(1, 1), (20, 6), (100, 30)] {
                    draw(&mut screen, w, h);
                }
            }
        }
    }

    /// Prints sample screens; run with
    /// `cargo test -p solitaire-tui print_screens -- --ignored --nocapture`.
    #[test]
    #[ignore = "prints screens for manual inspection"]
    fn print_screens() {
        for mut screen in screens() {
            for (w, h) in [(100, 32), (70, 22), (60, 14)] {
                println!("{}", draw(&mut screen, w, h));
            }
        }
    }
}
