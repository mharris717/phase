//! CR 109.5 + CR 119.3: in "each opponent discards a card. For each opponent who
//! can't, you gain 4 life", "you" is the ability's controller on every pass of
//! the per-opponent instruction, not the opponent who couldn't discard.

use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const P2: PlayerId = PlayerId(2);

/// Cruel Grimnarch (Scryfall Oracle text).
const CRUEL_GRIMNARCH: &str = "Deathtouch\nWhen this creature enters, each opponent discards a card. For each opponent who can't, you gain 4 life.";

/// Life totals of P0, P1 and P2 after P0's Grimnarch resolves in a game where
/// only the opponents in `holding` have a card to discard.
fn life_after_grimnarch(holding: &[PlayerId]) -> [i32; 3] {
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let grimnarch = scenario
        .add_creature_to_hand_from_oracle(P0, "Cruel Grimnarch", 5, 5, CRUEL_GRIMNARCH)
        .id();
    for &player in holding {
        scenario.add_card_to_hand(player, "Spare Card");
    }
    let mut runner = scenario.build();
    let before = [P0, P1, P2].map(|player| runner.life(player));
    runner.cast(grimnarch).resolve();
    runner.advance_until_stack_empty();
    for &player in holding {
        assert!(
            runner.state().players[player.0 as usize].hand.is_empty(),
            "reach guard: {player:?} discarded"
        );
    }
    let after = [P0, P1, P2].map(|player| runner.life(player));
    [0, 1, 2].map(|seat| after[seat] - before[seat])
}

#[test]
fn the_controller_gains_life_for_each_opponent_who_cannot_discard() {
    assert_eq!(life_after_grimnarch(&[P2]), [4, 0, 0]);
    assert_eq!(life_after_grimnarch(&[]), [8, 0, 0]);
    assert_eq!(life_after_grimnarch(&[P1, P2]), [0, 0, 0]);
}
