//! CR 608.2c + CR 110.4: "unless they sacrifice another nonland permanent" on an instant or
//! sorcery with a target means another than that target, because an instant or sorcery is
//! never a permanent (Torment of Venom). On Apocalypse Demon and Demonlord of Ashmouth,
//! "another" still excludes the Demon itself.

use engine::game::effects::attach::attach_to;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::AbilityCost;
use engine::types::actions::{GameAction, UnlessCostBranch};
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const TORMENT_OF_VENOM: &str = "Put three -1/-1 counters on target creature. Its controller loses 3 life unless they sacrifice another nonland permanent of their choice or discard a card.";
const FLIGHT: &str = "Enchant creature\nEnchanted creature has flying.";
const APOCALYPSE_DEMON: &str = "Flying\nApocalypse Demon's power and toughness are each equal to the number of cards in your graveyard.\nAt the beginning of your upkeep, tap this creature unless you sacrifice another creature.";

const DEMONLORD_OF_ASHMOUTH: &str = "Flying\nWhen this creature enters, exile it unless you sacrifice another creature.\nUndying (When this creature dies, if it had no +1/+1 counters on it, return it to the battlefield under its owner's control with a +1/+1 counter on it.)";
const CLOUDSHIFT: &str =
    "Exile target creature you control, then return that card to the battlefield under your control.";

/// P0's main phase with Torment of Venom in P0's hand.
fn torment_scenario() -> (GameScenario, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let torment = scenario
        .add_spell_to_hand_from_oracle(P0, "Torment of Venom", true, TORMENT_OF_VENOM)
        .with_mana_cost(ManaCost::zero())
        .id();
    (scenario, torment)
}

/// Resolves Torment of Venom on `target`; `payer` is asked and picks the sacrifice branch.
fn torment_and_choose_sacrifice(
    runner: &mut GameRunner,
    torment: ObjectId,
    target: ObjectId,
    payer: PlayerId,
) {
    runner.cast(torment).target_object(target).commit();
    runner.advance_until_stack_empty();
    let WaitingFor::UnlessPaymentChooseCost { player, costs, .. } = &runner.state().waiting_for
    else {
        panic!("no unless choice: {:?}", runner.state().waiting_for);
    };
    assert_eq!(*player, payer, "the target's controller pays");
    let index = costs
        .iter()
        .position(|cost| matches!(cost, AbilityCost::Sacrifice(_)))
        .expect("the sacrifice branch is listed");
    runner
        .act(GameAction::ChooseUnlessCostBranch {
            choice: UnlessCostBranch::Pay { index },
        })
        .expect("the sacrifice branch is accepted");
}

/// The permanents `payer` may sacrifice at the current prompt.
fn sacrifice_offer(runner: &GameRunner, payer: PlayerId) -> Vec<ObjectId> {
    let WaitingFor::WardSacrificeChoice {
        player, permanents, ..
    } = &runner.state().waiting_for
    else {
        panic!("no sacrifice choice: {:?}", runner.state().waiting_for);
    };
    assert_eq!(*player, payer);
    permanents.clone()
}

fn sacrifice(runner: &mut GameRunner, permanent: ObjectId) {
    runner
        .act(GameAction::SelectCards {
            cards: vec![permanent],
        })
        .expect("the sacrifice is accepted");
    assert_settled(runner);
}

fn assert_settled(runner: &GameRunner) {
    assert!(runner.state().stack.is_empty());
    assert!(
        matches!(runner.state().waiting_for, WaitingFor::Priority { .. }),
        "not settled: {:?}",
        runner.state().waiting_for
    );
}

fn zone(runner: &GameRunner, object: ObjectId) -> Zone {
    runner.state().objects[&object].zone
}

#[test]
fn torment_of_venom_does_not_accept_its_target_as_another_permanent() {
    let (mut scenario, torment) = torment_scenario();
    let target = scenario.add_creature(P1, "Target Wall", 0, 7).id();
    let other = scenario.add_creature(P1, "Other Bear", 2, 2).id();
    scenario.add_basic_land(P1, ManaColor::Black);
    let mut runner = scenario.build();

    torment_and_choose_sacrifice(&mut runner, torment, target, P1);
    assert_eq!(sacrifice_offer(&runner, P1), [other]);
    assert!(
        runner
            .act(GameAction::SelectCards {
                cards: vec![target],
            })
            .is_err(),
        "the target is not another permanent"
    );

    sacrifice(&mut runner, other);
    assert_eq!(zone(&runner, other), Zone::Graveyard);
    assert_eq!(zone(&runner, target), Zone::Battlefield);
    assert_eq!(
        runner.state().objects[&target]
            .counters(Reader::Outside)
            .get(&CounterType::Minus1Minus1),
        Some(&3)
    );
    assert_eq!(runner.life(P1), 20);
}

/// CR 118.3: with no other nonland permanent, the sacrifice can't be paid.
#[test]
fn torment_of_venom_costs_life_when_the_target_is_the_only_nonland_permanent() {
    let (mut scenario, torment) = torment_scenario();
    let target = scenario.add_creature(P1, "Target Wall", 0, 7).id();
    let land = scenario.add_basic_land(P1, ManaColor::Black);
    let mut runner = scenario.build();

    // The generic prompt still lists a branch with an empty pool (CR 608.2d gap, not fixed
    // here). When it stops, replace this guard with "no Sacrifice branch is offered".
    torment_and_choose_sacrifice(&mut runner, torment, target, P1);

    assert_settled(&runner);
    assert_eq!(runner.life(P1), 17);
    assert_eq!(zone(&runner, target), Zone::Battlefield);
    assert_eq!(zone(&runner, land), Zone::Battlefield);
}

#[test]
fn torment_of_venom_on_the_casters_own_creature_offers_the_casters_others() {
    let (mut scenario, torment) = torment_scenario();
    let target = scenario.add_creature(P0, "Target Wall", 0, 7).id();
    let other = scenario.add_creature(P0, "Other Bear", 2, 2).id();
    let opposing = scenario.add_creature(P1, "Opposing Bear", 2, 2).id();
    let mut runner = scenario.build();

    torment_and_choose_sacrifice(&mut runner, torment, target, P0);
    assert_eq!(sacrifice_offer(&runner, P0), [other]);

    sacrifice(&mut runner, other);
    assert_eq!(zone(&runner, target), Zone::Battlefield);
    assert_eq!(zone(&runner, opposing), Zone::Battlefield);
    assert_eq!(runner.life(P0), 20);
}

/// CR 704.4: a target with 0 or less toughness is still on the battlefield during the
/// resolution, so an Aura attached to it can be sacrificed.
#[test]
fn torment_of_venom_accepts_an_aura_on_the_dying_target() {
    let (mut scenario, torment) = torment_scenario();
    let target = scenario.add_creature(P1, "Target Bear", 2, 2).id();
    let aura = scenario
        .add_enchantment_from_oracle(P1, "Flight", FLIGHT)
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["Enchant"], FLIGHT)
        .id();
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), aura, target);

    torment_and_choose_sacrifice(&mut runner, torment, target, P1);
    assert_eq!(sacrifice_offer(&runner, P1), [aura]);
    assert_eq!(zone(&runner, target), Zone::Battlefield);

    sacrifice(&mut runner, aura);
    assert_eq!(zone(&runner, aura), Zone::Graveyard);
    assert_eq!(zone(&runner, target), Zone::Graveyard);
    assert_eq!(runner.life(P1), 20);
}

#[test]
fn apocalypse_demon_still_excludes_itself() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::Untap);
    scenario.with_graveyard(P0, &["Filler A", "Filler B", "Filler C"]);
    let demon = scenario
        .add_creature(P0, "Apocalypse Demon", 0, 0)
        .with_subtypes(vec!["Demon"])
        .from_oracle_text_with_keywords(&["Flying"], APOCALYPSE_DEMON)
        .id();
    let other = scenario.add_creature(P0, "Other Bear", 2, 2).id();
    let mut runner = scenario.build();
    runner.advance_to_upkeep();
    runner.advance_until_stack_empty();

    runner
        .act(GameAction::PayUnlessCost { pay: true })
        .expect("P0 chooses to pay");
    assert_eq!(sacrifice_offer(&runner, P0), [other]);

    sacrifice(&mut runner, other);
    assert_eq!(zone(&runner, other), Zone::Graveyard);
    assert_eq!(zone(&runner, demon), Zone::Battlefield);
    assert!(!runner.state().objects[&demon].tapped);
}

/// CR 400.7: a Demonlord that left and came back is another creature than the one whose
/// trigger is still on the stack.
#[test]
fn demonlord_of_ashmouth_returned_is_another_creature_to_its_old_trigger() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let demonlord = scenario
        .add_creature_to_hand(P0, "Demonlord of Ashmouth", 5, 4)
        .with_subtypes(vec!["Demon"])
        .with_mana_cost(ManaCost::zero())
        .from_oracle_text_with_keywords(&["Flying", "Undying"], DEMONLORD_OF_ASHMOUTH)
        .id();
    let cloudshift = scenario
        .add_spell_to_hand_from_oracle(P0, "Cloudshift", true, CLOUDSHIFT)
        .with_mana_cost(ManaCost::zero())
        .id();
    let other = scenario.add_creature(P0, "Other Bear", 2, 2).id();
    let mut runner = scenario.build();
    runner.cast(demonlord).commit();
    runner.pass_both_players();
    assert_eq!(runner.state().stack.len(), 1, "the first trigger waits");
    runner.cast(cloudshift).target_object(demonlord).commit();
    runner.pass_both_players();
    assert_eq!(runner.state().stack.len(), 2, "the return triggers again");

    // The new trigger resolves first. It is about the returned Demonlord.
    runner.pass_both_players();
    runner
        .act(GameAction::PayUnlessCost { pay: true })
        .expect("P0 chooses to pay");
    assert_eq!(sacrifice_offer(&runner, P0), [other]);
    runner
        .act(GameAction::SelectCards { cards: vec![other] })
        .expect("the sacrifice is accepted");

    runner.pass_both_players();
    runner
        .act(GameAction::PayUnlessCost { pay: true })
        .expect("P0 chooses to pay");
    assert_eq!(sacrifice_offer(&runner, P0), [demonlord]);
}
