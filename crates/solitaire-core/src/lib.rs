//! A model of Klondike solitaire.
//!
//! - [`Card`], [`Suit`] and [`Rank`] describe the cards.
//! - [`GameState`] holds a complete, validated position. States are
//!   comparable with `==` and hashable, so they can be deduplicated.
//! - [`Move`] describes a move; [`GameState::apply`] checks and plays one
//!   under a set of [`Rules`].
//! - [`GameRecord`] stores a starting position and the moves played from it,
//!   and reads and writes them as JSON.
//!
//! ```
//! use solitaire_core::{GameRecord, Move, Rules};
//!
//! let mut record = GameRecord::new_game(Rules::default(), 42);
//! let mut state = record.initial.clone();
//! state.apply(Move::Draw, &record.rules)?;
//! record.moves.push(Move::Draw);
//! assert_eq!(record.final_state()?, state);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod card;
mod deal;
mod error;
mod moves;
mod record;
mod rules;
mod state;

pub use card::{Card, Color, Rank, Suit};
pub use deal::shuffled_deck;
pub use error::{MoveError, ParseCardError, ParseMoveError, RecordError, ReplayError, StateError};
pub use moves::{Move, PileId};
pub use record::{FORMAT_VERSION, GameRecord, Replay};
pub use rules::{DrawMode, Rules};
pub use state::{Column, Foundations, GameState, TABLEAU_COLUMNS};
