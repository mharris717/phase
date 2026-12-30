//! A card cast from the command zone is offered its own keyword alternative cost.
//!
//! CR 903.8 lets a player cast their commander from the command zone, and the
//! alternative-cost keywords function on the spell wherever it is cast from
//! (CR 702.74a evoke, CR 702.109a dash, CR 702.152a blitz, …), with the commander
//! tax added to the alternative cost (CR 118.9d). Only hand casts offered them,
//! so a commander could not be dashed, blitzed or evoked from the command zone.
//!
//! The legendary creatures are printed commanders that have the keyword. The
//! other keywords are driven through synthetic commanders.

use engine::game::casting::can_cast_object_now;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::ability::TargetRef;
use engine::types::actions::{AlternativeCastDecision, GameAction};
use engine::types::format::FormatConfig;
use engine::types::game_state::{
    AlternativeCastKeyword, CastPaymentMode, CastingVariant, WaitingFor,
};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::{EmergeCost, EvokeCost, Keyword, MorphCost};
use engine::types::mana::{ManaColor, ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::shared_card_db;

fn pool(red: usize, colorless: usize) -> Vec<ManaUnit> {
    std::iter::repeat_n(ManaType::Red, red)
        .chain(std::iter::repeat_n(ManaType::Colorless, colorless))
        .map(|color| ManaUnit::new(color, ObjectId(0), false, vec![]))
        .collect()
}

fn pool_size(runner: &GameRunner) -> usize {
    runner.state().players[0].mana_pool.total()
}

fn cast(runner: &mut GameRunner, spell: ObjectId) -> WaitingFor {
    let card_id = runner.state().objects[&spell].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("the cast is legal")
        .waiting_for
}

fn choose_alternative(runner: &mut GameRunner) {
    runner
        .act(GameAction::ChooseAlternativeCast {
            choice: AlternativeCastDecision::Alternative,
        })
        .expect("the alternative cost can be chosen");
}

fn offered_keyword(waiting_for: &WaitingFor) -> AlternativeCastKeyword {
    match waiting_for {
        WaitingFor::AlternativeCastChoice { keyword, .. } => *keyword,
        other => panic!("expected an alternative cost choice, got {other:?}"),
    }
}

/// `prior_casts` command-zone casts so far put a tax of twice that on the next.
fn printed_commander(name: &str, mana: Vec<ManaUnit>, prior_casts: u32) -> (GameRunner, ObjectId) {
    let db = shared_card_db().expect("the card fixture is committed");
    let mut scenario = GameScenario::new_with_format(FormatConfig::commander(), 2, 42);
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_mana_pool(P0, mana);
    scenario.add_creature(P0, "Target Bear", 2, 2);
    let commander = scenario.add_real_card(P0, name, Zone::Hand, db);
    scenario.with_commander(commander);
    let mut runner = scenario.build();
    engine::game::rehydrate_game_from_card_db(runner.state_mut(), db);
    runner
        .state_mut()
        .commander_cast_count
        .insert(commander, prior_casts);
    (runner, commander)
}

/// Zurgo Bellstriker ({R}, dash {1}{R}) after one command-zone cast: the dash
/// cost is {3}{R} with the tax, and the creature gets the dash riders.
#[test]
fn a_dashed_commander_pays_the_tax_and_returns_to_hand() {
    let (mut runner, zurgo) = printed_commander("Zurgo Bellstriker", pool(1, 3), 1);

    assert_eq!(
        offered_keyword(&cast(&mut runner, zurgo)),
        AlternativeCastKeyword::Dash
    );
    choose_alternative(&mut runner);
    assert_eq!(runner.state().objects[&zurgo].zone, Zone::Stack);
    assert_eq!(pool_size(&runner), 0, "dash {{1}}{{R}} plus the {{2}} tax");
    assert_eq!(
        runner.state().commander_cast_count.get(&zurgo),
        Some(&2),
        "a dash cast from the command zone raises the next tax"
    );

    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&zurgo].zone, Zone::Battlefield);
    assert!(runner.state().objects[&zurgo].has_keyword(&Keyword::Haste));

    // Haste opens a declare-attackers step; attack with nothing and go on.
    runner.advance_to_combat();
    runner
        .declare_attackers(&[])
        .expect("declaring no attackers is legal");
    runner.advance_to_end_step();
    runner.advance_until_stack_empty();
    // CR 903.9b: a commander that would return to hand may go to the command
    // zone instead, so the return asks its owner which.
    let WaitingFor::ReplacementChoice { candidates, .. } = &runner.state().waiting_for else {
        panic!(
            "the dashed commander is returned at the next end step: {:?}",
            runner.state().waiting_for
        );
    };
    assert!(candidates
        .iter()
        .any(|candidate| candidate.description == "Put into hand"));
}

#[test]
fn a_commander_affordable_only_for_its_blitz_cost_is_castable() {
    // Jaxis, the Troublemaker: {3}{R}, blitz {1}{R}.
    let (mut runner, jaxis) = printed_commander("Jaxis, the Troublemaker", pool(1, 1), 0);

    assert!(can_cast_object_now(runner.state(), P0, jaxis));
    cast(&mut runner, jaxis);
    assert_eq!(runner.state().objects[&jaxis].zone, Zone::Stack);
    assert_eq!(pool_size(&runner), 0);
}

#[test]
fn a_commander_is_offered_bestow_and_more_than_meets_the_eye() {
    // Kestia's bestow is {3}{G}{W}{U} and Arcee's converted cost is {R}{W},
    // each plus the {2} tax, out of eleven mana.
    for (name, expected, left) in [
        ("Kestia, the Cultivator", AlternativeCastKeyword::Bestow, 3),
        (
            "Arcee, Sharpshooter",
            AlternativeCastKeyword::MoreThanMeetsTheEye,
            7,
        ),
    ] {
        let mana = [ManaType::Green, ManaType::White, ManaType::Blue]
            .into_iter()
            .map(|color| ManaUnit::new(color, ObjectId(0), false, vec![]))
            .chain(pool(2, 6))
            .collect();
        let (mut runner, commander) = printed_commander(name, mana, 1);
        assert_eq!(
            offered_keyword(&cast(&mut runner, commander)),
            expected,
            "{name}"
        );
        choose_alternative(&mut runner);
        // Bestow asks for the creature it enchants before it takes the mana.
        if let WaitingFor::TargetSelection { .. } = runner.state().waiting_for {
            let target = *runner
                .state()
                .battlefield
                .iter()
                .next()
                .expect("there is a creature to enchant");
            runner
                .act(GameAction::SelectTargets {
                    targets: vec![TargetRef::Object(target)],
                })
                .expect("the bear is a legal target");
        }
        assert_eq!(pool_size(&runner), left, "{name}");
    }
}

/// Henzie "Toolbox" Torre grants blitz, and the grant reaches a commander cast
/// from the command zone. The blitz cost equals the {5} mana cost, so both ways
/// ask for {5} plus the {2} tax here.
#[test]
fn a_granted_blitz_is_offered_to_a_commander() {
    let db = shared_card_db().expect("the card fixture is committed");
    let mut scenario = GameScenario::new_with_format(FormatConfig::commander(), 2, 42);
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_mana_pool(P0, pool(0, 7));
    scenario.add_real_card(P0, "Henzie \"Toolbox\" Torre", Zone::Battlefield, db);
    let commander = scenario
        .add_creature_to_hand(P0, "Synthetic Commander", 3, 3)
        .with_mana_cost(ManaCost::generic(5))
        .id();
    scenario.with_commander(commander);
    let mut runner = scenario.build();
    engine::game::rehydrate_game_from_card_db(runner.state_mut(), db);
    runner.state_mut().commander_cast_count.insert(commander, 1);

    assert_eq!(
        offered_keyword(&cast(&mut runner, commander)),
        AlternativeCastKeyword::Blitz
    );
    choose_alternative(&mut runner);
    assert_eq!(runner.state().objects[&commander].zone, Zone::Stack);
}

/// A synthetic commander printed at {5} with an alternative cost of {2}, after one
/// command-zone cast: {7} printed, {4} for the alternative.
fn synthetic_commander(keyword: Keyword, colorless: usize) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new_with_format(FormatConfig::commander(), 2, 42);
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_mana_pool(P0, pool(0, colorless));
    scenario.add_creature(P0, "Fodder", 1, 1);
    let commander = scenario
        .add_creature_to_hand(P0, "Synthetic Commander", 3, 3)
        .with_mana_cost(ManaCost::generic(5))
        .with_subtypes(vec!["Rogue"])
        .with_keyword(keyword)
        .id();
    scenario.with_commander(commander);
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.commander_cast_count.insert(commander, 1);
    // The turn history that spectacle, prowl and freerunning each ask for.
    state.players[P1.0 as usize].life_lost_this_turn = 1;
    state
        .creature_types_dealt_combat_damage_this_turn
        .insert((P0, "Rogue".to_string()));
    state
        .assassin_or_commander_dealt_combat_damage_this_turn
        .insert(P0);
    (runner, commander)
}

fn keyword_rows() -> Vec<(Keyword, AlternativeCastKeyword)> {
    let two = || ManaCost::generic(2);
    vec![
        (Keyword::Dash(two()), AlternativeCastKeyword::Dash),
        (
            Keyword::Evoke(EvokeCost::Mana(two())),
            AlternativeCastKeyword::Evoke,
        ),
        (Keyword::Spectacle(two()), AlternativeCastKeyword::Spectacle),
        (Keyword::Prowl(two()), AlternativeCastKeyword::Prowl),
        (Keyword::Overload(two()), AlternativeCastKeyword::Overload),
        (
            Keyword::Impending {
                cost: two(),
                counters: 4,
            },
            AlternativeCastKeyword::Impending,
        ),
    ]
}

#[test]
fn each_keyword_is_offered_from_the_command_zone_with_the_tax() {
    for (keyword, expected) in keyword_rows() {
        let (mut runner, commander) = synthetic_commander(keyword, 7);
        assert_eq!(
            offered_keyword(&cast(&mut runner, commander)),
            expected,
            "{expected:?}"
        );
        choose_alternative(&mut runner);
        assert_eq!(
            runner.state().objects[&commander].zone,
            Zone::Stack,
            "{expected:?}"
        );
        assert_eq!(pool_size(&runner), 3, "{expected:?} costs {{2}} plus {{2}}");
    }
}

/// With mana for the alternative cost only, the cast is still legal.
#[test]
fn each_keyword_makes_an_otherwise_unaffordable_commander_castable() {
    let two = || ManaCost::generic(2);
    let mut keywords: Vec<Keyword> = keyword_rows().into_iter().map(|(k, _)| k).collect();
    keywords.push(Keyword::Freerunning(two()));
    keywords.push(Keyword::Emerge(EmergeCost::creature(ManaCost::generic(2))));
    for keyword in keywords {
        let name = format!("{keyword:?}");
        let (mut runner, commander) = synthetic_commander(keyword, 4);
        assert!(can_cast_object_now(runner.state(), P0, commander), "{name}");
        cast(&mut runner, commander);
        assert!(
            matches!(
                runner.state().waiting_for,
                WaitingFor::Priority { .. } | WaitingFor::PayCost { .. }
            ),
            "{name}: {:?}",
            runner.state().waiting_for
        );
    }
}

/// CR 601.2b + CR 118.9a: the hand and the command zone only. A card that is not
/// a commander has no permission to be cast from the command zone at all.
#[test]
fn a_non_commander_in_the_command_zone_is_not_castable_for_its_keyword() {
    let (mut runner, commander) = synthetic_commander(Keyword::Dash(ManaCost::generic(2)), 9);
    assert!(can_cast_object_now(runner.state(), P0, commander));
    runner
        .state_mut()
        .objects
        .get_mut(&commander)
        .unwrap()
        .is_commander = false;

    assert!(!can_cast_object_now(runner.state(), P0, commander));
}

/// A signature spell is cast from the command zone under the same rules, so
/// Cyclonic Rift can be overloaded from there.
#[test]
fn a_signature_spell_is_offered_overload() {
    let db = shared_card_db().expect("the card fixture is committed");
    let mut scenario = GameScenario::new_with_format(FormatConfig::oathbreaker(), 2, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let blue = ManaUnit::new(ManaType::Blue, ObjectId(0), false, vec![]);
    let mut mana = pool(0, 6);
    mana.push(blue);
    scenario.with_mana_pool(P0, mana);
    let oathbreaker = scenario.add_creature(P0, "Stand-in Oathbreaker", 2, 2).id();
    scenario.add_creature(P1, "Target Bear", 2, 2);
    let rift = scenario.add_real_card(P0, "Cyclonic Rift", Zone::Hand, db);
    scenario.with_commander(rift);
    let mut runner = scenario.build();
    engine::game::rehydrate_game_from_card_db(runner.state_mut(), db);
    let state = runner.state_mut();
    state.objects.get_mut(&oathbreaker).unwrap().is_commander = true;
    let spell = state.objects.get_mut(&rift).unwrap();
    spell.is_commander = false;
    spell.mark_signature_spell();

    assert_eq!(
        offered_keyword(&cast(&mut runner, rift)),
        AlternativeCastKeyword::Overload
    );
}

/// Awaken and Prototype are offered too.
#[test]
fn awaken_and_prototype_are_offered_from_the_command_zone() {
    let two = || ManaCost::generic(2);
    for (keyword, expected) in [
        (
            Keyword::Awaken {
                count: 2,
                cost: two(),
            },
            AlternativeCastKeyword::Awaken,
        ),
        (
            Keyword::Prototype {
                cost: two(),
                power: Some(1),
                toughness: Some(1),
            },
            AlternativeCastKeyword::Prototype,
        ),
    ] {
        let mut scenario = GameScenario::new_with_format(FormatConfig::commander(), 2, 42);
        scenario.at_phase(Phase::PreCombatMain);
        scenario.with_mana_pool(P0, pool(0, 9));
        // Awaken needs a land to animate.
        scenario.add_basic_land(P0, ManaColor::Red);
        let commander = scenario
            .add_creature_to_hand(P0, "Synthetic Commander", 3, 3)
            .with_mana_cost(ManaCost::generic(5))
            .with_keyword(keyword)
            .id();
        scenario.with_commander(commander);
        let mut runner = scenario.build();

        assert_eq!(
            offered_keyword(&cast(&mut runner, commander)),
            expected,
            "{expected:?}"
        );
    }
}

/// Surge asks for another spell cast this turn.
#[test]
fn a_commander_is_offered_surge_after_another_spell() {
    let mut scenario = GameScenario::new_with_format(FormatConfig::commander(), 2, 42);
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_mana_pool(P0, pool(0, 7));
    let cantrip = scenario
        .add_spell_to_hand_from_oracle(P0, "Synthetic Cantrip", true, "You gain 1 life.")
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let commander = scenario
        .add_creature_to_hand(P0, "Synthetic Commander", 3, 3)
        .with_mana_cost(ManaCost::generic(5))
        .with_keyword(Keyword::Surge(ManaCost::generic(2)))
        .id();
    scenario.with_commander(commander);
    let mut runner = scenario.build();
    runner.cast(cantrip).resolve();

    assert_eq!(
        offered_keyword(&cast(&mut runner, commander)),
        AlternativeCastKeyword::Surge
    );
}

/// CR 702.37c: a face-down cast is open from any zone the card could be cast
/// from, so it stays on the menu beside a second alternative cost.
#[test]
fn a_commander_with_morph_and_dash_keeps_the_face_down_cast() {
    let mut scenario = GameScenario::new_with_format(FormatConfig::commander(), 2, 42);
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_mana_pool(P0, pool(0, 9));
    let commander = scenario
        .add_creature_to_hand(P0, "Synthetic Commander", 3, 3)
        .with_mana_cost(ManaCost::generic(5))
        .with_keyword(Keyword::Morph(MorphCost::Mana(ManaCost::generic(4))))
        .with_keyword(Keyword::Dash(ManaCost::generic(2)))
        .id();
    scenario.with_commander(commander);
    let mut runner = scenario.build();
    runner.state_mut().commander_cast_count.insert(commander, 1);

    let waiting_for = cast(&mut runner, commander);
    let WaitingFor::CastingVariantChoice { options, .. } = &waiting_for else {
        panic!("expected the casting method menu, got {waiting_for:?}");
    };
    let index = options
        .iter()
        .position(|option| option.variant == CastingVariant::FaceDown)
        .unwrap_or_else(|| panic!("no face-down option in {options:?}"));
    runner
        .act(GameAction::ChooseCastingVariant { index })
        .expect("the face-down cast can be chosen");
    assert_eq!(runner.state().objects[&commander].zone, Zone::Stack);
    assert_eq!(pool_size(&runner), 4, "{{3}} plus the {{2}} tax");
}

/// A signature spell with cleave is offered it from the command zone.
#[test]
fn a_signature_spell_is_offered_cleave() {
    let mut scenario = GameScenario::new_with_format(FormatConfig::oathbreaker(), 2, 42);
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_mana_pool(P0, pool(0, 9));
    let oathbreaker = scenario.add_creature(P0, "Stand-in Oathbreaker", 2, 2).id();
    let spell = scenario
        .add_spell_to_hand(P0, "Synthetic Cleave", true)
        .from_oracle_text_with_keywords(
            &["cleave"],
            "Cleave {4}\nDestroy target creature [with power 4 or greater].",
        )
        .with_mana_cost(ManaCost::generic(2))
        .id();
    scenario.with_commander(spell);
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.objects.get_mut(&oathbreaker).unwrap().is_commander = true;
    let object = state.objects.get_mut(&spell).unwrap();
    object.is_commander = false;
    object.mark_signature_spell();

    assert!(can_cast_object_now(runner.state(), P0, spell));
    let waiting_for = cast(&mut runner, spell);
    assert!(
        matches!(
            waiting_for,
            WaitingFor::AlternativeCastChoice {
                keyword: AlternativeCastKeyword::Cleave,
                ..
            }
        ),
        "{waiting_for:?}"
    );
}

/// With mana for the mutate cost only, a commander with mutate is castable.
#[test]
fn a_commander_affordable_only_for_its_mutate_cost_is_castable() {
    let (runner, commander) = synthetic_commander(Keyword::Mutate(ManaCost::generic(2)), 4);
    assert!(can_cast_object_now(runner.state(), P0, commander));
}
