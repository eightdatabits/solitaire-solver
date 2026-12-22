//! Playing cards: suits, ranks and their textual notation.
//!
//! Cards use a compact two-character notation: a rank (`A`, `2`–`9`, `T`, `J`,
//! `Q`, `K`) followed by a suit letter (`S`, `H`, `C`, `D`). For example `AS`
//! is the ace of spades and `TH` is the ten of hearts. When parsing, `10` is
//! accepted for ten, letters are case-insensitive and the suit symbols
//! `♠ ♥ ♣ ♦` are accepted in place of suit letters.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::ParseCardError;

/// The color of a suit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Color {
    /// Hearts and diamonds.
    Red,
    /// Spades and clubs.
    Black,
}

/// One of the four French suits.
///
/// The declaration order (spades, hearts, clubs, diamonds) alternates colors
/// and is the order foundations are displayed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Suit {
    /// ♠
    Spades,
    /// ♥
    Hearts,
    /// ♣
    Clubs,
    /// ♦
    Diamonds,
}

impl Suit {
    /// All suits, in index order.
    pub const ALL: [Suit; 4] = [Suit::Spades, Suit::Hearts, Suit::Clubs, Suit::Diamonds];

    /// A dense index in `0..4`, matching the position in [`Suit::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The color of this suit.
    #[must_use]
    pub const fn color(self) -> Color {
        match self {
            Suit::Spades | Suit::Clubs => Color::Black,
            Suit::Hearts | Suit::Diamonds => Color::Red,
        }
    }

    /// The ASCII letter used in card notation (`S`, `H`, `C` or `D`).
    #[must_use]
    pub const fn letter(self) -> char {
        match self {
            Suit::Spades => 'S',
            Suit::Hearts => 'H',
            Suit::Clubs => 'C',
            Suit::Diamonds => 'D',
        }
    }

    /// The Unicode suit symbol (`♠`, `♥`, `♣` or `♦`).
    #[must_use]
    pub const fn symbol(self) -> char {
        match self {
            Suit::Spades => '♠',
            Suit::Hearts => '♥',
            Suit::Clubs => '♣',
            Suit::Diamonds => '♦',
        }
    }

    /// Parses a suit from its letter (either case) or its symbol.
    #[must_use]
    pub fn from_char(c: char) -> Option<Suit> {
        match c {
            'S' | 's' | '♠' | '♤' => Some(Suit::Spades),
            'H' | 'h' | '♥' | '♡' => Some(Suit::Hearts),
            'C' | 'c' | '♣' | '♧' => Some(Suit::Clubs),
            'D' | 'd' | '♦' | '♢' => Some(Suit::Diamonds),
            _ => None,
        }
    }
}

impl fmt::Display for Suit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.letter())
    }
}

/// A card rank, from ace (low) to king (high).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Rank {
    Ace = 1,
    Two,
    Three,
    Four,
    Five,
    Six,
    Seven,
    Eight,
    Nine,
    Ten,
    Jack,
    Queen,
    King,
}

impl Rank {
    /// All ranks from ace to king.
    pub const ALL: [Rank; 13] = [
        Rank::Ace,
        Rank::Two,
        Rank::Three,
        Rank::Four,
        Rank::Five,
        Rank::Six,
        Rank::Seven,
        Rank::Eight,
        Rank::Nine,
        Rank::Ten,
        Rank::Jack,
        Rank::Queen,
        Rank::King,
    ];

    /// The numeric value of the rank (ace = 1, king = 13).
    #[must_use]
    pub const fn value(self) -> u8 {
        self as u8
    }

    /// The rank with the given numeric value, if it is in `1..=13`.
    #[must_use]
    pub const fn from_value(value: u8) -> Option<Rank> {
        if value >= 1 && value <= 13 {
            Some(Rank::ALL[value as usize - 1])
        } else {
            None
        }
    }

    /// The next higher rank, or `None` for a king.
    #[must_use]
    pub const fn next(self) -> Option<Rank> {
        Rank::from_value(self.value() + 1)
    }

    /// The next lower rank, or `None` for an ace.
    #[must_use]
    pub const fn prev(self) -> Option<Rank> {
        Rank::from_value(self.value() - 1)
    }

    /// The single-character notation (`A`, `2`–`9`, `T`, `J`, `Q`, `K`).
    #[must_use]
    pub const fn symbol(self) -> char {
        match self {
            Rank::Ace => 'A',
            Rank::Two => '2',
            Rank::Three => '3',
            Rank::Four => '4',
            Rank::Five => '5',
            Rank::Six => '6',
            Rank::Seven => '7',
            Rank::Eight => '8',
            Rank::Nine => '9',
            Rank::Ten => 'T',
            Rank::Jack => 'J',
            Rank::Queen => 'Q',
            Rank::King => 'K',
        }
    }

    /// A human-friendly label, using `10` rather than `T` for ten.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Rank::Ace => "A",
            Rank::Two => "2",
            Rank::Three => "3",
            Rank::Four => "4",
            Rank::Five => "5",
            Rank::Six => "6",
            Rank::Seven => "7",
            Rank::Eight => "8",
            Rank::Nine => "9",
            Rank::Ten => "10",
            Rank::Jack => "J",
            Rank::Queen => "Q",
            Rank::King => "K",
        }
    }

    fn parse(s: &str) -> Option<Rank> {
        if s == "10" {
            return Some(Rank::Ten);
        }
        let mut chars = s.chars();
        let c = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        Some(match c.to_ascii_uppercase() {
            'A' | '1' => Rank::Ace,
            '2' => Rank::Two,
            '3' => Rank::Three,
            '4' => Rank::Four,
            '5' => Rank::Five,
            '6' => Rank::Six,
            '7' => Rank::Seven,
            '8' => Rank::Eight,
            '9' => Rank::Nine,
            'T' => Rank::Ten,
            'J' => Rank::Jack,
            'Q' => Rank::Queen,
            'K' => Rank::King,
            _ => return None,
        })
    }
}

impl fmt::Display for Rank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.symbol())
    }
}

/// A playing card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Card {
    pub suit: Suit,
    pub rank: Rank,
}

impl Card {
    /// Creates a card.
    #[must_use]
    pub const fn new(rank: Rank, suit: Suit) -> Card {
        Card { suit, rank }
    }

    /// The color of the card's suit.
    #[must_use]
    pub const fn color(self) -> Color {
        self.suit.color()
    }

    /// A dense index in `0..52`, unique per card.
    #[must_use]
    pub const fn index(self) -> usize {
        self.suit.index() * 13 + (self.rank.value() as usize - 1)
    }

    /// Whether this card may be placed on `other` in a tableau column: it must
    /// be one rank lower and of the opposite color.
    #[must_use]
    pub fn builds_on(self, other: Card) -> bool {
        self.color() != other.color() && self.rank.next() == Some(other.rank)
    }

    /// An iterator over the 52 cards of a standard deck, grouped by suit in
    /// [`Suit::ALL`] order and by rank within each suit.
    pub fn deck() -> impl Iterator<Item = Card> {
        Suit::ALL
            .into_iter()
            .flat_map(|suit| Rank::ALL.into_iter().map(move |rank| Card::new(rank, suit)))
    }
}

impl fmt::Display for Card {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.rank.symbol(), self.suit.letter())
    }
}

impl FromStr for Card {
    type Err = ParseCardError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        let invalid = || ParseCardError(s.to_owned());
        let suit_char = s.chars().next_back().ok_or_else(invalid)?;
        let suit = Suit::from_char(suit_char).ok_or_else(invalid)?;
        let rank_str = &s[..s.len() - suit_char.len_utf8()];
        let rank = Rank::parse(rank_str).ok_or_else(invalid)?;
        Ok(Card::new(rank, suit))
    }
}

impl Serialize for Card {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Card {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deck_has_52_unique_cards_with_dense_indices() {
        let mut seen = [false; 52];
        for card in Card::deck() {
            assert!(!seen[card.index()], "duplicate index for {card}");
            seen[card.index()] = true;
        }
        assert!(seen.iter().all(|&s| s));
    }

    #[test]
    fn card_notation_round_trips() {
        for card in Card::deck() {
            let text = card.to_string();
            assert_eq!(text.parse::<Card>().unwrap(), card);
        }
    }

    #[test]
    fn parses_alternative_notations() {
        let ten_hearts = Card::new(Rank::Ten, Suit::Hearts);
        assert_eq!("10H".parse::<Card>().unwrap(), ten_hearts);
        assert_eq!("th".parse::<Card>().unwrap(), ten_hearts);
        assert_eq!("10♥".parse::<Card>().unwrap(), ten_hearts);
        assert_eq!(
            " a♠ ".parse::<Card>().unwrap(),
            Card::new(Rank::Ace, Suit::Spades)
        );
    }

    #[test]
    fn rejects_invalid_cards() {
        for text in ["", "X", "AX", "11H", "0S", "KK", "ASS", "♠"] {
            assert!(text.parse::<Card>().is_err(), "{text:?} should not parse");
        }
    }

    #[test]
    fn building_requires_alternating_color_and_descending_rank() {
        let nine_red = Card::new(Rank::Nine, Suit::Hearts);
        let ten_black = Card::new(Rank::Ten, Suit::Spades);
        let ten_red = Card::new(Rank::Ten, Suit::Diamonds);
        let jack_black = Card::new(Rank::Jack, Suit::Clubs);
        assert!(nine_red.builds_on(ten_black));
        assert!(!nine_red.builds_on(ten_red));
        assert!(!nine_red.builds_on(jack_black));
        assert!(!ten_black.builds_on(nine_red));
    }

    #[test]
    fn serializes_as_string() {
        let card = Card::new(Rank::Queen, Suit::Clubs);
        assert_eq!(serde_json::to_string(&card).unwrap(), "\"QC\"");
        assert_eq!(serde_json::from_str::<Card>("\"QC\"").unwrap(), card);
    }
}
