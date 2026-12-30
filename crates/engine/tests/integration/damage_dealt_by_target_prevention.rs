//! "Prevent all [combat] damage that would be dealt by target creature this turn", its active
//! voice "Prevent all [combat] damage target creature would deal this turn", and the
//! two-way "dealt to and dealt by target <permanent>". The target is the damage's source.
//!
//! Oracle text below is verbatim. CR 609.7a (a chosen source), CR 615.3 (a prevention lasts
//! for its duration), CR 608.2b (targets are checked as the spell or ability resolves),
//! CR 400.7 (an object that changed zones is a new object).

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const HORN_OF_DEAFENING: &str =
    "{2}, {T}: Prevent all combat damage that would be dealt by target creature this turn.";
const SUBDUE: &str = "Prevent all combat damage that would be dealt by target creature this turn. That creature gets +0/+X until end of turn, where X is its mana value.";
const CEPHALID_ILLUSIONIST: &str = "Whenever this creature becomes the target of a spell or ability, mill three cards.\n{2}{U}, {T}: Prevent all combat damage that would be dealt to and dealt by target creature you control this turn.";
const KIORA: &str = "[+1]: Until your next turn, prevent all damage that would be dealt to and dealt by target permanent an opponent controls.\n[−1]: Draw a card. You may play an additional land this turn.\n[−5]: You get an emblem with \"At the beginning of your end step, create a 9/9 blue Kraken creature token.\"";
const GIDEON_OF_THE_TRIALS: &str = "[+1]: Until your next turn, prevent all damage target permanent would deal.\n[0]: Until end of turn, Gideon becomes a 4/4 Human Soldier creature with indestructible that's still a planeswalker. Prevent all damage that would be dealt to him this turn.\n[0]: You get an emblem with \"As long as you control a Gideon planeswalker, you can't lose the game and your opponents can't win the game.\"";
const FALLING_TIMBER: &str = "Kicker—Sacrifice a land. (You may sacrifice a land in addition to any other costs as you cast this spell.)\nPrevent all combat damage target creature would deal this turn. If this spell was kicked, prevent all combat damage another target creature would deal this turn.";
const AZORIUS_PLOY: &str = "Prevent all combat damage target creature would deal this turn.\nPrevent all combat damage that would be dealt to target creature this turn.";
const INQUISITORS_SNARE: &str = "Prevent all damage target attacking or blocking creature would deal this turn. If that creature is black or red, destroy it.";
const SHIELDMAGE_ELDER: &str = "Tap two untapped Clerics you control: Prevent all damage target creature would deal this turn.\nTap two untapped Wizards you control: Prevent all damage target spell would deal this turn.";
const PRODIGAL_SORCERER: &str = "{T}: This creature deals 1 damage to any target.";
const MOGG_FANATIC: &str = "Sacrifice this creature: It deals 1 damage to any target.";
const STAFF_OF_NIN: &str = "At the beginning of your upkeep, draw a card.\n{T}: This artifact deals 1 damage to any target.";
const DANCE_WITH_DEVILS: &str = "Create two 1/1 red Devil creature tokens. They have \"When this token dies, it deals 1 damage to any target.\"";
const CLOUDSHIFT: &str = "Exile target creature you control, then return that card to the battlefield under your control.";

fn mana(color: ManaType, count: usize) -> Vec<ManaUnit> {
    vec![ManaUnit::new(color, ObjectId(0), false, vec![]); count]
}

fn marked(runner: &GameRunner, object: ObjectId) -> u32 {
    runner.state().objects[&object].damage_marked(Reader::Outside)
}

/// CR 115.1 + CR 602.2b: activate `source`, check that it asks for one target among exactly
/// `legal`, choose `target` and let the ability resolve.
fn activate_naming(
    runner: &mut GameRunner,
    source: ObjectId,
    legal: &[ObjectId],
    target: ObjectId,
) {
    runner
        .act(GameAction::ActivateAbility {
            source_id: source,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("activate");
    let WaitingFor::TargetSelection { target_slots, .. } = &runner.state().waiting_for else {
        panic!("no target prompt: {:?}", runner.state().waiting_for);
    };
    let [slot] = target_slots.as_slice() else {
        panic!("expected one target: {target_slots:?}");
    };
    let mut offered = slot.legal_targets.clone();
    let mut expected: Vec<_> = legal.iter().copied().map(TargetRef::Object).collect();
    offered.sort();
    expected.sort();
    assert_eq!(offered, expected);
    runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Object(target)),
        })
        .expect("choose the target");
    runner.advance_until_stack_empty();
}

/// Declare `attackers` against P1 and open the declare-attackers priority window.
fn attack(runner: &mut GameRunner, attackers: &[ObjectId]) {
    runner.advance_to_combat();
    let attacks: Vec<_> = attackers
        .iter()
        .map(|&id| (id, AttackTarget::Player(P1)))
        .collect();
    runner.declare_attackers(&attacks).expect("attack");
}

/// Pass priority (attacking and blocking with nothing) until `player` holds it in the
/// precombat main phase of a turn after the current one.
fn next_main_phase_of(runner: &mut GameRunner, player: PlayerId) {
    let start = runner.state().turn_number;
    for _ in 0..400 {
        let state = runner.state();
        if state.turn_number > start
            && state.active_player == player
            && state.phase == Phase::PreCombatMain
            && state.waiting_for == (WaitingFor::Priority { player })
        {
            return;
        }
        let action = match state.waiting_for {
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: vec![],
                bands: vec![],
            },
            WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                assignments: vec![],
            },
            _ => GameAction::PassPriority,
        };
        runner.act(action).expect("pass the turn along");
    }
    panic!("never reached {player:?}'s next main phase");
}

/// CR 615.3 + CR 702.4b: the shield lasts all turn, so both of a double striker's damage
/// steps are prevented, and it covers only the targeted creature.
#[test]
fn horn_of_deafening_prevents_only_the_targets_damage_all_turn() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let horn = scenario
        .add_artifact_from_oracle(P0, "Horn of Deafening", HORN_OF_DEAFENING)
        .id();
    let target = scenario
        .add_creature(P0, "Double Striker", 3, 3)
        .double_strike()
        .id();
    let other = scenario.add_creature(P0, "Other Attacker", 2, 2).id();
    scenario.with_mana_pool(P0, mana(ManaType::Colorless, 2));
    let mut runner = scenario.build();
    activate_naming(&mut runner, horn, &[target, other], target);

    attack(&mut runner, &[target, other]);
    runner.combat_damage().assert_life_delta(P1, -2);
}

/// CR 608.2c: "that creature" is the creature whose damage is prevented.
#[test]
fn subdue_prevents_the_damage_and_raises_toughness_by_mana_value() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let target = scenario
        .add_creature(P0, "Attacker", 3, 3)
        .with_mana_cost(ManaCost::generic(4))
        .id();
    let subdue = scenario
        .add_spell_to_hand_from_oracle(P0, "Subdue", true, SUBDUE)
        .id();
    let mut runner = scenario.build();
    runner
        .cast(subdue)
        .target_object(target)
        .resolve()
        .assert_power_toughness(target, 3, 7);

    attack(&mut runner, &[target]);
    runner.combat_damage().assert_life_delta(P1, 0);
}

/// CR 601.2c + CR 608.2c: one target, protected in both directions; the other pair in the
/// same combat fights normally.
#[test]
fn cephalid_illusionist_covers_both_directions_for_the_one_target() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let illusionist = scenario
        .add_creature_from_oracle(P0, "Cephalid Illusionist", 1, 1, CEPHALID_ILLUSIONIST)
        .id();
    let target = scenario.add_creature(P0, "Target", 2, 3).id();
    let target_blocker = scenario.add_creature(P1, "Target's Blocker", 2, 3).id();
    let other = scenario.add_creature(P0, "Other", 2, 3).id();
    let other_blocker = scenario.add_creature(P1, "Other's Blocker", 2, 3).id();
    scenario.with_mana_pool(P0, mana(ManaType::Blue, 3));
    let mut runner = scenario.build();
    activate_naming(
        &mut runner,
        illusionist,
        &[illusionist, target, other],
        target,
    );

    attack(&mut runner, &[target, other]);
    runner.pass_both_players();
    runner
        .declare_blockers(&[(target_blocker, target), (other_blocker, other)])
        .expect("block both");
    runner.combat_damage();

    assert_eq!(marked(&runner, target), 0, "dealt to the target");
    assert_eq!(marked(&runner, target_blocker), 0, "dealt by the target");
    assert_eq!(marked(&runner, other), 2);
    assert_eq!(marked(&runner, other_blocker), 2);
}

/// CR 611.2a: "until your next turn" holds through the opponent's turn, in both directions,
/// and then ends.
#[test]
fn kiora_prevents_both_directions_until_your_next_turn() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Island", "Island", "Island", "Island"]);
    }
    let kiora = scenario
        .add_planeswalker_from_oracle(P0, "Kiora, the Crashing Wave", "Kiora", 2, KIORA)
        .id();
    let mine = scenario
        .add_creature_from_oracle(P0, "Prodigal Sorcerer", 1, 1, PRODIGAL_SORCERER)
        .id();
    let theirs = scenario
        .add_creature_from_oracle(P1, "Prodigal Sorcerer", 1, 3, PRODIGAL_SORCERER)
        .id();
    let mut runner = scenario.build();
    runner.activate(kiora, 0).target_object(theirs).resolve();
    runner.activate(mine, 0).target_object(theirs).resolve();
    assert_eq!(marked(&runner, theirs), 0, "dealt to the target");

    next_main_phase_of(&mut runner, P1);
    runner
        .activate(theirs, 0)
        .target_player(P0)
        .resolve()
        .assert_life_delta(P0, 0);

    // The shield is gone in Kiora's controller's next turn.
    next_main_phase_of(&mut runner, P0);
    runner.activate(mine, 0).target_object(theirs).resolve();
    assert_eq!(marked(&runner, theirs), 1);
    next_main_phase_of(&mut runner, P1);
    runner
        .activate(theirs, 0)
        .target_player(P0)
        .resolve()
        .assert_life_delta(P0, -1);
}

/// CR 609.7a + CR 400.7: damage dealt by the target after it was sacrificed is prevented,
/// but a creature that left and returned is a new object the shield does not name.
#[test]
fn kiora_covers_the_target_after_it_dies_but_not_after_it_is_blinked() {
    for (blinked, lost) in [(false, 0), (true, -1)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let kiora = scenario
            .add_planeswalker_from_oracle(P0, "Kiora, the Crashing Wave", "Kiora", 2, KIORA)
            .id();
        let fanatic = scenario
            .add_creature_from_oracle(P1, "Mogg Fanatic", 1, 1, MOGG_FANATIC)
            .id();
        let cloudshift = scenario
            .add_spell_to_hand_from_oracle(P1, "Cloudshift", true, CLOUDSHIFT)
            .id();
        let mut runner = scenario.build();
        runner.activate(kiora, 0).target_object(fanatic).resolve();

        runner.act(GameAction::PassPriority).expect("P0 passes");
        if blinked {
            runner.cast(cloudshift).target_object(fanatic).resolve();
            assert_eq!(runner.state().objects[&fanatic].zone, Zone::Battlefield);
            runner.act(GameAction::PassPriority).expect("P0 passes");
        }
        let outcome = runner.activate(fanatic, 0).target_player(P0).resolve();
        assert_eq!(outcome.zone_of(fanatic), Zone::Graveyard);
        outcome.assert_life_delta(P0, lost);
    }
}

/// CR 609.7a: "target permanent" may be a source that is not a creature.
#[test]
fn gideon_of_the_trials_prevents_damage_from_a_target_artifact() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains", "Plains", "Plains", "Plains", "Plains"]);
    }
    let gideon = scenario
        .add_planeswalker_from_oracle(
            P0,
            "Gideon of the Trials",
            "Gideon",
            3,
            GIDEON_OF_THE_TRIALS,
        )
        .id();
    let [covered, other] = [0, 1].map(|_| {
        scenario
            .add_artifact_from_oracle(P1, "Staff of Nin", STAFF_OF_NIN)
            .id()
    });
    let mut runner = scenario.build();
    activate_naming(&mut runner, gideon, &[gideon, covered, other], covered);

    next_main_phase_of(&mut runner, P1);
    for (staff, lost) in [(covered, 0), (other, -1)] {
        runner
            .activate(staff, 0)
            .target_player(P0)
            .resolve()
            .assert_life_delta(P0, lost);
    }
}

/// CR 113.7a + CR 609.7a: a token that has died and ceased to exist (CR 111.7) still deals
/// its damage, and the shield that named it still prevents that. The other Devil's goes through.
#[test]
fn gideon_of_the_trials_covers_a_token_that_has_ceased_to_exist() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let gideon = scenario
        .add_planeswalker_from_oracle(
            P0,
            "Gideon of the Trials",
            "Gideon",
            3,
            GIDEON_OF_THE_TRIALS,
        )
        .id();
    let staffs = [0, 1].map(|_| {
        scenario
            .add_artifact_from_oracle(P0, "Staff of Nin", STAFF_OF_NIN)
            .id()
    });
    let dance = scenario
        .add_spell_to_hand_from_oracle(P0, "Dance with Devils", true, DANCE_WITH_DEVILS)
        .id();
    let mut runner = scenario.build();
    runner.cast(dance).resolve();
    let devils: Vec<ObjectId> = runner
        .state()
        .battlefield
        .iter()
        .copied()
        .filter(|id| runner.state().objects[id].is_token)
        .collect();
    let [covered, other] = devils[..] else {
        panic!("two Devils: {devils:?}");
    };
    activate_naming(
        &mut runner,
        gideon,
        &[gideon, staffs[0], staffs[1], covered, other],
        covered,
    );

    for (staff, devil, lost) in [(staffs[0], covered, 0), (staffs[1], other, -1)] {
        let outcome = runner
            .activate(staff, 0)
            .target_object(devil)
            .target_player(P1)
            .resolve();
        outcome.assert_life_delta(P1, lost);
        assert!(!runner.state().objects.contains_key(&devil));
    }
}

/// CR 702.33d + CR 601.2c: each clause names its own target as the source it covers.
#[test]
fn falling_timber_kicked_covers_a_second_creature() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let forest = scenario.add_basic_land(P0, ManaColor::Green);
    let first = scenario.add_creature(P0, "First", 2, 2).id();
    let second = scenario.add_creature(P0, "Second", 4, 4).id();
    let third = scenario.add_creature(P0, "Third", 1, 1).id();
    let timber = scenario
        .add_spell_to_hand_from_oracle(P0, "Falling Timber", true, FALLING_TIMBER)
        .id();
    let mut runner = scenario.build();
    let outcome = runner
        .cast(timber)
        .accept_optional()
        .sacrifice_with(&[forest])
        .target_objects(&[first, second])
        .resolve();
    assert_eq!(outcome.zone_of(forest), Zone::Graveyard);

    attack(&mut runner, &[first, second, third]);
    runner.combat_damage().assert_life_delta(P1, -1);
}

/// CR 115.3: the two instances of "target creature" are independent; here they name two
/// creatures that fight each other's partner.
#[test]
fn azorius_ploy_prevents_by_one_target_and_to_the_other() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let by = scenario.add_creature(P0, "By", 2, 3).id();
    let by_blocker = scenario.add_creature(P1, "By's Blocker", 2, 3).id();
    let to = scenario.add_creature(P0, "To", 2, 3).id();
    let to_blocker = scenario.add_creature(P1, "To's Blocker", 2, 3).id();
    let ploy = scenario
        .add_spell_to_hand_from_oracle(P0, "Azorius Ploy", true, AZORIUS_PLOY)
        .id();
    let mut runner = scenario.build();
    runner.cast(ploy).target_objects(&[by, to]).resolve();

    attack(&mut runner, &[by, to]);
    runner.pass_both_players();
    runner
        .declare_blockers(&[(by_blocker, by), (to_blocker, to)])
        .expect("block both");
    runner.combat_damage();

    let damage = [by, by_blocker, to, to_blocker].map(|id| marked(&runner, id));
    assert_eq!(damage, [2, 0, 0, 2]);
}

/// CR 608.2b + CR 609.7a: "attacking or blocking" is checked for the target, not again when
/// the damage would be dealt, so the shield still covers the creature after combat.
#[test]
fn inquisitors_snare_covers_the_creature_after_combat_and_destroys_a_red_one() {
    for (color, destroyed) in [(ManaColor::White, false), (ManaColor::Red, true)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let pinger = scenario
            .add_creature_from_oracle(P0, "Prodigal Sorcerer", 1, 1, PRODIGAL_SORCERER)
            .vigilance()
            .with_color(vec![color])
            .id();
        let snare = scenario
            .add_spell_to_hand_from_oracle(P0, "Inquisitor's Snare", true, INQUISITORS_SNARE)
            .id();
        let mut runner = scenario.build();
        attack(&mut runner, &[pinger]);
        let zone = runner
            .cast(snare)
            .target_object(pinger)
            .resolve()
            .zone_of(pinger);
        assert_eq!(zone == Zone::Graveyard, destroyed);
        if destroyed {
            continue;
        }

        runner.combat_damage().assert_life_delta(P1, 0);
        runner.advance_to_phase(Phase::PostCombatMain);
        assert_eq!(runner.state().phase, Phase::PostCombatMain);
        runner
            .activate(pinger, 0)
            .target_player(P1)
            .resolve()
            .assert_life_delta(P1, 0);
    }
}

/// CR 609.7a + CR 400.7c: a shield naming a creature spell also covers the creature it becomes.
#[test]
fn shieldmage_elder_covers_the_creature_a_target_spell_becomes() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let fanatic = scenario
        .add_creature_to_hand_from_oracle(P0, "Mogg Fanatic", 1, 1, MOGG_FANATIC)
        .id();
    let elder = scenario
        .add_creature_from_oracle(P1, "Shieldmage Elder", 2, 3, SHIELDMAGE_ELDER)
        .with_subtypes(vec!["Human", "Cleric", "Wizard"])
        .id();
    let wizard = scenario
        .add_creature(P1, "Fugitive Wizard", 1, 1)
        .with_subtypes(vec!["Human", "Wizard"])
        .id();
    let mut runner = scenario.build();
    runner.cast(fanatic).commit();
    runner.act(GameAction::PassPriority).expect("P0 passes");
    runner
        .activate(elder, 1)
        .pay_with(&[elder, wizard])
        .target_object(fanatic)
        .resolve();
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&fanatic].zone, Zone::Battlefield);

    runner
        .activate(fanatic, 0)
        .target_player(P1)
        .resolve()
        .assert_life_delta(P1, 0);
}
