//! "Clash with an opponent. ... that player ..." names the opponent chosen for the clash.
//!
//! CR 701.30b: "Clash with an opponent" means "Choose an opponent. You and that opponent each
//! clash." CR 608.2c: "that player" later in the same effect is that opponent.
//!
//! Captivating Glance: "If you don't win the clash, the other player gains control of the enchanted
//! creature (even if that player didn't win the clash either)." (2007-10-01)

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::format::FormatConfig;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

const POLLEN_LULLABY: &str = "Prevent all combat damage that would be dealt this turn. Clash with an opponent. If you win, creatures that player controls don't untap during the player's next untap step. (Each clashing player reveals the top card of their library, then puts that card on their choice of the top or bottom. A player wins if their card had a greater mana value.)";
const CAPTIVATING_GLANCE: &str = "Enchant creature\nAt the beginning of your end step, clash with an opponent. If you win, gain control of enchanted creature. Otherwise, that player gains control of enchanted creature. (Each clashing player reveals the top card of their library, then puts that card on their choice of the top or bottom. A player wins if their card had a greater mana value.)";
const PULLING_TEETH: &str = "Clash with an opponent. If you win, target player discards two cards. Otherwise, that player discards a card. (Each clashing player reveals the top card of their library, then puts that card on their choice of the top or bottom. A player wins if their card had a greater mana value.)";
const SEEDBORN_MUSE: &str =
    "Untap all permanents you control during each other player's untap step.";

/// Every player's library is spells of the given mana value, so its top card always reveals it.
fn libraries(scenario: &mut GameScenario, mana_values: &[u32]) {
    scenario.at_phase(Phase::PreCombatMain);
    for (seat, mana_value) in mana_values.iter().enumerate() {
        for _ in 0..12 {
            scenario
                .add_spell_to_library_top(PlayerId(seat as u8), "Card", true)
                .with_mana_cost(ManaCost::generic(*mana_value));
        }
    }
}

/// The prompts of one clash: an opponent is chosen, then each player places their card.
const ONE_CLASH: (usize, usize) = (1, 2);

/// Plays on, with no attacks, clashing with `opponent`, until `done`. Counts the two kinds of clash
/// prompt.
fn play_until(
    runner: &mut GameRunner,
    opponent: PlayerId,
    done: impl Fn(&GameRunner) -> bool,
) -> (usize, usize) {
    let (mut chosen, mut placed) = (0, 0);
    for _ in 0..600 {
        let action = match &runner.state().waiting_for {
            WaitingFor::Priority { .. } if done(runner) => return (chosen, placed),
            WaitingFor::Priority { .. } => {
                runner.pass_holding_team().unwrap();
                continue;
            }
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).unwrap();
                continue;
            }
            WaitingFor::ClashChooseOpponent { .. } => {
                chosen += 1;
                GameAction::ChooseClashOpponent { opponent }
            }
            WaitingFor::ClashCardPlacement { .. } => {
                placed += 1;
                GameAction::ChooseTopOrBottom { top: true }
            }
            WaitingFor::DiscardChoice { cards, .. } => GameAction::SelectCards {
                cards: vec![cards[0]],
            },
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).unwrap();
    }
    panic!("never got there");
}

fn play_to_upkeep_of(runner: &mut GameRunner, player: PlayerId) {
    let start = runner.state().turn_number;
    play_until(runner, player, |runner| {
        let state = runner.state();
        state.turn_number > start && state.active_player == player && state.phase == Phase::Upkeep
    });
}

fn tapped(runner: &GameRunner, id: ObjectId) -> bool {
    runner.state().objects[&id].tapped
}

/// Pollen Lullaby in a three-player game, clashing with P2. Each player's creature starts tapped.
fn lullaby(
    mana_values: [u32; 3],
    others: impl FnOnce(&mut GameScenario),
) -> (GameRunner, Vec<ObjectId>) {
    let mut scenario = GameScenario::new_n_player(3, 42);
    libraries(&mut scenario, &mana_values);
    let bears = (0..3)
        .map(|seat| {
            scenario
                .add_creature(PlayerId(seat), "Grizzly Bears", 2, 2)
                .id()
        })
        .collect::<Vec<_>>();
    others(&mut scenario);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Pollen Lullaby", true, POLLEN_LULLABY)
        .id();
    let mut runner = scenario.build();
    for id in runner.state().battlefield.clone() {
        runner.state_mut().objects.get_mut(&id).unwrap().tapped = true;
    }
    runner.cast(spell).commit();
    let clash = play_until(&mut runner, P2, |runner| runner.state().stack.is_empty());
    assert_eq!(clash, ONE_CLASH);
    (runner, bears)
}

/// CR 611.2a: only the chosen opponent's creatures, and only in that player's next untap step.
#[test]
fn pollen_lullaby_holds_the_chosen_opponents_creatures_for_one_untap_step() {
    let (mut runner, bears) = lullaby([5, 9, 1], |_| {});
    play_to_upkeep_of(&mut runner, P1);
    assert!(!tapped(&runner, bears[1]));
    play_to_upkeep_of(&mut runner, P2);
    assert!(tapped(&runner, bears[2]));
    play_to_upkeep_of(&mut runner, P0);
    assert!(!tapped(&runner, bears[0]));
    play_to_upkeep_of(&mut runner, P2);
    assert!(!tapped(&runner, bears[2]));
}

/// CR 502.3: it names the chosen opponent's untap step. Seedborn Muse untaps P2's creature in P1's,
/// and the hold still applies in P2's own.
#[test]
fn pollen_lullaby_outlasts_seedborn_muse_untapping_in_an_earlier_untap_step() {
    let mut elves = None;
    let (mut runner, _) = lullaby([5, 9, 1], |scenario| {
        scenario.add_creature_from_oracle(P2, "Seedborn Muse", 2, 4, SEEDBORN_MUSE);
        elves = Some(
            scenario
                .add_creature_from_oracle(P2, "Llanowar Elves", 1, 1, "{T}: Add {G}.")
                .id(),
        );
    });
    let elves = elves.unwrap();
    play_to_upkeep_of(&mut runner, P1);
    assert!(!tapped(&runner, elves));
    runner.act(GameAction::PassPriority).unwrap();
    assert_eq!(
        runner.state().waiting_for,
        WaitingFor::Priority { player: P2 }
    );
    runner
        .act(GameAction::ActivateAbility {
            source_id: elves,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    assert!(tapped(&runner, elves));
    play_to_upkeep_of(&mut runner, P2);
    assert!(tapped(&runner, elves));
}

#[test]
fn pollen_lullaby_holds_nothing_without_a_win() {
    let (mut runner, bears) = lullaby([1, 9, 1], |_| {});
    play_to_upkeep_of(&mut runner, P2);
    assert!(!tapped(&runner, bears[2]));
}

/// CR 701.30b + CR 102.3: a teammate isn't an opponent to choose.
#[test]
fn a_teammate_is_not_offered_as_the_clash_opponent() {
    let mut scenario = GameScenario::new_with_format(FormatConfig::two_headed_giant(), 4, 42);
    libraries(&mut scenario, &[5, 1, 1, 1]);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Pollen Lullaby", true, POLLEN_LULLABY)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).commit();
    while matches!(runner.state().waiting_for, WaitingFor::Priority { .. }) {
        runner.pass_holding_team().unwrap();
    }
    assert!(
        matches!(&runner.state().waiting_for, WaitingFor::ClashChooseOpponent { player: P0, candidates, .. } if *candidates == [P2, P3]),
        "{:?}",
        runner.state().waiting_for
    );
}

/// Captivating Glance on P1's creature, clashing with P2 at the beginning of P0's end step.
fn glance_controller(mana_values: [u32; 3]) -> PlayerId {
    let mut scenario = GameScenario::new_n_player(3, 42);
    libraries(&mut scenario, &mana_values);
    let bear = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let glance = scenario
        .add_enchantment_to_hand_from_oracle(P0, "Captivating Glance", "")
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["Enchant"], CAPTIVATING_GLANCE)
        .id();
    let mut runner = scenario.build();
    runner.cast(glance).target_object(bear).resolve();
    let clash = play_until(&mut runner, P2, |runner| {
        runner.state().phase == Phase::End && runner.state().stack.is_empty()
    });
    assert_eq!(clash, ONE_CLASH);
    runner.state().objects[&bear].controller
}

#[test]
fn captivating_glance_gives_the_creature_to_the_chosen_opponent_unless_you_win() {
    for (mana_values, controller) in [
        ([5, 9, 1], P0),
        ([1, 9, 5], P2),
        // CR 701.30d: a tie has no winner.
        ([1, 9, 1], P2),
    ] {
        assert_eq!(
            glance_controller(mana_values),
            controller,
            "{mana_values:?}"
        );
    }
}

/// CR 608.2c: Pulling Teeth's text names "target player" after the clash, so "that player" is the
/// target.
#[test]
fn pulling_teeth_makes_the_target_discard_not_the_clash_opponent() {
    let mut scenario = GameScenario::new_n_player(3, 42);
    libraries(&mut scenario, &[1, 9, 5]);
    for player in [P1, P2] {
        for _ in 0..3 {
            scenario.add_card_to_hand(player, "Forest");
        }
    }
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Pulling Teeth", false, PULLING_TEETH)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).target_player(P1).commit();
    let clash = play_until(&mut runner, P2, |runner| runner.state().stack.is_empty());
    assert_eq!(clash, ONE_CLASH);
    assert_eq!(
        [P1, P2].map(|player| runner.state().players[usize::from(player.0)].hand.len()),
        [2, 3]
    );
}
