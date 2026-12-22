//! Error types.

use std::path::PathBuf;

use thiserror::Error;

use crate::card::Card;
use crate::moves::{Move, PileId};

/// A card could not be parsed from its textual notation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error(
    "invalid card {0:?}: expected a rank (A, 2-9, T or 10, J, Q, K) followed by a suit (S, H, C, D)"
)]
pub struct ParseCardError(pub String);

/// A move could not be parsed from its textual notation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error(
    "invalid move {0:?}: expected e.g. `draw`, `recycle`, `W-F`, `W-T3`, `T2-F`, `T1-T4`, `T1-T4x3` or `FH-T2`"
)]
pub struct ParseMoveError(pub String);

/// A game state violates the structural rules of Klondike.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StateError {
    #[error("card {0} appears more than once")]
    DuplicateCard(Card),
    #[error("card {0} is missing")]
    MissingCard(Card),
    #[error("foundation for suit {suit} holds {count} cards; at most 13 are allowed")]
    FoundationOverflow { suit: crate::Suit, count: u8 },
    #[error("tableau column {} has face-down cards but no face-up card", .column + 1)]
    UncoveredFaceDown { column: usize },
    #[error("tableau column {} has face-up cards that do not form a descending, alternating-color run", .column + 1)]
    InvalidRun { column: usize },
}

/// A move is not legal in the current game state.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MoveError {
    #[error("the stock is empty")]
    StockEmpty,
    #[error("the stock can only be recycled once it is empty")]
    StockNotEmpty,
    #[error("there are no cards in the waste to recycle")]
    WasteEmpty,
    #[error("{0} has no card to move")]
    EmptySource(PileId),
    #[error("tableau column index {0} is out of range")]
    NoSuchColumn(usize),
    #[error("cannot move {count} cards from {pile}: it has {available} face-up cards")]
    NotEnoughCards {
        pile: PileId,
        count: usize,
        available: usize,
    },
    #[error("a card cannot be moved onto the column it came from")]
    SameColumn,
    #[error("{0} cannot go on its foundation yet")]
    FoundationRejects(Card),
    #[error("{card} cannot be placed on {pile}")]
    TableauRejects { card: Card, pile: PileId },
}

/// A recorded move could not be replayed.
///
/// The messages of this and [`RecordError`] already include their cause, so
/// they do not also expose it through [`std::error::Error::source`]; that
/// keeps error reports from repeating it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("move {} ({mv}) is illegal: {reason}", .index + 1)]
pub struct ReplayError {
    /// Zero-based index of the offending move.
    pub index: usize,
    /// The offending move.
    pub mv: Move,
    /// Why the move is illegal.
    pub reason: MoveError,
}

/// A game record could not be loaded or saved.
#[derive(Debug, Error)]
pub enum RecordError {
    #[error("could not read {}: {error}", .path.display())]
    Read {
        path: PathBuf,
        error: std::io::Error,
    },
    #[error("could not write {}: {error}", .path.display())]
    Write {
        path: PathBuf,
        error: std::io::Error,
    },
    #[error("invalid game file: {0}")]
    Json(serde_json::Error),
    #[error(
        "unsupported game file version {found}; this program supports up to version {supported}"
    )]
    UnsupportedVersion { found: u32, supported: u32 },
}

impl From<serde_json::Error> for RecordError {
    fn from(error: serde_json::Error) -> Self {
        RecordError::Json(error)
    }
}
