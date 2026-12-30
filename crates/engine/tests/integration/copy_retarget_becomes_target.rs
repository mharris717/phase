//! CR 115.7 + CR 707.10c + CR 702.21a: a permanent becomes the target of a
//! spell when a copy is put onto the stack targeting it, or when an effect
//! changes the spell's target to it.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::events::GameEvent;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::{Keyword, WardCost};
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const DESTROY: &str = "Destroy target creature.";
const COPY: &str = "Copy target instant or sorcery spell. You may choose new targets for the copy.";
const REDIRECT: &str = "Change the target of target spell with a single target.";

struct Board {
    runner: GameRunner,
    vanilla: ObjectId,
    warded: ObjectId,
    destroy: ObjectId,
    second: ObjectId,
}

/// P0 holds "destroy target creature" and `second`; P1 has a vanilla 2/2 and a
/// 2/2 with ward {2}. P0 has no mana, so a ward trigger counters.
fn board(second: &str) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let vanilla = scenario.add_creature(P1, "Vanilla", 2, 2).id();
    let warded = scenario
        .add_creature(P1, "Warded", 2, 2)
        .with_keyword(Keyword::Ward(WardCost::Mana(ManaCost::generic(2))))
        .id();
    let destroy = scenario
        .add_spell_to_hand_from_oracle(P0, "Destroy Spell", true, DESTROY)
        .id();
    let second = scenario
        .add_spell_to_hand_from_oracle(P0, "Second Spell", true, second)
        .id();
    Board {
        runner: scenario.build(),
        vanilla,
        warded,
        destroy,
        second,
    }
}

/// Pass priority and decline any ward payment until the stack is empty,
/// answering a copy retarget or retarget prompt with `new_target`.
fn drive(runner: &mut GameRunner, new_target: ObjectId) {
    for _ in 0..80 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::CopyRetarget { .. } => GameAction::ChooseTarget {
                target: Some(TargetRef::Object(new_target)),
            },
            WaitingFor::RetargetChoice { .. } => GameAction::RetargetSpell {
                new_targets: vec![Some(TargetRef::Object(new_target))],
            },
            WaitingFor::UnlessPayment { .. } => GameAction::PayUnlessCost { pay: false },
            WaitingFor::Priority { .. } if !runner.state().stack.is_empty() => {
                GameAction::PassPriority
            }
            WaitingFor::Priority { .. } => return,
            other => panic!("unexpected prompt: {other:?}"),
        };
        runner.act(action).expect("drive");
    }
    panic!("the stack did not empty");
}

#[test]
fn a_copy_retargeted_to_a_warded_creature_triggers_ward() {
    let mut b = board(COPY);
    b.runner.cast(b.destroy).target_object(b.vanilla).commit();
    b.runner.cast(b.second).target_object(b.destroy).commit();
    drive(&mut b.runner, b.warded);

    let state = b.runner.state();
    assert_eq!(
        state.objects[&b.warded].zone,
        Zone::Battlefield,
        "ward counters the copy"
    );
    assert_eq!(
        state.objects[&b.vanilla].zone,
        Zone::Graveyard,
        "the original still resolves"
    );
}

#[test]
fn a_spell_redirected_to_a_warded_creature_triggers_ward() {
    let mut b = board(REDIRECT);
    b.runner.cast(b.destroy).target_object(b.vanilla).commit();
    b.runner.cast(b.second).target_object(b.destroy).commit();
    drive(&mut b.runner, b.warded);

    let state = b.runner.state();
    assert_eq!(
        state.objects[&b.warded].zone,
        Zone::Battlefield,
        "ward counters the spell"
    );
    assert_eq!(state.objects[&b.vanilla].zone, Zone::Battlefield);
    assert_eq!(state.objects[&b.destroy].zone, Zone::Graveyard);
}

const TAP: &str = "Tap target creature.";
const COPY_AS_IS: &str = "Copy target instant or sorcery spell.";
const CHOOSE_NEW: &str = "You may choose new targets for target spell.";
const COUNTS_TARGETING: &str =
    "Whenever this creature becomes the target of a spell, put a +1/+1 counter on it.";

/// Casts "tap target creature" at a creature that counts how often a spell
/// targets it, responds with `response`, keeps every target, and returns the
/// count. With `earlier_spells`, the tap spell has storm instead of a response.
fn times_targeted(response: &str, earlier_spells: usize) -> u32 {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let counter = scenario
        .add_creature(P1, "Target Counter", 2, 2)
        .from_oracle_text(COUNTS_TARGETING)
        .id();
    let earlier: Vec<ObjectId> = (0..earlier_spells)
        .map(|_| {
            scenario
                .add_spell_to_hand_from_oracle(P0, "Earlier Spell", true, "You gain 1 life.")
                .id()
        })
        .collect();
    let mut tap = scenario.add_spell_to_hand_from_oracle(P0, "Tap Spell", true, TAP);
    if earlier_spells > 0 {
        tap.with_keyword(Keyword::Storm);
    }
    let tap = tap.id();
    let second = scenario
        .add_spell_to_hand_from_oracle(P0, "Second Spell", true, response)
        .id();
    let mut runner = scenario.build();
    for spell in earlier {
        runner.cast(spell).resolve();
    }
    runner.cast(tap).target_object(counter).commit();
    if earlier_spells == 0 {
        runner.cast(second).target_object(tap).commit();
    }
    settle(&mut runner);
    plus_counters(&runner, counter)
}

/// Passes priority and keeps every target until the stack is empty.
fn settle(runner: &mut GameRunner) {
    for _ in 0..80 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            WaitingFor::CopyRetarget { .. } => GameAction::KeepAllCopyTargets,
            WaitingFor::RetargetChoice { slots, .. } => GameAction::RetargetSpell {
                new_targets: vec![None; slots.len()],
            },
            WaitingFor::OrderTriggers { triggers, .. } => GameAction::OrderTriggers {
                order: (0..triggers.len()).collect(),
            },
            WaitingFor::Priority { .. } if !runner.state().stack.is_empty() => {
                GameAction::PassPriority
            }
            WaitingFor::Priority { .. } => return,
            other => panic!("unexpected prompt: {other:?}"),
        };
        runner.act(action).expect("drive");
    }
    panic!("the stack did not empty");
}

fn plus_counters(runner: &GameRunner, creature: ObjectId) -> u32 {
    runner.state().objects[&creature]
        .counters(Reader::Outside)
        .get(&CounterType::Plus1Plus1)
        .copied()
        .unwrap_or(0)
}

#[test]
fn a_copy_that_keeps_its_targets_targets_them_too() {
    assert_eq!(times_targeted(COPY_AS_IS, 0), 2);
    assert_eq!(times_targeted(COPY, 0), 2);
}

#[test]
fn each_storm_copy_targets_the_creature() {
    // The original and two copies. The action that keeps the first copy's
    // targets ends on the second copy's prompt.
    assert_eq!(times_targeted(COPY, 2), 3);
}

#[test]
fn a_target_kept_through_new_target_choices_is_not_targeted_again() {
    assert_eq!(times_targeted(CHOOSE_NEW, 0), 1);
}

#[test]
fn a_copy_targets_a_creature_once_however_many_of_its_targets_name_it() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let vanilla = scenario.add_vanilla(P1, 2, 2);
    let counter = scenario
        .add_creature(P1, "Target Counter", 2, 2)
        .from_oracle_text(COUNTS_TARGETING)
        .id();
    let pump = scenario
        .add_spell_to_hand_from_oracle(
            P0,
            "Double Pump",
            true,
            "Target creature gets +1/+1 until end of turn. \
             Target creature gets +1/+1 until end of turn.",
        )
        .id();
    let copy = scenario
        .add_spell_to_hand_from_oracle(P0, "Second Spell", true, COPY)
        .id();
    let mut runner = scenario.build();
    runner
        .cast(pump)
        .target_objects(&[vanilla, vanilla])
        .commit();
    runner.cast(copy).target_object(pump).commit();
    drive(&mut runner, counter);
    assert_eq!(plus_counters(&runner, counter), 1);
}

#[test]
fn a_copy_of_a_spell_whose_target_left_and_returned_does_not_target_it() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let counter = scenario
        .add_creature(P1, "Target Counter", 2, 2)
        .from_oracle_text("Whenever this creature becomes the target of a spell, you gain 1 life.")
        .id();
    let tap = scenario
        .add_spell_to_hand_from_oracle(P0, "Tap Spell", true, TAP)
        .id();
    let copy = scenario
        .add_spell_to_hand_from_oracle(P0, "Second Spell", true, COPY_AS_IS)
        .id();
    let blink = scenario
        .add_spell_to_hand_from_oracle(
            P0,
            "Blink Spell",
            true,
            "Exile target creature, then return it to the battlefield under its owner's control.",
        )
        .id();
    let mut runner = scenario.build();
    runner.cast(tap).target_object(counter).commit();
    runner.cast(copy).target_object(tap).commit();
    runner.cast(blink).target_object(counter).commit();
    let mut copies = 0;
    for _ in 0..80 {
        if matches!(runner.state().waiting_for, WaitingFor::Priority { .. })
            && runner.state().stack.is_empty()
        {
            break;
        }
        let result = runner.act(GameAction::PassPriority).expect("pass");
        copies += result
            .events
            .iter()
            .filter(|event| matches!(event, GameEvent::SpellCopied { .. }))
            .count();
    }
    assert_eq!(copies, 1, "the copy was made after the target came back");
    // Once for the tap spell, once for the blink; never for the copy.
    assert_eq!(runner.life(P1), 22);
}
