//! CR 702.122b + CR 702.171c: a creature crews or saddles when it is tapped to
//! pay the cost, so its "whenever this creature crews / saddles" ability goes on
//! the stack above the crew or saddle ability, and "that Vehicle" / "that Mount"
//! is the permanent that ability belongs to.
//!
//! Card text is the printed Oracle text.

use crate::support::shared_card_db;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::ability::{KeywordAction, TargetRef};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::game_state::{StackEntryKind, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const GEARSHIFT_ACE: &str =
    "First strike\nWhenever this creature crews a Vehicle, that Vehicle gains first strike until end of turn.";
const SPEEDWAY_FANATIC: &str =
    "Haste\nWhenever this creature crews a Vehicle, that Vehicle gains haste until end of turn.";
const VETERAN_MOTORIST: &str = "When this creature enters, scry 2.\nWhenever this creature crews a Vehicle, that Vehicle gets +1/+1 until end of turn.";
const CANYON_VAULTER: &str = "Whenever this creature saddles a Mount or crews a Vehicle during your main phase, that Mount or Vehicle gains flying until end of turn.";
const RECKLESS_VELOCITAUR: &str = "Whenever this creature saddles a Mount or crews a Vehicle during your main phase, that Mount or Vehicle gets +2/+0 and gains trample until end of turn.";
const GOBLIN_CRASH_PILOT: &str = "Whenever this creature crews a Vehicle, that Vehicle gains haste until end of turn. At the beginning of the next end step, sacrifice that Vehicle. When you sacrifice a creature this way, it deals damage equal to its power to any target.";
const TIANA: &str = "Flying\nWhen Tiana or another legendary creature you control crews a Vehicle, that Vehicle perpetually gets +1/+0.";
const SKY_SKIFF: &str = "Flying\nCrew 1";
const PLAIN_VEHICLE: &str = "Crew 1";
const STIFLE: &str = "Counter target activated or triggered ability.";
const DESTROY: &str = "Destroy target creature.";

fn add_pilot(s: &mut GameScenario, name: &str, oracle: &str) -> ObjectId {
    s.add_creature(P0, name, 2, 1).from_oracle_text(oracle).id()
}

fn add_vehicle(s: &mut GameScenario, oracle: &str) -> ObjectId {
    s.add_creature(P0, "Sky Skiff", 2, 3)
        .as_artifact()
        .with_subtypes(vec!["Vehicle"])
        .from_oracle_text(oracle)
        .id()
}

fn add_tiana(s: &mut GameScenario) -> ObjectId {
    s.add_creature(P0, "Tiana, Angelic Mechanic", 3, 2)
        .as_legendary()
        .from_oracle_text(TIANA)
        .id()
}

fn main_phase() -> GameScenario {
    let mut s = GameScenario::new();
    s.at_phase(Phase::PreCombatMain);
    s
}

/// CR 702.122a: announce the crew ability, tapping `crewers` to pay.
fn announce_crew(r: &mut GameRunner, vehicle: ObjectId, crewers: &[ObjectId]) {
    for creature_ids in [vec![], crewers.to_vec()] {
        r.act(GameAction::CrewVehicle {
            vehicle_id: vehicle,
            creature_ids,
        })
        .expect("crew");
    }
}

/// CR 702.171a: announce the saddle ability, tapping `riders` to pay.
fn announce_saddle(r: &mut GameRunner, mount: ObjectId, riders: &[ObjectId]) {
    for creature_ids in [vec![], riders.to_vec()] {
        r.act(GameAction::SaddleMount {
            mount_id: mount,
            creature_ids,
        })
        .expect("saddle");
    }
}

/// CR 603.3b: order simultaneous triggers when asked.
fn order_triggers(r: &mut GameRunner) {
    if let WaitingFor::OrderTriggers { triggers, .. } = &r.state().waiting_for {
        let order = (0..triggers.len()).collect();
        r.act(GameAction::OrderTriggers { order })
            .expect("order triggers");
    }
}

/// The crew or saddle ability sits at the bottom with `payers`' triggers above it.
fn assert_payer_triggers_above(r: &GameRunner, payers: &[ObjectId]) -> ObjectId {
    let stack = &r.state().stack;
    assert_eq!(stack.len(), 1 + payers.len(), "{stack:?}");
    assert!(matches!(
        stack[0].kind,
        StackEntryKind::KeywordAction {
            action: KeywordAction::Crew { .. } | KeywordAction::Saddle { .. }
        }
    ));
    for payer in payers {
        assert!(stack.iter().skip(1).any(|entry| entry.source_id == *payer
            && matches!(entry.kind, StackEntryKind::TriggeredAbility { .. })));
    }
    stack[0].id
}

fn is_creature(r: &GameRunner, id: ObjectId) -> bool {
    r.state().objects[&id]
        .card_types
        .core_types
        .contains(&CoreType::Creature)
}

fn has(r: &GameRunner, id: ObjectId, keyword: Keyword) -> bool {
    r.state().objects[&id].has_keyword(&keyword)
}

fn power_toughness(r: &GameRunner, id: ObjectId) -> (Option<i32>, Option<i32>) {
    let object = &r.state().objects[&id];
    (
        object.power(Reader::Outside),
        object.toughness(Reader::Outside),
    )
}

#[test]
fn gearshift_ace_grants_first_strike_before_the_crew_resolves() {
    for destroy_ace in [false, true] {
        let mut s = main_phase();
        let ace = add_pilot(&mut s, "Gearshift Ace", GEARSHIFT_ACE);
        let skiff = add_vehicle(&mut s, SKY_SKIFF);
        let destroy = s
            .add_spell_to_hand_from_oracle(P0, "Murder", true, DESTROY)
            .id();
        let mut r = s.build();

        announce_crew(&mut r, skiff, &[ace]);
        assert_payer_triggers_above(&r, &[ace]);
        if destroy_ace {
            r.cast(destroy).target_object(ace).commit();
            r.resolve_top();
            assert_eq!(r.state().objects[&ace].zone, Zone::Graveyard);
        }
        r.resolve_top();

        assert_eq!(r.state().stack.len(), 1);
        assert!(has(&r, skiff, Keyword::FirstStrike));
        assert!(!is_creature(&r, skiff));
        r.advance_until_stack_empty();
        assert!(is_creature(&r, skiff));
        assert!(has(&r, skiff, Keyword::FirstStrike));
    }
}

#[test]
fn speedway_fanatic_grants_haste_even_when_the_crew_ability_is_countered() {
    let mut s = main_phase();
    let fanatic = add_pilot(&mut s, "Speedway Fanatic", SPEEDWAY_FANATIC);
    let skiff = add_vehicle(&mut s, SKY_SKIFF);
    let stifle = s
        .add_spell_to_hand_from_oracle(P0, "Stifle", true, STIFLE)
        .id();
    let mut r = s.build();

    announce_crew(&mut r, skiff, &[fanatic]);
    let crew = assert_payer_triggers_above(&r, &[fanatic]);
    r.cast(stifle).target_object(crew).commit();
    r.advance_until_stack_empty();

    assert!(r.state().stack.is_empty());
    assert!(has(&r, skiff, Keyword::Haste));
    assert!(!is_creature(&r, skiff));
}

#[test]
fn veteran_motorist_pumps_the_crewed_vehicle() {
    let mut s = main_phase();
    let motorist = add_pilot(&mut s, "Veteran Motorist", VETERAN_MOTORIST);
    let skiff = add_vehicle(&mut s, SKY_SKIFF);
    let mut r = s.build();

    announce_crew(&mut r, skiff, &[motorist]);
    assert_payer_triggers_above(&r, &[motorist]);
    r.advance_until_stack_empty();

    assert!(is_creature(&r, skiff));
    assert_eq!(power_toughness(&r, skiff), (Some(3), Some(4)));
}

#[test]
fn reckless_velocitaur_pumps_the_saddled_mount_before_and_without_the_saddle() {
    let db = shared_card_db().expect("printed integration cards");
    for counter_saddle in [false, true] {
        let mut s = main_phase();
        let velocitaur = add_pilot(&mut s, "Reckless Velocitaur", RECKLESS_VELOCITAUR);
        let grizzly = s.add_real_card(P0, "Drover Grizzly", Zone::Battlefield, db);
        let stifle = s
            .add_spell_to_hand_from_oracle(P0, "Stifle", true, STIFLE)
            .id();
        let mut r = s.build();

        announce_saddle(&mut r, grizzly, &[velocitaur]);
        let saddle = assert_payer_triggers_above(&r, &[velocitaur]);
        if counter_saddle {
            r.cast(stifle).target_object(saddle).commit();
            r.resolve_top();
        }
        r.advance_until_stack_empty();

        assert!(r.state().stack.is_empty());
        assert_eq!(power_toughness(&r, grizzly), (Some(6), Some(2)));
        assert!(has(&r, grizzly, Keyword::Trample));
        assert_eq!(r.state().objects[&grizzly].is_saddled, !counter_saddle);
    }
}

#[test]
fn reckless_velocitaur_triggers_when_saddling_an_already_saddled_mount() {
    let db = shared_card_db().expect("printed integration cards");
    let mut s = main_phase();
    let velocitaur = add_pilot(&mut s, "Reckless Velocitaur", RECKLESS_VELOCITAUR);
    let grizzly = s.add_real_card(P0, "Drover Grizzly", Zone::Battlefield, db);
    let bears = s.add_real_card(P0, "Grizzly Bears", Zone::Battlefield, db);
    let mut r = s.build();

    announce_saddle(&mut r, grizzly, &[bears]);
    r.advance_until_stack_empty();
    assert!(r.state().objects[&grizzly].is_saddled);
    assert_eq!(power_toughness(&r, grizzly), (Some(4), Some(2)));

    announce_saddle(&mut r, grizzly, &[velocitaur]);
    assert_payer_triggers_above(&r, &[velocitaur]);
    r.advance_until_stack_empty();

    assert_eq!(power_toughness(&r, grizzly), (Some(6), Some(2)));
    assert!(has(&r, grizzly, Keyword::Trample));
}

#[test]
fn canyon_vaulter_grants_flying_only_during_its_controllers_main_phase() {
    for own_turn in [true, false] {
        let mut s = main_phase();
        let vaulter = add_pilot(&mut s, "Canyon Vaulter", CANYON_VAULTER);
        let vehicle = add_vehicle(&mut s, PLAIN_VEHICLE);
        let mut r = s.build();
        if !own_turn {
            r.advance_to_combat();
            r.declare_attackers(&[]).expect("no attackers");
            r.advance_to_upkeep();
            assert_eq!(r.state().active_player, P1);
            r.act(GameAction::PassPriority).expect("P1 passes");
            assert_eq!(r.state().waiting_for, WaitingFor::Priority { player: P0 });
        }

        announce_crew(&mut r, vehicle, &[vaulter]);
        assert_eq!(r.state().stack.len(), 1 + usize::from(own_turn));
        r.advance_until_stack_empty();

        assert!(is_creature(&r, vehicle));
        assert_eq!(has(&r, vehicle, Keyword::Flying), own_turn);
    }
}

#[test]
fn tiana_triggers_once_for_each_legendary_creature_that_crews() {
    let db = shared_card_db().expect("printed integration cards");
    for (partner, triggers) in [("Isamaru, Hound of Konda", 2), ("Grizzly Bears", 1)] {
        let mut s = main_phase();
        let tiana = add_tiana(&mut s);
        let crewer = s.add_real_card(P0, partner, Zone::Battlefield, db);
        let skiff = add_vehicle(&mut s, SKY_SKIFF);
        let mut r = s.build();

        announce_crew(&mut r, skiff, &[tiana, crewer]);
        order_triggers(&mut r);
        assert_eq!(r.state().stack.len(), 1 + triggers, "{partner}");
        r.advance_until_stack_empty();

        assert_eq!(
            r.state().objects[&skiff].perpetual_mods.len(),
            triggers,
            "{partner}"
        );
        let power = 2 + i32::try_from(triggers).unwrap();
        assert_eq!(power_toughness(&r, skiff), (Some(power), Some(3)));
    }
}

#[test]
fn copying_the_crew_ability_does_not_trigger_tiana_again() {
    let db = shared_card_db().expect("printed integration cards");
    let mut s = main_phase();
    let tiana = add_tiana(&mut s);
    let skiff = add_vehicle(&mut s, SKY_SKIFF);
    let engine = s.add_real_card(P0, "Lithoform Engine", Zone::Battlefield, db);
    for _ in 0..2 {
        s.add_basic_land(P0, ManaColor::Blue);
    }
    let mut r = s.build();

    announce_crew(&mut r, skiff, &[tiana]);
    let crew = r.state().stack[0].id;
    r.act(GameAction::ActivateAbility {
        source_id: engine,
        ability_index: 0,
        payment_mode: Default::default(),
    })
    .expect("activate Lithoform Engine");
    if matches!(r.state().waiting_for, WaitingFor::TargetSelection { .. }) {
        r.act(GameAction::ChooseTarget {
            target: Some(TargetRef::Object(crew)),
        })
        .expect("target the crew ability");
    }
    let copier = r.state().stack.back().expect("copy ability").clone();
    assert_eq!(copier.source_id, engine);
    assert_eq!(copier.ability().unwrap().targets, [TargetRef::Object(crew)]);
    // CR 117.4: two passes resolve the Engine's ability and nothing above it.
    for _ in 0..2 {
        r.act(GameAction::PassPriority).expect("pass");
    }
    let copy = r.state().stack.back().expect("copy");
    assert_ne!(copy.id, crew);
    assert!(matches!(
        copy.kind,
        StackEntryKind::KeywordAction {
            action: KeywordAction::Crew { .. }
        }
    ));
    r.advance_until_stack_empty();

    assert!(r.state().stack.is_empty());
    assert!(is_creature(&r, skiff));
    assert_eq!(r.state().objects[&skiff].perpetual_mods.len(), 1);
}

#[test]
fn goblin_crash_pilot_hastes_and_later_sacrifices_the_crewed_vehicle() {
    let mut s = main_phase();
    let pilot = add_pilot(&mut s, "Goblin Crash Pilot", GOBLIN_CRASH_PILOT);
    let skiff = add_vehicle(&mut s, SKY_SKIFF);
    let mut r = s.build();

    announce_crew(&mut r, skiff, &[pilot]);
    assert_payer_triggers_above(&r, &[pilot]);
    r.advance_until_stack_empty();
    assert!(has(&r, skiff, Keyword::Haste));

    r.advance_to_combat();
    r.declare_attackers(&[]).expect("no attackers");
    r.advance_to_end_step();
    r.advance_until_stack_empty();

    assert_eq!(r.state().objects[&skiff].zone, Zone::Graveyard);
    assert_eq!(r.state().objects[&pilot].zone, Zone::Battlefield);
}
