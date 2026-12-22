//! Rule variants and move legality.

use serde::{Deserialize, Serialize};

use crate::card::{Card, Suit};
use crate::error::MoveError;
use crate::moves::{Move, PileId};
use crate::state::{GameState, TABLEAU_COLUMNS};

/// How many cards a [`Move::Draw`] turns over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub enum DrawMode {
    /// Draw one card at a time.
    #[default]
    One,
    /// Draw three cards at a time.
    Three,
}

impl DrawMode {
    /// The number of cards drawn.
    #[must_use]
    pub const fn count(self) -> usize {
        match self {
            DrawMode::One => 1,
            DrawMode::Three => 3,
        }
    }
}

impl TryFrom<u8> for DrawMode {
    type Error = String;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(DrawMode::One),
            3 => Ok(DrawMode::Three),
            n => Err(format!("unsupported draw count {n}; expected 1 or 3")),
        }
    }
}

impl From<DrawMode> for u8 {
    fn from(mode: DrawMode) -> u8 {
        // Counts are 1 or 3, which always fit.
        mode.count() as u8
    }
}

/// The rule variant a game is played under.
///
/// The stock may be recycled any number of times.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// Cards turned over per draw.
    #[serde(default)]
    pub draw: DrawMode,
}

impl GameState {
    /// Checks whether `mv` is legal in this state, without applying it.
    pub fn check(&self, mv: Move, rules: &Rules) -> Result<(), MoveError> {
        let _ = rules;
        match mv {
            Move::Draw => {
                if self.stock.is_empty() {
                    return Err(MoveError::StockEmpty);
                }
            }
            Move::Recycle => {
                if !self.stock.is_empty() {
                    return Err(MoveError::StockNotEmpty);
                }
                if self.waste.is_empty() {
                    return Err(MoveError::WasteEmpty);
                }
            }
            Move::WasteToFoundation => {
                let card = self.waste_top()?;
                self.check_foundation(card)?;
            }
            Move::WasteToTableau(to) => {
                let card = self.waste_top()?;
                self.check_tableau(card, to)?;
            }
            Move::TableauToFoundation(from) => {
                let card = self.run_base(from, 1)?;
                self.check_foundation(card)?;
            }
            Move::TableauToTableau { from, to, count } => {
                if from == to {
                    return Err(MoveError::SameColumn);
                }
                let card = self.run_base(from, count)?;
                self.check_tableau(card, to)?;
            }
            Move::FoundationToTableau { suit, to } => {
                let card = self
                    .foundations
                    .top(suit)
                    .ok_or(MoveError::EmptySource(PileId::Foundation(suit)))?;
                self.check_tableau(card, to)?;
            }
        }
        Ok(())
    }

    /// Applies `mv` if it is legal. On error the state is left unchanged.
    ///
    /// If the move uncovers a face-down tableau card, that card is turned
    /// face up as part of the move.
    pub fn apply(&mut self, mv: Move, rules: &Rules) -> Result<(), MoveError> {
        self.check(mv, rules)?;
        match mv {
            Move::Draw => {
                let n = rules.draw.count().min(self.stock.len());
                for _ in 0..n {
                    let card = self.stock.pop().expect("checked: stock has cards");
                    self.waste.push(card);
                }
            }
            Move::Recycle => {
                self.stock = self.waste.drain(..).rev().collect();
            }
            Move::WasteToFoundation => {
                let card = self.waste.pop().expect("checked: waste has a card");
                self.foundations.push(card);
            }
            Move::WasteToTableau(to) => {
                let card = self.waste.pop().expect("checked: waste has a card");
                self.tableau[to].face_up.push(card);
            }
            Move::TableauToFoundation(from) => {
                let column = &mut self.tableau[from];
                let card = column.face_up.pop().expect("checked: column has a card");
                column.flip_if_exposed();
                self.foundations.push(card);
            }
            Move::TableauToTableau { from, to, count } => {
                let column = &mut self.tableau[from];
                let run = column.face_up.split_off(column.face_up.len() - count);
                column.flip_if_exposed();
                self.tableau[to].face_up.extend(run);
            }
            Move::FoundationToTableau { suit, to } => {
                let card = self
                    .foundations
                    .pop(suit)
                    .expect("checked: foundation has a card");
                self.tableau[to].face_up.push(card);
            }
        }
        Ok(())
    }

    /// Returns the state after applying `mv`, leaving `self` unchanged.
    pub fn after(&self, mv: Move, rules: &Rules) -> Result<GameState, MoveError> {
        let mut next = self.clone();
        next.apply(mv, rules)?;
        Ok(next)
    }

    /// Every legal move in this state.
    ///
    /// The order is stable: stock moves, then moves to foundations, then moves
    /// to the tableau.
    #[must_use]
    pub fn legal_moves(&self, rules: &Rules) -> Vec<Move> {
        let mut candidates = vec![Move::Draw, Move::Recycle, Move::WasteToFoundation];
        candidates.extend((0..TABLEAU_COLUMNS).map(Move::TableauToFoundation));
        for to in 0..TABLEAU_COLUMNS {
            candidates.push(Move::WasteToTableau(to));
            for (from, column) in self.tableau.iter().enumerate() {
                let available = column.face_up.len();
                candidates.extend((1..=available).map(|count| Move::TableauToTableau {
                    from,
                    to,
                    count,
                }));
            }
            candidates.extend(Suit::ALL.map(|suit| Move::FoundationToTableau { suit, to }));
        }
        candidates.retain(|&mv| self.check(mv, rules).is_ok());
        candidates
    }

    fn waste_top(&self) -> Result<Card, MoveError> {
        self.waste
            .last()
            .copied()
            .ok_or(MoveError::EmptySource(PileId::Waste))
    }

    /// The bottom card of the top `count` face-up cards of a column.
    fn run_base(&self, from: usize, count: usize) -> Result<Card, MoveError> {
        let column = self
            .tableau
            .get(from)
            .ok_or(MoveError::NoSuchColumn(from))?;
        let available = column.face_up.len();
        if available == 0 {
            return Err(MoveError::EmptySource(PileId::Tableau(from)));
        }
        if count == 0 || count > available {
            return Err(MoveError::NotEnoughCards {
                pile: PileId::Tableau(from),
                count,
                available,
            });
        }
        Ok(column.face_up[available - count])
    }

    fn check_foundation(&self, card: Card) -> Result<(), MoveError> {
        if self.foundations.accepts(card) {
            Ok(())
        } else {
            Err(MoveError::FoundationRejects(card))
        }
    }

    fn check_tableau(&self, card: Card, to: usize) -> Result<(), MoveError> {
        let column = self.tableau.get(to).ok_or(MoveError::NoSuchColumn(to))?;
        if column.accepts(card) {
            Ok(())
        } else {
            Err(MoveError::TableauRejects {
                card,
                pile: PileId::Tableau(to),
            })
        }
    }

    /// The pile a move puts cards onto, as seen from this (pre-move) state.
    ///
    /// Returns `None` if the move is not legal here.
    #[must_use]
    pub fn destination(&self, mv: Move) -> Option<PileId> {
        Some(match mv {
            Move::Draw => PileId::Waste,
            Move::Recycle => PileId::Stock,
            Move::WasteToFoundation => PileId::Foundation(self.waste.last()?.suit),
            Move::TableauToFoundation(from) => {
                PileId::Foundation(self.tableau.get(from)?.top()?.suit)
            }
            Move::WasteToTableau(to)
            | Move::TableauToTableau { to, .. }
            | Move::FoundationToTableau { to, .. } => PileId::Tableau(to),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Column, Foundations};

    fn cards(s: &str) -> Vec<Card> {
        s.split_whitespace().map(|c| c.parse().unwrap()).collect()
    }

    fn mv(s: &str) -> Move {
        s.parse().unwrap()
    }

    /// A small endgame. Foundations: spades and clubs to nine, hearts and
    /// diamonds to eight. Column 4 is empty.
    ///
    /// ```text
    /// Stock: TD 9D [TC]   Waste: TH QD [TS]
    /// T1: ## KD      T2: 9H    T3: JD    T4: (empty)
    /// T5: ## KH      T6: ## ## QS        T7: ## ## JC
    /// ```
    fn endgame() -> GameState {
        let mut tableau: [Column; 7] = Default::default();
        tableau[0] = Column::new(cards("QH"), cards("KD"));
        tableau[1] = Column::new(vec![], cards("9H"));
        tableau[2] = Column::new(vec![], cards("JD"));
        tableau[4] = Column::new(cards("JH"), cards("KH"));
        tableau[5] = Column::new(cards("KS JS"), cards("QS"));
        tableau[6] = Column::new(cards("KC QC"), cards("JC"));
        GameState::new(
            cards("TD 9D TC"),
            cards("TH QD TS"),
            Foundations::new([9, 8, 9, 8]).unwrap(),
            tableau,
        )
        .unwrap()
    }

    #[test]
    fn draw_one_and_three() {
        let state = endgame();
        let one = state
            .after(
                Move::Draw,
                &Rules {
                    draw: DrawMode::One,
                },
            )
            .unwrap();
        assert_eq!(one.stock(), cards("TD 9D").as_slice());
        assert_eq!(one.waste(), cards("TH QD TS TC").as_slice());

        let three = state
            .after(
                Move::Draw,
                &Rules {
                    draw: DrawMode::Three,
                },
            )
            .unwrap();
        assert!(three.stock().is_empty());
        assert_eq!(three.waste(), cards("TH QD TS TC 9D TD").as_slice());
    }

    #[test]
    fn recycle_restores_draw_order() {
        let rules = Rules {
            draw: DrawMode::Three,
        };
        let state = endgame();
        assert_eq!(
            state.check(Move::Recycle, &rules),
            Err(MoveError::StockNotEmpty)
        );
        let drawn = state.after(Move::Draw, &rules).unwrap();
        assert_eq!(drawn.check(Move::Draw, &rules), Err(MoveError::StockEmpty));
        let recycled = drawn.after(Move::Recycle, &rules).unwrap();
        assert!(recycled.waste().is_empty());
        // The bottom waste card becomes the next card drawn.
        assert_eq!(recycled.stock(), cards("TD 9D TC TS QD TH").as_slice());
        assert_eq!(
            recycled.check(Move::Recycle, &rules),
            Err(MoveError::StockNotEmpty)
        );
    }

    #[test]
    fn nothing_to_draw_or_recycle_when_both_empty() {
        let rules = Rules::default();
        let won = GameState::new(
            vec![],
            vec![],
            Foundations::new([13; 4]).unwrap(),
            Default::default(),
        )
        .unwrap();
        assert_eq!(won.check(Move::Recycle, &rules), Err(MoveError::WasteEmpty));
        assert_eq!(won.check(Move::Draw, &rules), Err(MoveError::StockEmpty));
        // Only foundation-to-tableau moves of kings remain.
        assert_eq!(won.legal_moves(&rules).len(), 4 * 7);
    }

    #[test]
    fn moving_off_a_face_down_card_flips_it() {
        let rules = Rules::default();
        let mut state = endgame();
        // Only a king may go to an empty column.
        assert!(matches!(
            state.check(mv("T2-T4"), &rules),
            Err(MoveError::TableauRejects { .. })
        ));
        state.apply(mv("T1-T4"), &rules).unwrap();
        assert_eq!(state.tableau()[0].face_up(), cards("QH").as_slice());
        assert!(state.tableau()[0].face_down().is_empty());
        assert_eq!(state.tableau()[3].face_up(), cards("KD").as_slice());
    }

    #[test]
    fn foundation_rules() {
        let rules = Rules::default();
        let state = endgame();
        assert_eq!(
            state.check(mv("T3-F"), &rules),
            Err(MoveError::FoundationRejects(cards("JD")[0]))
        );
        let mut state = state.after(mv("T2-F"), &rules).unwrap();
        assert_eq!(state.foundations().height(Suit::Hearts), 9);
        assert!(state.tableau()[1].is_empty());
        assert!(
            state.check(mv("FH-T2"), &rules).is_err(),
            "9H is not a king"
        );
        assert!(
            state.check(mv("FH-T3"), &rules).is_err(),
            "9H does not build on JD"
        );
        state.apply(mv("W-T3"), &rules).unwrap();
        state.apply(mv("FH-T3"), &rules).unwrap();
        assert_eq!(state.tableau()[2].face_up(), cards("JD TS 9H").as_slice());
        assert_eq!(state.foundations().height(Suit::Hearts), 8);
        assert_eq!(
            state.check(mv("FH-T1"), &rules),
            Err(MoveError::TableauRejects {
                card: cards("8H")[0],
                pile: PileId::Tableau(0)
            })
        );
    }

    #[test]
    fn multi_card_moves() {
        let rules = Rules::default();
        let mut state = endgame();
        state.apply(mv("W-T3"), &rules).unwrap();
        state.apply(mv("T2-T3"), &rules).unwrap();
        assert_eq!(state.tableau()[2].face_up(), cards("JD TS 9H").as_slice());
        assert_eq!(
            state.check(mv("T3-T2x4"), &rules),
            Err(MoveError::NotEnoughCards {
                pile: PileId::Tableau(2),
                count: 4,
                available: 3
            })
        );
        assert!(
            state.check(mv("T3-T2x3"), &rules).is_err(),
            "JD is not a king"
        );
        assert_eq!(state.check(mv("T3-T3"), &rules), Err(MoveError::SameColumn));
        state.apply(mv("T6-T1"), &rules).unwrap();
        assert_eq!(state.tableau()[5].face_up(), cards("JS").as_slice());
        state.apply(mv("T3-T1x3"), &rules).unwrap();
        assert_eq!(
            state.tableau()[0].face_up(),
            cards("KD QS JD TS 9H").as_slice()
        );
        assert!(state.tableau()[2].is_empty());
        state.apply(mv("T1-T3x5"), &rules).unwrap();
        assert_eq!(
            state.tableau()[2].face_up(),
            cards("KD QS JD TS 9H").as_slice()
        );
        assert_eq!(state.tableau()[0].face_up(), cards("QH").as_slice());
    }

    #[test]
    fn failed_apply_leaves_state_unchanged() {
        let rules = Rules::default();
        let mut state = endgame();
        let before = state.clone();
        assert!(state.apply(mv("T3-F"), &rules).is_err());
        assert!(state.apply(mv("T4-T1"), &rules).is_err());
        assert_eq!(state, before);
    }

    #[test]
    fn legal_moves_match_check() {
        let rules = Rules::default();
        let state = endgame();
        let mut moves = state.legal_moves(&rules);
        let mut expected: Vec<Move> = [
            "draw", "W-F", "T2-F", "W-T3", "T1-T4", "T5-T4", "T6-T1", "T6-T5", "T3-T6",
        ]
        .iter()
        .map(|m| mv(m))
        .collect();
        let key = |m: &Move| m.to_string();
        moves.sort_by_key(key);
        expected.sort_by_key(key);
        assert_eq!(moves, expected);
        for m in moves {
            state
                .after(m, &rules)
                .unwrap_or_else(|e| panic!("{m} reported legal: {e}"));
        }
    }

    #[test]
    fn destinations() {
        let state = endgame();
        assert_eq!(
            state.destination(mv("T2-F")),
            Some(PileId::Foundation(Suit::Hearts))
        );
        assert_eq!(
            state.destination(mv("W-F")),
            Some(PileId::Foundation(Suit::Spades))
        );
        assert_eq!(state.destination(Move::Draw), Some(PileId::Waste));
        assert_eq!(state.destination(mv("W-T7")), Some(PileId::Tableau(6)));
    }

    #[test]
    fn draw_mode_serialization() {
        let three = Rules {
            draw: DrawMode::Three,
        };
        assert_eq!(serde_json::to_string(&three).unwrap(), r#"{"draw":3}"#);
        assert!(serde_json::from_str::<Rules>(r#"{"draw":2}"#).is_err());
        assert_eq!(
            serde_json::from_str::<Rules>("{}").unwrap(),
            Rules::default()
        );
    }
}
