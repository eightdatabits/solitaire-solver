//! The example game files in `examples/` load, replay and behave as described.

use solitaire_core::{DrawMode, GameRecord, Move, Rules};

const WON_DRAW1: &str = include_str!("../../../examples/won-draw1.json");
const WON_DRAW3: &str = include_str!("../../../examples/won-draw3.json");
const ENDGAME_STATE: &str = include_str!("../../../examples/endgame-state.json");

#[test]
fn won_games_replay_to_a_win() {
    for (json, draw) in [(WON_DRAW1, DrawMode::One), (WON_DRAW3, DrawMode::Three)] {
        let record = GameRecord::from_json(json).unwrap();
        assert_eq!(record.rules, Rules { draw });
        let replay = record.replay();
        assert!(replay.error.is_none());
        assert!(replay.states.last().unwrap().is_won());
        // Only the last position is won.
        assert!(
            !replay.states[..replay.states.len() - 1]
                .iter()
                .any(|s| s.is_won())
        );
        // The seed reproduces the recorded deal.
        let seed = record.seed.unwrap();
        assert_eq!(
            GameRecord::new_game(record.rules, seed).initial,
            record.initial
        );
    }
}

#[test]
fn bare_state_file_loads_as_a_record_without_moves() {
    let record = GameRecord::from_json(ENDGAME_STATE).unwrap();
    assert!(record.moves.is_empty());
    assert_eq!(record.initial.foundations().total(), 34);
    assert!(
        record
            .initial
            .legal_moves(&record.rules)
            .contains(&Move::WasteToFoundation)
    );
}

#[test]
fn files_round_trip_through_the_serializer() {
    for json in [WON_DRAW1, WON_DRAW3] {
        let record = GameRecord::from_json(json).unwrap();
        assert_eq!(GameRecord::from_json(&record.to_json()).unwrap(), record);
    }
}
