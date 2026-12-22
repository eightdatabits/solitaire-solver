//! Moves and pile identifiers, with a compact textual notation.
//!
//! | Notation    | Move                                                     |
//! |-------------|----------------------------------------------------------|
//! | `draw`      | Turn cards from the stock onto the waste                 |
//! | `recycle`   | Turn the waste back over to form a new stock             |
//! | `W-F`       | Waste to its foundation                                  |
//! | `W-T3`      | Waste to tableau column 3                                |
//! | `T2-F`      | Top of tableau column 2 to its foundation                |
//! | `T1-T4`     | Top card of column 1 onto column 4                       |
//! | `T1-T4x3`   | Top three face-up cards of column 1 onto column 4        |
//! | `FH-T2`     | Top of the hearts foundation back onto column 2          |
//!
//! Tableau columns are numbered `1`–`7` in notation but indexed `0`–`6` in the
//! API. Parsing is case-insensitive.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::card::Suit;
use crate::error::ParseMoveError;
use crate::state::TABLEAU_COLUMNS;

/// Identifies a pile on the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PileId {
    Stock,
    Waste,
    Foundation(Suit),
    /// A tableau column, indexed from 0.
    Tableau(usize),
}

impl fmt::Display for PileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PileId::Stock => write!(f, "the stock"),
            PileId::Waste => write!(f, "the waste"),
            PileId::Foundation(suit) => write!(f, "the {} foundation", suit.symbol()),
            PileId::Tableau(i) => write!(f, "column {}", i + 1),
        }
    }
}

/// A single move in a game of Klondike.
///
/// Turning over a tableau column's newly exposed face-down card is not a
/// separate move: it happens automatically as part of the move that exposed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Move {
    /// Turn one or three cards (depending on the rules) from the stock onto
    /// the waste.
    Draw,
    /// Turn the whole waste over to form a new stock. Only legal when the
    /// stock is empty.
    Recycle,
    /// Move the top waste card onto its foundation.
    WasteToFoundation,
    /// Move the top waste card onto a tableau column.
    WasteToTableau(usize),
    /// Move the top card of a tableau column onto its foundation.
    TableauToFoundation(usize),
    /// Move the top `count` face-up cards of one column onto another.
    TableauToTableau {
        from: usize,
        to: usize,
        count: usize,
    },
    /// Move the top card of a foundation back onto a tableau column.
    FoundationToTableau { suit: Suit, to: usize },
}

impl Move {
    /// The pile cards are taken from.
    #[must_use]
    pub fn source(self) -> PileId {
        match self {
            Move::Draw => PileId::Stock,
            Move::Recycle | Move::WasteToFoundation | Move::WasteToTableau(_) => PileId::Waste,
            Move::TableauToFoundation(from) | Move::TableauToTableau { from, .. } => {
                PileId::Tableau(from)
            }
            Move::FoundationToTableau { suit, .. } => PileId::Foundation(suit),
        }
    }
}

impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Move::Draw => write!(f, "draw"),
            Move::Recycle => write!(f, "recycle"),
            Move::WasteToFoundation => write!(f, "W-F"),
            Move::WasteToTableau(to) => write!(f, "W-T{}", to + 1),
            Move::TableauToFoundation(from) => write!(f, "T{}-F", from + 1),
            Move::TableauToTableau { from, to, count } => {
                write!(f, "T{}-T{}", from + 1, to + 1)?;
                if count != 1 {
                    write!(f, "x{count}")?;
                }
                Ok(())
            }
            Move::FoundationToTableau { suit, to } => write!(f, "F{}-T{}", suit.letter(), to + 1),
        }
    }
}

/// A pile reference as written in move notation.
enum Token {
    Waste,
    AnyFoundation,
    Foundation(Suit),
    Tableau(usize),
}

fn parse_token(s: &str) -> Option<Token> {
    let mut chars = s.chars();
    match chars.next()? {
        'W' => chars.next().is_none().then_some(Token::Waste),
        'F' => match chars.next() {
            None => Some(Token::AnyFoundation),
            Some(c) => {
                let suit = Suit::from_char(c)?;
                chars.next().is_none().then_some(Token::Foundation(suit))
            }
        },
        'T' => {
            let n: usize = chars.as_str().parse().ok()?;
            (1..=TABLEAU_COLUMNS)
                .contains(&n)
                .then(|| Token::Tableau(n - 1))
        }
        _ => None,
    }
}

impl FromStr for Move {
    type Err = ParseMoveError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || ParseMoveError(s.to_owned());
        let text = s.trim().to_ascii_uppercase();
        match text.as_str() {
            "DRAW" => return Ok(Move::Draw),
            "RECYCLE" => return Ok(Move::Recycle),
            _ => {}
        }
        let (from, rest) = text.split_once('-').ok_or_else(invalid)?;
        let (to, count) = match rest.split_once('X') {
            Some((to, count)) => {
                let count: usize = count.parse().map_err(|_| invalid())?;
                (to, Some(count))
            }
            None => (rest, None),
        };
        let from = parse_token(from).ok_or_else(invalid)?;
        let to = parse_token(to).ok_or_else(invalid)?;
        let mv = match (from, to) {
            (Token::Waste, Token::AnyFoundation) => Move::WasteToFoundation,
            (Token::Waste, Token::Tableau(to)) => Move::WasteToTableau(to),
            (Token::Tableau(from), Token::AnyFoundation) => Move::TableauToFoundation(from),
            (Token::Tableau(from), Token::Tableau(to)) => {
                let count = count.unwrap_or(1);
                if count == 0 {
                    return Err(invalid());
                }
                return Ok(Move::TableauToTableau { from, to, count });
            }
            (Token::Foundation(suit), Token::Tableau(to)) => Move::FoundationToTableau { suit, to },
            _ => return Err(invalid()),
        };
        // A count is only meaningful for tableau-to-tableau moves.
        match count {
            None | Some(1) => Ok(mv),
            Some(_) => Err(invalid()),
        }
    }
}

impl Serialize for Move {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Move {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_example_moves() -> Vec<Move> {
        let mut moves = vec![Move::Draw, Move::Recycle, Move::WasteToFoundation];
        for i in 0..TABLEAU_COLUMNS {
            moves.push(Move::WasteToTableau(i));
            moves.push(Move::TableauToFoundation(i));
            for suit in Suit::ALL {
                moves.push(Move::FoundationToTableau { suit, to: i });
            }
            for j in 0..TABLEAU_COLUMNS {
                for count in [1, 2, 13] {
                    moves.push(Move::TableauToTableau {
                        from: i,
                        to: j,
                        count,
                    });
                }
            }
        }
        moves
    }

    #[test]
    fn notation_round_trips() {
        for mv in all_example_moves() {
            let text = mv.to_string();
            assert_eq!(text.parse::<Move>(), Ok(mv), "round trip of {text}");
        }
    }

    #[test]
    fn parses_examples() {
        assert_eq!("draw".parse(), Ok(Move::Draw));
        assert_eq!(" Recycle ".parse(), Ok(Move::Recycle));
        assert_eq!("w-f".parse(), Ok(Move::WasteToFoundation));
        assert_eq!("W-T3".parse(), Ok(Move::WasteToTableau(2)));
        assert_eq!("T7-F".parse(), Ok(Move::TableauToFoundation(6)));
        assert_eq!(
            "T1-T4x3".parse(),
            Ok(Move::TableauToTableau {
                from: 0,
                to: 3,
                count: 3
            })
        );
        assert_eq!(
            "F♥-T2".parse(),
            Ok(Move::FoundationToTableau {
                suit: Suit::Hearts,
                to: 1
            })
        );
    }

    #[test]
    fn rejects_malformed_moves() {
        for text in [
            "", "drawx", "W", "W-W", "T0-F", "T8-F", "T1-T2x0", "W-Fx2", "F-T1", "FX-T1", "T1-FH",
            "T1-T2x", "S-W",
        ] {
            assert!(text.parse::<Move>().is_err(), "{text:?} should not parse");
        }
    }
}
