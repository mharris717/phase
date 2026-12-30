//! CR 610.3 + CR 800.4a: a player who concedes takes their permanents out of the
//! game, which ends an "until this leaves the battlefield" exile they held, and
//! passing the monarchy to an opponent ends an "until an opponent becomes the
//! monarch" one (CR 726.4). A concession is not a resolution that would settle
//! the board on its own, so it returns the card itself, or, while another player
//! is answering a prompt, leaves the return to the next priority.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const P2: PlayerId = PlayerId(2);

const BANISHING_LIGHT: &str = "When this enchantment enters, exile target nonland permanent an opponent controls until this enchantment leaves the battlefield.";

const PALACE_JAILER: &str = "When this creature enters, you become the monarch.\nWhen this creature enters, exile target creature an opponent controls until an opponent becomes the monarch.";

/// P0 casts `exiler`, which exiles P1's only creature.
fn exile_with(exiler: &str, oracle: &str) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let source = if exiler == "Palace Jailer" {
        scenario
            .add_creature_to_hand_from_oracle(P0, exiler, 2, 2, oracle)
            .id()
    } else {
        scenario
            .add_enchantment_to_hand_from_oracle(P0, exiler, oracle)
            .id()
    };
    let victim = scenario
        .add_creature_from_oracle(
            P1,
            "Victim",
            3,
            3,
            "When this creature enters, you gain 3 life.",
        )
        .id();
    let mut runner = scenario.build();
    runner.cast(source).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(
        runner.state().objects[&victim].zone,
        Zone::Exile,
        "reach guard: {exiler} exiled the creature"
    );
    (runner, victim)
}

fn concede(runner: &mut GameRunner, player: PlayerId) {
    runner
        .act(GameAction::Concede { player_id: player })
        .expect("the player concedes");
    assert!(
        runner.state().players[player.0 as usize].is_eliminated,
        "reach guard: the player left the game"
    );
    runner.advance_until_stack_empty();
}

#[test]
fn conceding_returns_what_the_players_banishing_light_exiled() {
    let (mut runner, victim) = exile_with("Banishing Light", BANISHING_LIGHT);
    let life_before = runner.life(P1);

    concede(&mut runner, P0);

    assert_eq!(runner.state().objects[&victim].zone, Zone::Battlefield);
    assert_eq!(
        runner.life(P1),
        life_before + 3,
        "the returned creature's enters ability triggered"
    );
}

#[test]
fn another_players_concession_leaves_the_card_exiled() {
    let (mut runner, victim) = exile_with("Banishing Light", BANISHING_LIGHT);

    concede(&mut runner, P2);

    assert_eq!(runner.state().objects[&victim].zone, Zone::Exile);
}

#[test]
fn a_conceding_monarch_returns_what_their_palace_jailer_exiled() {
    let (mut runner, victim) = exile_with("Palace Jailer", PALACE_JAILER);
    assert_eq!(runner.state().monarch, Some(P0), "reach guard");

    concede(&mut runner, P0);

    assert!(
        runner.state().monarch.is_some_and(|monarch| monarch != P0),
        "reach guard: the monarchy passed to an opponent"
    );
    assert_eq!(runner.state().objects[&victim].zone, Zone::Battlefield);
}

/// Temple Acolyte (Scryfall Oracle text).
const TEMPLE_ACOLYTE: &str = "When this creature enters, you gain 3 life.";

/// P0's `exiler` holds P1's Temple Acolyte, and P0 concedes while P1 is choosing
/// Shock's target. `prepare` alters the exiler once it is on the battlefield.
fn concede_while_p1_chooses_a_target(
    exiler: &str,
    oracle: &str,
    prepare: impl FnOnce(&mut GameRunner, ObjectId),
) {
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let source = if exiler == "Palace Jailer" {
        scenario
            .add_creature_to_hand_from_oracle(P0, exiler, 2, 2, oracle)
            .id()
    } else {
        scenario
            .add_enchantment_to_hand_from_oracle(P0, exiler, oracle)
            .id()
    };
    let victim = scenario
        .add_creature_from_oracle(P1, "Temple Acolyte", 1, 3, TEMPLE_ACOLYTE)
        .id();
    let shock = scenario
        .add_spell_to_hand_from_oracle(P1, "Shock", true, "Shock deals 2 damage to any target.")
        .id();
    let mut runner = scenario.build();
    runner.cast(source).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(
        runner.state().objects[&victim].zone,
        Zone::Exile,
        "reach guard: {exiler} exiled the creature"
    );
    prepare(&mut runner, source);
    runner.act(GameAction::PassPriority).expect("P0 passes");
    let card_id = runner.state().objects[&shock].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: shock,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("P1 starts casting");
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::TargetSelection { .. }
        ),
        "reach guard: P1 is choosing a target"
    );
    let life_before = runner.life(P1);

    runner
        .act(GameAction::Concede { player_id: P0 })
        .expect("P0 concedes");

    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::TargetSelection { .. }
        ),
        "P1 is still choosing a target"
    );
    runner
        .act(GameAction::SelectTargets {
            targets: vec![TargetRef::Player(P2)],
        })
        .expect("the target settles");
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&victim].zone, Zone::Battlefield);
    assert_eq!(
        runner.life(P1),
        life_before + 3,
        "the returned creature's enters ability triggered once"
    );
}

#[test]
fn conceding_during_another_players_target_choice_keeps_the_prompt() {
    concede_while_p1_chooses_a_target("Banishing Light", BANISHING_LIGHT, |_, _| {});
}

#[test]
fn a_conceding_monarchs_return_waits_for_another_players_prompt() {
    concede_while_p1_chooses_a_target("Palace Jailer", PALACE_JAILER, |_, _| {});
}

#[test]
fn a_token_sources_return_waits_for_another_players_prompt() {
    concede_while_p1_chooses_a_target("Banishing Light", BANISHING_LIGHT, |runner, light| {
        runner
            .state_mut()
            .objects
            .get_mut(&light)
            .expect("the source")
            .is_token = true;
    });
}

#[test]
fn a_controlled_but_unowned_sources_return_waits_for_another_players_prompt() {
    concede_while_p1_chooses_a_target("Banishing Light", BANISHING_LIGHT, |runner, light| {
        // P0 controls a Light that P2 owns, so it is exiled, not removed.
        let object = runner
            .state_mut()
            .objects
            .get_mut(&light)
            .expect("the source");
        object.owner = P2;
        object.base_controller = Some(P0);
    });
}

/// P0's Banishing Light holds `victim`.
fn light_holding(victim_name: &str, victim_oracle: &str) -> (GameScenario, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let light = scenario
        .add_enchantment_to_hand_from_oracle(P0, "Banishing Light", BANISHING_LIGHT)
        .id();
    let victim = scenario
        .add_creature_from_oracle(P1, victim_name, 3, 3, victim_oracle)
        .id();
    (scenario, light, victim)
}

#[test]
fn a_returned_card_is_back_before_a_departure_trigger_chooses() {
    let (mut scenario, light, victim) = light_holding("Temple Acolyte", TEMPLE_ACOLYTE);
    scenario.add_creature_from_oracle(
        P1,
        "Custodi Lich",
        4,
        2,
        "Whenever you become the monarch, target player sacrifices a creature of their choice.",
    );
    let mut runner = scenario.build();
    runner.cast(light).target_object(victim).resolve();
    runner.advance_until_stack_empty();
    runner.state_mut().monarch = Some(P0);

    runner
        .act(GameAction::Concede { player_id: P0 })
        .expect("P0 concedes");

    assert_eq!(runner.state().monarch, Some(P1), "reach guard");
    assert!(
        !matches!(runner.state().waiting_for, WaitingFor::Priority { .. }),
        "reach guard: the Lich is choosing its target"
    );
    assert_eq!(runner.state().objects[&victim].zone, Zone::Battlefield);
}

#[test]
fn a_return_that_asks_its_owner_a_question_resumes() {
    let (scenario, light, victim) = light_holding(
        "Adaptive Automaton",
        "As Adaptive Automaton enters, choose a creature type.\nAdaptive Automaton is the chosen type in addition to its other types.\nOther creatures you control of the chosen type get +1/+1.",
    );
    let mut runner = scenario.build();
    runner.cast(light).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(
        runner.state().objects[&victim].zone,
        Zone::Exile,
        "reach guard"
    );

    runner
        .act(GameAction::Concede { player_id: P0 })
        .expect("P0 concedes");
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::NamedChoice { player, .. } if player == P1
        ),
        "P1 chooses a creature type, got {:?}",
        runner.state().waiting_for
    );
    runner
        .act(GameAction::ChooseOption {
            choice: "Elf".to_string(),
        })
        .expect("P1 answers");

    assert_eq!(runner.state().objects[&victim].zone, Zone::Battlefield);
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));
}

#[test]
fn a_question_from_one_return_does_not_lose_the_next() {
    let (mut scenario, light, victim) = light_holding(
        "Adaptive Automaton",
        "As Adaptive Automaton enters, choose a creature type.\nAdaptive Automaton is the chosen type in addition to its other types.\nOther creatures you control of the chosen type get +1/+1.",
    );
    // Tidehollow Sculler's enters ability: its card returns to a hand, so it is
    // a second return after the Light's return to the battlefield.
    let sculler = scenario
        .add_creature_to_hand_from_oracle(
            P0,
            "Tidehollow Sculler",
            2,
            2,
            "When this creature enters, target opponent reveals their hand and you choose a nonland card from it. Exile that card until this creature leaves the battlefield.",
        )
        .id();
    let held = scenario.add_creature_to_hand(P2, "Held Card", 1, 1).id();
    let mut runner = scenario.build();
    runner.cast(light).resolve();
    runner.advance_until_stack_empty();
    runner.cast(sculler).target_player(P2).resolve();
    runner.advance_until_stack_empty();
    if matches!(runner.state().waiting_for, WaitingFor::RevealChoice { .. }) {
        runner
            .act(GameAction::SelectCards { cards: vec![held] })
            .expect("P0 chooses the card");
    }
    assert_eq!(
        runner.state().objects[&victim].zone,
        Zone::Exile,
        "reach guard"
    );
    assert_eq!(
        runner.state().objects[&held].zone,
        Zone::Exile,
        "reach guard"
    );

    runner
        .act(GameAction::Concede { player_id: P0 })
        .expect("P0 concedes");
    assert!(
        matches!(runner.state().waiting_for, WaitingFor::NamedChoice { .. }),
        "reach guard: the Automaton asks, got {:?}",
        runner.state().waiting_for
    );
    runner
        .act(GameAction::ChooseOption {
            choice: "Elf".to_string(),
        })
        .expect("P1 answers");

    assert_eq!(runner.state().objects[&victim].zone, Zone::Battlefield);
    assert_eq!(runner.state().objects[&held].zone, Zone::Hand);
}
