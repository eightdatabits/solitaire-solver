//! Shuffling and dealing new games.
//!
//! Shuffles use a small built-in PRNG (SplitMix64) rather than an external
//! crate so that a seed always produces the same deal, regardless of
//! dependency versions.

use crate::card::Card;
use crate::state::{Column, Foundations, GameState, TABLEAU_COLUMNS};

/// SplitMix64: a tiny, fast, statistically solid 64-bit generator.
#[derive(Debug, Clone)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A uniformly distributed value in `0..bound`, without modulo bias.
    fn below(&mut self, bound: u64) -> u64 {
        debug_assert!(bound > 0);
        let zone = u64::MAX - (u64::MAX % bound);
        loop {
            let x = self.next_u64();
            if x < zone {
                return x % bound;
            }
        }
    }
}

/// A full deck shuffled deterministically from `seed`. The first card is the
/// top of the deck.
#[must_use]
pub fn shuffled_deck(seed: u64) -> Vec<Card> {
    let mut deck: Vec<Card> = Card::deck().collect();
    let mut rng = SplitMix64(seed);
    // Fisher–Yates.
    for i in (1..deck.len()).rev() {
        // `i < 52`, so these conversions are lossless.
        let j = rng.below(i as u64 + 1) as usize;
        deck.swap(i, j);
    }
    deck
}

impl GameState {
    /// Deals a new game from a deck whose first card is the top.
    ///
    /// Cards are dealt in the usual Klondike pattern: row by row, left to
    /// right, with column `n` (1-based) receiving `n` cards of which only the
    /// last is face up. The remaining 24 cards form the stock, in the same
    /// order, so the card after the last one dealt is the first drawn.
    ///
    /// # Panics
    ///
    /// Panics if `deck` is not a permutation of the 52 cards.
    #[must_use]
    pub fn deal(deck: &[Card]) -> GameState {
        let mut cards = deck.iter().copied();
        let mut tableau: [Column; TABLEAU_COLUMNS] = Default::default();
        for row in 0..TABLEAU_COLUMNS {
            for (col, column) in tableau.iter_mut().enumerate().skip(row) {
                let card = cards.next().expect("deck has at least 28 cards");
                if col == row {
                    column.face_up.push(card);
                } else {
                    column.face_down.push(card);
                }
            }
        }
        let stock: Vec<Card> = cards.rev().collect();
        GameState::new(stock, Vec::new(), Foundations::default(), tableau)
            .expect("deck must contain each of the 52 cards exactly once")
    }

    /// Deals a new game shuffled from `seed`.
    #[must_use]
    pub fn new_game(seed: u64) -> GameState {
        GameState::deal(&shuffled_deck(seed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_deal() {
        assert_eq!(GameState::new_game(42), GameState::new_game(42));
        assert_ne!(GameState::new_game(42), GameState::new_game(43));
    }

    #[test]
    fn shuffle_is_stable_across_versions() {
        // Guards against accidental changes to the shuffle, which would
        // silently change every seeded deal.
        let deck = shuffled_deck(0);
        let first: Vec<String> = deck.iter().take(5).map(ToString::to_string).collect();
        assert_eq!(first, SHUFFLE_0_PREFIX);
    }

    const SHUFFLE_0_PREFIX: [&str; 5] = ["8D", "JC", "9S", "2D", "2H"];

    #[test]
    fn deal_layout() {
        let deck: Vec<Card> = Card::deck().collect();
        let state = GameState::deal(&deck);
        for (i, column) in state.tableau().iter().enumerate() {
            assert_eq!(column.face_down().len(), i);
            assert_eq!(column.face_up().len(), 1);
        }
        assert_eq!(state.stock().len(), 24);
        assert!(state.waste().is_empty());
        assert_eq!(state.foundations().total(), 0);
        // First card dealt goes face up on column 1; card 28 is first drawn.
        assert_eq!(state.tableau()[0].top(), Some(deck[0]));
        assert_eq!(state.tableau()[1].top(), Some(deck[7]));
        assert_eq!(state.stock().last(), Some(&deck[28]));
    }
}
