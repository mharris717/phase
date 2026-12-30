//! A keyword or color printed next to a quoted granted ability is granted along
//! with it (CR 113.10), and an "unless" inside the quotes belongs to the granted
//! ability, not to the effect that grants it.

use engine::game::combat::AttackTarget;
use engine::game::layers::evaluate_layers;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaColor, ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;

const HIVE_OF_THE_EYE_TYRANT: &str = "If you control two or more other lands, this land enters \
tapped.\n{T}: Add {B}.\n{3}{B}: Until end of turn, this land becomes a 3/3 black Beholder creature \
with menace and \"Whenever this creature attacks, exile target card from defending player's \
graveyard.\" It's still a land.";
const VEILED_APPARITION: &str = "When an opponent casts a spell, if this permanent is an \
enchantment, it becomes a 3/3 Illusion creature with flying and \"At the beginning of your upkeep, \
sacrifice this creature unless you pay {1}{U}.\"";
const WAYWARD_ANGEL: &str = "Flying, vigilance\nThreshold \u{2014} As long as there are seven or \
more cards in your graveyard, this creature gets +3/+3, is black, has trample, and has \"At the \
beginning of your upkeep, sacrifice a creature.\"";

fn size(runner: &GameRunner, id: ObjectId) -> (Option<i32>, Option<i32>) {
    let object = &runner.state().objects[&id];
    (
        object.power(Reader::Outside),
        object.toughness(Reader::Outside),
    )
}

fn has(runner: &GameRunner, id: ObjectId, keyword: Keyword) -> bool {
    runner.state().objects[&id].has_keyword(&keyword)
}

/// CR 702.111b: with menace, the animated land can't be blocked by one creature.
#[test]
fn hive_of_the_eye_tyrant_can_not_be_blocked_by_one_creature() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let hive = scenario
        .add_land_from_oracle(P0, "Hive of the Eye Tyrant", HIVE_OF_THE_EYE_TYRANT)
        .id();
    let blockers = [(); 2].map(|()| scenario.add_creature(P1, "Hill Giant", 3, 3).id());
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Black, ObjectId(0), false, vec![]); 4],
    );
    let mut runner = scenario.build();

    runner.activate(hive, 1).resolve();
    assert_eq!(size(&runner, hive), (Some(3), Some(3)));
    assert!(has(&runner, hive, Keyword::Menace));

    runner.advance_to_combat();
    runner
        .declare_attackers(&[(hive, AttackTarget::Player(P1))])
        .expect("the animated land attacks");
    runner.pass_both_players();
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::DeclareBlockers { player: P1, .. }
        ),
        "{:?}",
        runner.state().waiting_for
    );
    assert!(
        runner
            .act(GameAction::DeclareBlockers {
                assignments: vec![(blockers[0], hive)],
            })
            .is_err(),
        "one creature can't block it"
    );
    runner
        .act(GameAction::DeclareBlockers {
            assignments: blockers.map(|blocker| (blocker, hive)).to_vec(),
        })
        .expect("two creatures can");
}

/// CR 118.12a: the payment belongs to the upkeep ability that Veiled Apparition
/// gains. Its controller is not asked to pay when it becomes a creature.
#[test]
fn veiled_apparition_becomes_a_flier_without_a_payment() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let apparition = scenario
        .add_enchantment_from_oracle(P1, "Veiled Apparition", VEILED_APPARITION)
        .id();
    let spell = scenario
        .add_creature_to_hand(P0, "Vanilla", 1, 1)
        .with_mana_cost(ManaCost::zero())
        .id();
    // Without mana, a payment asked for now could only be declined.
    let mut runner = scenario.build();

    runner.cast(spell).resolve();
    assert_eq!(size(&runner, apparition), (Some(3), Some(3)));
    assert!(has(&runner, apparition, Keyword::Flying));
    let payments: Vec<bool> = runner.state().objects[&apparition]
        .trigger_definitions
        .iter_unchecked()
        .map(|trigger| trigger.definition.unless_pay.is_some())
        .collect();
    assert_eq!(
        payments,
        [false, true],
        "the printed trigger asks for nothing; the granted upkeep trigger does"
    );
}

/// CR 611.3a: the whole Threshold list comes with the seventh card.
#[test]
fn wayward_angel_with_threshold_is_black_and_has_trample() {
    for (cards, power, colors, trample) in [
        (6, 4, vec![ManaColor::White], false),
        (7, 7, vec![ManaColor::Black], true),
    ] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let angel = scenario
            .add_creature_from_oracle(P0, "Wayward Angel", 4, 4, WAYWARD_ANGEL)
            .with_color(vec![ManaColor::White])
            .id();
        for _ in 0..cards {
            scenario.add_land_to_graveyard(P0, "Plains");
        }
        let mut runner = scenario.build();
        evaluate_layers(runner.state_mut());
        assert_eq!(size(&runner, angel), (Some(power), Some(power)), "{cards}");
        assert_eq!(runner.state().objects[&angel].color, colors, "{cards}");
        assert_eq!(has(&runner, angel, Keyword::Trample), trample, "{cards}");
        assert!(has(&runner, angel, Keyword::Flying));
    }
}
