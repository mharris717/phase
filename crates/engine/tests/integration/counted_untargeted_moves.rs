//! CR 107.1 + CR 608.2d + CR 609.3: an instruction that moves "two" or "three"
//! objects without targeting them moves that many, or as many as there are.

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const DUST_ELEMENTAL: &str = "Flash\nFlying; fear\nWhen this creature enters, return three \
creatures you control to their owner's hand.";
const BANE_OF_BALA_GED: &str =
    "Whenever this creature attacks, defending player exiles two permanents they control.";
const FALL_OF_THE_THRAN: &str =
    "Each player returns two land cards from their graveyard to the battlefield.";
const PLOW_THROUGH_REITO: &str = "Sweep — Return any number of Plains you control to their \
owner's hand. Target creature gets +1/+1 until end of turn for each Plains returned this way.";
const REAP_THE_PAST: &str =
    "Return X cards at random from your graveyard to your hand. Exile Reap the Past.";
const MAKE_A_WISH: &str = "Return two cards at random from your graveyard to your hand.";

/// The player asked, the objects offered and the exact number wanted.
fn exact_pick(runner: &GameRunner) -> Option<(PlayerId, Vec<ObjectId>, usize)> {
    match &runner.state().waiting_for {
        WaitingFor::EffectZoneChoice {
            player,
            cards,
            count,
            min_count,
            up_to: false,
            ..
        } if count == min_count => Some((*player, cards.to_vec(), *count)),
        _ => None,
    }
}

fn in_zone(runner: &GameRunner, ids: &[ObjectId], zone: Zone) -> usize {
    ids.iter()
        .filter(|id| runner.state().objects[id].zone == zone)
        .count()
}

/// Dust Elemental counts itself among the creatures. With two others, all three
/// go back without a question.
#[test]
fn dust_elemental_returns_three_creatures() {
    for others in [4, 2] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let mut creatures: Vec<ObjectId> = (0..others)
            .map(|_| scenario.add_creature(P0, "Grizzly Bears", 2, 2).id())
            .collect();
        let dust = scenario
            .add_creature_to_hand_from_oracle(P0, "Dust Elemental", 6, 6, DUST_ELEMENTAL)
            .with_mana_cost(ManaCost::zero())
            .id();
        creatures.push(dust);
        let mut runner = scenario.build();

        runner.cast(dust).resolve();
        runner.advance_until_stack_empty();
        if others == 4 {
            let (player, offered, count) = exact_pick(&runner)
                .unwrap_or_else(|| panic!("no exact pick: {:?}", runner.state().waiting_for));
            assert_eq!((player, offered.len(), count), (P0, 5, 3));
            runner
                .act(GameAction::SelectCards {
                    cards: creatures[..3].to_vec(),
                })
                .expect("three creatures are chosen");
        }
        assert_eq!(in_zone(&runner, &creatures, Zone::Hand), 3, "{others}");
        assert!(exact_pick(&runner).is_none());
    }
}

/// "Any number" is the caster's to pick, zero included, and the pump counts them.
#[test]
fn plow_through_reito_returns_any_number_of_plains() {
    for returned in [0, 2] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let plains = [(); 3].map(|()| scenario.add_basic_land(P0, ManaColor::White));
        let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Plow Through Reito", true, PLOW_THROUGH_REITO)
            .with_mana_cost(ManaCost::zero())
            .id();
        let mut runner = scenario.build();

        runner.cast(spell).target_object(bear).resolve();
        let WaitingFor::EffectZoneChoice {
            count,
            min_count,
            up_to: true,
            ..
        } = &runner.state().waiting_for
        else {
            panic!("no open pick: {:?}", runner.state().waiting_for);
        };
        assert_eq!((*min_count, *count), (0, 3));
        runner
            .act(GameAction::SelectCards {
                cards: plains[..returned].to_vec(),
            })
            .expect("any number of Plains is chosen");
        assert_eq!(in_zone(&runner, &plains, Zone::Hand), returned);
        assert_eq!(
            runner.state().objects[&bear].power(Reader::Outside),
            Some(2 + returned as i32)
        );
    }
}

/// CR 608.2d: the defending player chooses, and exiles exactly two.
#[test]
fn bane_of_bala_ged_makes_the_defender_exile_two_permanents() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bane = scenario
        .add_creature_from_oracle(P0, "Bane of Bala Ged", 7, 5, BANE_OF_BALA_GED)
        .id();
    let theirs = [(); 3].map(|()| scenario.add_creature(P1, "Hill Giant", 3, 3).id());
    let mut runner = scenario.build();

    runner.advance_to_combat();
    runner
        .declare_attackers(&[(bane, AttackTarget::Player(P1))])
        .expect("Bane of Bala Ged attacks");
    runner.advance_until_stack_empty();
    let (player, offered, count) = exact_pick(&runner)
        .unwrap_or_else(|| panic!("no exact pick: {:?}", runner.state().waiting_for));
    assert_eq!((player, offered.len(), count), (P1, 3, 2));
    runner
        .act(GameAction::SelectCards {
            cards: theirs[..2].to_vec(),
        })
        .expect("two permanents are chosen");
    assert_eq!(in_zone(&runner, &theirs, Zone::Exile), 2);
}

/// CR 609.3: each player returns two lands, and the player with one returns it.
#[test]
fn each_player_returns_two_lands_or_the_only_one() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mine = [(); 3].map(|()| scenario.add_land_to_graveyard(P0, "Forest").id());
    let theirs = [scenario.add_land_to_graveyard(P1, "Swamp").id()];
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Fall of the Thran", false, FALL_OF_THE_THRAN)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();

    runner.cast(spell).resolve();
    let (player, _, count) = exact_pick(&runner)
        .unwrap_or_else(|| panic!("no exact pick: {:?}", runner.state().waiting_for));
    assert_eq!((player, count), (P0, 2));
    runner
        .act(GameAction::SelectCards {
            cards: mine[..2].to_vec(),
        })
        .expect("two lands are chosen");
    assert_eq!(in_zone(&runner, &mine, Zone::Battlefield), 2);
    assert_eq!(in_zone(&runner, &theirs, Zone::Battlefield), 1);
}

/// A random pick asks nobody and never takes the same card twice.
#[test]
fn make_a_wish_returns_two_random_cards() {
    for (cards, returned) in [(4, 2), (1, 1)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let graveyard: Vec<ObjectId> = (0..cards)
            .map(|_| scenario.add_land_to_graveyard(P0, "Forest").id())
            .collect();
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Make a Wish", false, MAKE_A_WISH)
            .with_mana_cost(ManaCost::zero())
            .id();
        let mut runner = scenario.build();

        runner.cast(spell).resolve();
        assert_eq!(in_zone(&runner, &graveyard, Zone::Hand), returned);
        assert!(exact_pick(&runner).is_none());
    }
}

/// CR 107.3a: the X announced while casting is the number of cards returned.
#[test]
fn reap_the_past_returns_x_random_cards() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let graveyard: Vec<ObjectId> = (0..4)
        .map(|_| scenario.add_land_to_graveyard(P0, "Forest").id())
        .collect();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Reap the Past", false, REAP_THE_PAST)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::X],
            generic: 0,
        })
        .id();
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Red, ObjectId(0), false, vec![]); 2],
    );
    let mut runner = scenario.build();

    runner.cast(spell).x(2).resolve();
    assert_eq!(in_zone(&runner, &graveyard, Zone::Hand), 2);
    assert_eq!(runner.state().objects[&spell].zone, Zone::Exile);
}
