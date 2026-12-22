//! Recorded games: a starting position plus the moves played from it.
//!
//! Records are stored as JSON:
//!
//! ```json
//! {
//!   "version": 1,
//!   "rules": { "draw": 1 },
//!   "seed": 42,
//!   "initial": {
//!     "stock": ["9C", "..."],
//!     "waste": [],
//!     "foundations": [],
//!     "tableau": [ { "down": [], "up": ["KS"] }, "..." ]
//!   },
//!   "moves": ["draw", "W-T3", "T2-F", "T1-T4x3"]
//! }
//! ```
//!
//! `seed` is informational and optional; `initial` is authoritative. A file
//! holding just a bare game state (the `initial` object on its own) is also
//! accepted and loads as a record with no moves under the default rules.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{RecordError, ReplayError};
use crate::moves::Move;
use crate::rules::Rules;
use crate::state::GameState;

/// The newest file format version this library reads and the one it writes.
pub const FORMAT_VERSION: u32 = 1;

/// A game: rules, starting position and the moves played.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameRecord {
    /// File format version.
    pub version: u32,
    /// The rule variant the game is played under.
    #[serde(default)]
    pub rules: Rules,
    /// The seed the initial deal was shuffled from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// The starting position.
    pub initial: GameState,
    /// The moves played, in order.
    #[serde(default)]
    pub moves: Vec<Move>,
}

/// The result of replaying a record: every state reached, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replay {
    /// `states[0]` is the initial state; `states[i]` is the state after the
    /// first `i` moves. If replay stopped at an illegal move, this holds the
    /// states up to (not including) it.
    pub states: Vec<GameState>,
    /// The first illegal move, if any.
    pub error: Option<ReplayError>,
}

impl GameRecord {
    /// A record of a game with no moves yet.
    #[must_use]
    pub fn new(rules: Rules, initial: GameState, seed: Option<u64>) -> GameRecord {
        GameRecord {
            version: FORMAT_VERSION,
            rules,
            seed,
            initial,
            moves: Vec::new(),
        }
    }

    /// A record of a new game dealt from `seed`.
    #[must_use]
    pub fn new_game(rules: Rules, seed: u64) -> GameRecord {
        GameRecord::new(rules, GameState::new_game(seed), Some(seed))
    }

    /// Plays every move from the initial state, stopping at the first illegal
    /// one.
    #[must_use]
    pub fn replay(&self) -> Replay {
        let mut states = Vec::with_capacity(self.moves.len() + 1);
        states.push(self.initial.clone());
        for (index, &mv) in self.moves.iter().enumerate() {
            let current = states.last().expect("states is never empty");
            match current.after(mv, &self.rules) {
                Ok(next) => states.push(next),
                Err(reason) => {
                    return Replay {
                        states,
                        error: Some(ReplayError { index, mv, reason }),
                    };
                }
            }
        }
        Replay {
            states,
            error: None,
        }
    }

    /// The state after all moves, or the first illegal move.
    pub fn final_state(&self) -> Result<GameState, ReplayError> {
        let mut state = self.initial.clone();
        for (index, &mv) in self.moves.iter().enumerate() {
            state
                .apply(mv, &self.rules)
                .map_err(|reason| ReplayError { index, mv, reason })?;
        }
        Ok(state)
    }

    /// Serializes the record as pretty-printed JSON.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("game records always serialize")
    }

    /// Parses a record (or a bare game state) from JSON.
    pub fn from_json(json: &str) -> Result<GameRecord, RecordError> {
        let value: serde_json::Value = serde_json::from_str(json)?;
        let is_record = value.get("initial").is_some();
        if !is_record {
            let state: GameState = serde_json::from_value(value)?;
            return Ok(GameRecord::new(Rules::default(), state, None));
        }
        if let Some(found) = value.get("version").and_then(serde_json::Value::as_u64)
            && found > u64::from(FORMAT_VERSION)
        {
            return Err(RecordError::UnsupportedVersion {
                found: u32::try_from(found).unwrap_or(u32::MAX),
                supported: FORMAT_VERSION,
            });
        }
        Ok(serde_json::from_value(value)?)
    }

    /// Reads a record from a file.
    pub fn load(path: impl AsRef<Path>) -> Result<GameRecord, RecordError> {
        let path = path.as_ref();
        let json = std::fs::read_to_string(path).map_err(|error| RecordError::Read {
            path: path.to_owned(),
            error,
        })?;
        GameRecord::from_json(&json)
    }

    /// Writes the record to a file, replacing it if it exists.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), RecordError> {
        let path = path.as_ref();
        let mut json = self.to_json();
        json.push('\n');
        std::fs::write(path, json).map_err(|error| RecordError::Write {
            path: path.to_owned(),
            error,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::DrawMode;

    /// Plays the first legal non-stock move when there is one, otherwise
    /// draws or recycles. Deterministic, so it makes a good fixture.
    fn play_some_moves(record: &mut GameRecord, n: usize) {
        let mut state = record.initial.clone();
        for _ in 0..n {
            let moves = state.legal_moves(&record.rules);
            let Some(&mv) = moves
                .iter()
                .find(|m| !matches!(m, Move::Draw | Move::Recycle))
                .or_else(|| moves.first())
            else {
                break;
            };
            state.apply(mv, &record.rules).unwrap();
            record.moves.push(mv);
        }
    }

    #[test]
    fn json_round_trip_preserves_record() {
        let mut record = GameRecord::new_game(
            Rules {
                draw: DrawMode::Three,
            },
            7,
        );
        play_some_moves(&mut record, 30);
        assert!(!record.moves.is_empty());
        let back = GameRecord::from_json(&record.to_json()).unwrap();
        assert_eq!(back, record);
        assert_eq!(back.final_state().unwrap(), record.final_state().unwrap());
    }

    #[test]
    fn replay_yields_one_state_per_move() {
        let mut record = GameRecord::new_game(Rules::default(), 1);
        play_some_moves(&mut record, 20);
        let replay = record.replay();
        assert!(replay.error.is_none());
        assert_eq!(replay.states.len(), record.moves.len() + 1);
        assert_eq!(replay.states[0], record.initial);
        assert_eq!(replay.states.last(), Some(&record.final_state().unwrap()));
    }

    #[test]
    fn replay_stops_at_illegal_move() {
        let mut record = GameRecord::new_game(Rules::default(), 1);
        record.moves = vec![Move::Draw, Move::Recycle, Move::Draw];
        let replay = record.replay();
        assert_eq!(replay.states.len(), 2);
        let error = replay.error.unwrap();
        assert_eq!(error.index, 1);
        assert_eq!(error.mv, Move::Recycle);
        assert!(record.final_state().is_err());
    }

    #[test]
    fn loads_bare_state() {
        let state = GameState::new_game(5);
        let json = serde_json::to_string(&state).unwrap();
        let record = GameRecord::from_json(&json).unwrap();
        assert_eq!(record.initial, state);
        assert!(record.moves.is_empty());
        assert_eq!(record.rules, Rules::default());
    }

    #[test]
    fn rejects_newer_versions() {
        let mut record = GameRecord::new_game(Rules::default(), 1);
        record.version = FORMAT_VERSION + 1;
        assert!(matches!(
            GameRecord::from_json(&record.to_json()),
            Err(RecordError::UnsupportedVersion { .. })
        ));
    }

    #[test]
    fn rejects_invalid_initial_state() {
        let record = GameRecord::new_game(Rules::default(), 1);
        let json = record.to_json().replacen("\"KS\"", "\"AS\"", 1);
        let err = GameRecord::from_json(&json).unwrap_err();
        assert!(err.to_string().contains("more than once"), "{err}");
    }

    #[test]
    fn save_and_load() {
        let dir = std::env::temp_dir().join(format!("solitaire-core-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("game.json");
        let mut record = GameRecord::new_game(Rules::default(), 99);
        play_some_moves(&mut record, 10);
        record.save(&path).unwrap();
        assert_eq!(GameRecord::load(&path).unwrap(), record);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
