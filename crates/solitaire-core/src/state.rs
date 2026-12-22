//! The game state: the position of every card on the board.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::card::{Card, Rank, Suit};
use crate::error::StateError;

/// Number of tableau columns in Klondike.
pub const TABLEAU_COLUMNS: usize = 7;

/// A tableau column: a stack of face-down cards with a run of face-up cards on
/// top. In both vectors the last element is the top of the pile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Column {
    #[serde(rename = "down", default)]
    pub(crate) face_down: Vec<Card>,
    #[serde(rename = "up", default)]
    pub(crate) face_up: Vec<Card>,
}

impl Column {
    /// Creates a column. Validity is checked when the column becomes part of a
    /// [`GameState`].
    #[must_use]
    pub fn new(face_down: Vec<Card>, face_up: Vec<Card>) -> Column {
        Column { face_down, face_up }
    }

    /// Face-down cards, bottom first.
    #[must_use]
    pub fn face_down(&self) -> &[Card] {
        &self.face_down
    }

    /// Face-up cards, bottom first. The last card is the top of the column.
    #[must_use]
    pub fn face_up(&self) -> &[Card] {
        &self.face_up
    }

    /// The top (accessible) card, if any.
    #[must_use]
    pub fn top(&self) -> Option<Card> {
        self.face_up.last().copied()
    }

    /// Total number of cards in the column.
    #[must_use]
    pub fn len(&self) -> usize {
        self.face_down.len() + self.face_up.len()
    }

    /// Whether the column holds no cards.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.face_down.is_empty() && self.face_up.is_empty()
    }

    /// Whether `card` (as the base of a run) may be placed on this column.
    #[must_use]
    pub fn accepts(&self, card: Card) -> bool {
        match self.top() {
            Some(top) => card.builds_on(top),
            None => self.face_down.is_empty() && card.rank == Rank::King,
        }
    }

    /// Turns the top face-down card over if no face-up card covers it.
    pub(crate) fn flip_if_exposed(&mut self) {
        if self.face_up.is_empty()
            && let Some(card) = self.face_down.pop()
        {
            self.face_up.push(card);
        }
    }
}

/// The foundations: one pile per suit built up from ace to king.
///
/// Because a foundation always holds a contiguous run starting at the ace, it
/// is fully described by its height. Foundations are tied to suits, so two
/// boards that differ only in which slot a suit was started in are equal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Foundations([u8; 4]);

impl Foundations {
    /// Creates foundations from the number of cards on each suit's pile,
    /// indexed by [`Suit::index`].
    pub fn new(heights: [u8; 4]) -> Result<Foundations, StateError> {
        for suit in Suit::ALL {
            let count = heights[suit.index()];
            if count > 13 {
                return Err(StateError::FoundationOverflow { suit, count });
            }
        }
        Ok(Foundations(heights))
    }

    /// Number of cards on the suit's foundation.
    #[must_use]
    pub fn height(&self, suit: Suit) -> u8 {
        self.0[suit.index()]
    }

    /// The top card of the suit's foundation, if any.
    #[must_use]
    pub fn top(&self, suit: Suit) -> Option<Card> {
        Rank::from_value(self.height(suit)).map(|rank| Card::new(rank, suit))
    }

    /// Whether `card` is the next card for its foundation.
    #[must_use]
    pub fn accepts(&self, card: Card) -> bool {
        self.height(card.suit) + 1 == card.rank.value()
    }

    /// Whether every card is on the foundations.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.0.iter().all(|&h| h == 13)
    }

    /// Total number of cards on all foundations.
    #[must_use]
    pub fn total(&self) -> usize {
        self.0.iter().map(|&h| usize::from(h)).sum()
    }

    /// Every card on the foundations.
    pub fn cards(&self) -> impl Iterator<Item = Card> + '_ {
        Suit::ALL.into_iter().flat_map(move |suit| {
            Rank::ALL[..usize::from(self.height(suit))]
                .iter()
                .map(move |&rank| Card::new(rank, suit))
        })
    }

    pub(crate) fn push(&mut self, card: Card) {
        debug_assert!(self.accepts(card));
        self.0[card.suit.index()] += 1;
    }

    pub(crate) fn pop(&mut self, suit: Suit) -> Option<Card> {
        let top = self.top(suit)?;
        self.0[suit.index()] -= 1;
        Some(top)
    }
}

/// Foundations serialize as the list of their top cards, e.g. `["5S", "AH"]`.
impl Serialize for Foundations {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(Suit::ALL.into_iter().filter_map(|suit| self.top(suit)))
    }
}

impl<'de> Deserialize<'de> for Foundations {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let tops = Vec::<Card>::deserialize(deserializer)?;
        let mut heights = [0u8; 4];
        for card in tops {
            let slot = &mut heights[card.suit.index()];
            if *slot != 0 {
                return Err(serde::de::Error::custom(format!(
                    "more than one foundation top given for suit {}",
                    card.suit
                )));
            }
            *slot = card.rank.value();
        }
        Ok(Foundations(heights))
    }
}

/// A complete Klondike position.
///
/// Every `GameState` is structurally valid: it holds each of the 52 cards
/// exactly once, every tableau column's face-up cards form a descending run of
/// alternating colors, and no face-down card is left uncovered. The
/// constructor and deserializer enforce this.
///
/// States compare equal (and hash equally) exactly when every card is in the
/// same place and has the same facing.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawGameState")]
pub struct GameState {
    pub(crate) stock: Vec<Card>,
    pub(crate) waste: Vec<Card>,
    pub(crate) foundations: Foundations,
    pub(crate) tableau: [Column; TABLEAU_COLUMNS],
}

/// Unvalidated mirror of [`GameState`] used for deserialization.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGameState {
    #[serde(default)]
    stock: Vec<Card>,
    #[serde(default)]
    waste: Vec<Card>,
    #[serde(default)]
    foundations: Foundations,
    tableau: [Column; TABLEAU_COLUMNS],
}

impl TryFrom<RawGameState> for GameState {
    type Error = StateError;

    fn try_from(raw: RawGameState) -> Result<Self, Self::Error> {
        GameState::new(raw.stock, raw.waste, raw.foundations, raw.tableau)
    }
}

impl GameState {
    /// Builds a state from its parts, checking that it is valid.
    ///
    /// `stock` and `waste` list cards bottom first: the last stock card is the
    /// next to be drawn and the last waste card is the playable one.
    pub fn new(
        stock: Vec<Card>,
        waste: Vec<Card>,
        foundations: Foundations,
        tableau: [Column; TABLEAU_COLUMNS],
    ) -> Result<GameState, StateError> {
        let state = GameState {
            stock,
            waste,
            foundations,
            tableau,
        };
        state.validate()?;
        Ok(state)
    }

    fn validate(&self) -> Result<(), StateError> {
        let mut seen = [false; 52];
        let tableau_cards = self
            .tableau
            .iter()
            .flat_map(|c| c.face_down.iter().chain(&c.face_up));
        let all = self
            .stock
            .iter()
            .chain(&self.waste)
            .copied()
            .chain(self.foundations.cards())
            .chain(tableau_cards.copied());
        for card in all {
            if std::mem::replace(&mut seen[card.index()], true) {
                return Err(StateError::DuplicateCard(card));
            }
        }
        if let Some(missing) = Card::deck().find(|c| !seen[c.index()]) {
            return Err(StateError::MissingCard(missing));
        }
        for (column, pile) in self.tableau.iter().enumerate() {
            if pile.face_up.is_empty() && !pile.face_down.is_empty() {
                return Err(StateError::UncoveredFaceDown { column });
            }
            if pile
                .face_up
                .windows(2)
                .any(|pair| !pair[1].builds_on(pair[0]))
            {
                return Err(StateError::InvalidRun { column });
            }
        }
        Ok(())
    }

    /// The stock, bottom first. The last card is the next to be drawn.
    #[must_use]
    pub fn stock(&self) -> &[Card] {
        &self.stock
    }

    /// The waste, bottom first. The last card is the playable one.
    #[must_use]
    pub fn waste(&self) -> &[Card] {
        &self.waste
    }

    /// The foundations.
    #[must_use]
    pub fn foundations(&self) -> &Foundations {
        &self.foundations
    }

    /// The tableau columns, left to right.
    #[must_use]
    pub fn tableau(&self) -> &[Column; TABLEAU_COLUMNS] {
        &self.tableau
    }

    /// A tableau column by index, if in range.
    #[must_use]
    pub fn column(&self, index: usize) -> Option<&Column> {
        self.tableau.get(index)
    }

    /// Whether the game is won: every card is on the foundations.
    #[must_use]
    pub fn is_won(&self) -> bool {
        self.foundations.is_complete()
    }
}

/// A plain-text rendering of the board, for logs and non-interactive output.
///
/// ```text
/// Stock: 21 cards   Waste: 7H 8C [9D]
/// Foundations: S:3S H:-- C:-- D:AD
/// T1: KS QH
/// T2: ## ## 5C
/// ```
impl fmt::Display for GameState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Stock: {} cards   Waste:", self.stock.len())?;
        if self.waste.is_empty() {
            write!(f, " --")?;
        }
        let shown = self.waste.len().saturating_sub(3);
        if shown > 0 {
            write!(f, " ...")?;
        }
        for (i, card) in self.waste.iter().enumerate().skip(shown) {
            if i + 1 == self.waste.len() {
                write!(f, " [{card}]")?;
            } else {
                write!(f, " {card}")?;
            }
        }
        writeln!(f)?;
        write!(f, "Foundations:")?;
        for suit in Suit::ALL {
            match self.foundations.top(suit) {
                Some(card) => write!(f, " {suit}:{card}")?,
                None => write!(f, " {suit}:--")?,
            }
        }
        for (i, column) in self.tableau.iter().enumerate() {
            writeln!(f)?;
            write!(f, "T{}:", i + 1)?;
            for _ in &column.face_down {
                write!(f, " ##")?;
            }
            for card in &column.face_up {
                write!(f, " {card}")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(s: &str) -> Card {
        s.parse().unwrap()
    }

    fn cards(s: &str) -> Vec<Card> {
        s.split_whitespace().map(card).collect()
    }

    /// A won game: every card on the foundations.
    fn won() -> GameState {
        GameState::new(
            vec![],
            vec![],
            Foundations::new([13; 4]).unwrap(),
            Default::default(),
        )
        .unwrap()
    }

    #[test]
    fn won_state_is_valid_and_won() {
        assert!(won().is_won());
    }

    #[test]
    fn rejects_missing_and_duplicate_cards() {
        let missing = GameState::new(
            vec![],
            vec![],
            Foundations::new([13, 13, 13, 12]).unwrap(),
            Default::default(),
        );
        assert_eq!(missing, Err(StateError::MissingCard(card("KD"))));

        let duplicate = GameState::new(
            cards("KD AS"),
            vec![],
            Foundations::new([13, 13, 13, 12]).unwrap(),
            Default::default(),
        );
        assert_eq!(duplicate, Err(StateError::DuplicateCard(card("AS"))));
    }

    #[test]
    fn rejects_overfull_foundation() {
        assert!(matches!(
            Foundations::new([14, 0, 0, 0]),
            Err(StateError::FoundationOverflow {
                suit: Suit::Spades,
                count: 14
            })
        ));
    }

    #[test]
    fn rejects_bad_tableau() {
        let foundations = Foundations::new([13, 13, 13, 11]).unwrap();
        let mut tableau: [Column; 7] = Default::default();
        tableau[2] = Column::new(cards("QD KD"), vec![]);
        assert_eq!(
            GameState::new(vec![], vec![], foundations, tableau.clone()),
            Err(StateError::UncoveredFaceDown { column: 2 })
        );
        tableau[2] = Column::new(vec![], cards("KD QD"));
        assert_eq!(
            GameState::new(vec![], vec![], foundations, tableau),
            Err(StateError::InvalidRun { column: 2 })
        );
    }

    #[test]
    fn equality_compares_every_card_position() {
        let foundations = Foundations::new([13, 13, 13, 11]).unwrap();
        let a = GameState::new(cards("QD KD"), vec![], foundations, Default::default()).unwrap();
        let b = GameState::new(cards("KD QD"), vec![], foundations, Default::default()).unwrap();
        let c = GameState::new(cards("QD"), cards("KD"), foundations, Default::default()).unwrap();
        assert_eq!(a, a.clone());
        assert_ne!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn json_round_trip() {
        let foundations = Foundations::new([13, 12, 13, 11]).unwrap();
        let mut tableau: [Column; 7] = Default::default();
        tableau[0] = Column::new(cards("QD"), cards("KH"));
        let state = GameState::new(cards("KD"), vec![], foundations, tableau).unwrap();
        let json = serde_json::to_string(&state).unwrap();
        let back: GameState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, state);
    }

    #[test]
    fn deserializing_validates() {
        let json = r#"{"foundations":["KS","KH","KC","KD"],"stock":["AS"],"tableau":[{},{},{},{},{},{},{}]}"#;
        let err = serde_json::from_str::<GameState>(json).unwrap_err();
        assert!(
            err.to_string().contains("AS appears more than once"),
            "{err}"
        );
    }
}
