//! A chosen mode that leaves a choice for its resolution keeps the targets of
//! the modes chosen after it (issue #8488, Witherbloom Command).

use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::counter::CounterType;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const WITHERBLOOM_COMMAND: &str = "Choose two —\n\
    • Target player mills three cards, then you return a land card from your graveyard to your hand.\n\
    • Destroy target noncreature, nonland permanent with mana value 2 or less.\n\
    • Target creature gets -3/-1 until end of turn.\n\
    • Target opponent loses 2 life and you gain 2 life.";

const PERFECT_INTIMIDATION: &str = "Choose one or both —\n\
    • Target opponent exiles two cards from their hand.\n\
    • Remove all counters from target creature.";

const OBSCURA_CONFLUENCE: &str =
    "Choose three. You may choose the same mode more than once.\n\
    • Until end of turn, target creature loses all abilities and has base power and toughness 1/1.\n\
    • Target creature connives.\n\
    • Target player returns a creature card from their graveyard to their hand.";

const SCOUR_FOR_SCRAP: &str = "Choose one or both —\n\
    • Search your library for an artifact card, reveal it, put it into your hand, then shuffle.\n\
    • Return target artifact card from your graveyard to your hand.";

fn main_phase() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

/// CR 700.2c: mode 1 targets a player and mode 3 a creature.
#[test]
fn witherbloom_command_mills_and_shrinks_a_creature() {
    let mut scenario = main_phase();
    let bear = scenario.add_creature(P1, "Bear", 4, 4).id();
    let forest = scenario.add_land_to_graveyard(P0, "Forest").id();
    let swamp = scenario.add_land_to_graveyard(P0, "Swamp").id();
    scenario.with_library_top(P1, &["A", "B", "C", "D"]);
    let command = scenario
        .add_spell_to_hand_from_oracle(P0, "Witherbloom Command", false, WITHERBLOOM_COMMAND)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();

    let outcome = runner
        .cast(command)
        .modes(&[0, 2])
        .target_player(P1)
        .target_object(bear)
        .effect_zone(&[swamp])
        .resolve();

    assert_eq!(outcome.zone_count(P1, Zone::Graveyard), 3);
    assert_eq!(outcome.zone_of(swamp), Zone::Hand);
    assert_eq!(outcome.zone_of(forest), Zone::Graveyard);
    assert_eq!(outcome.power_toughness(bear), (1, 3));
}

/// CR 700.2c: mode 1 targets a player and mode 2 a permanent.
#[test]
fn perfect_intimidation_exiles_cards_and_removes_counters() {
    let mut scenario = main_phase();
    let bear = scenario
        .add_creature(P1, "Bear", 2, 2)
        .with_plus_counters(3)
        .id();
    scenario.with_cards_in_hand(P1, &["A", "B", "C"]);
    let intimidation = scenario
        .add_spell_to_hand_from_oracle(P0, "Perfect Intimidation", false, PERFECT_INTIMIDATION)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    let hand: Vec<_> = runner.state().players[1].hand.iter().copied().collect();

    let outcome = runner
        .cast(intimidation)
        .modes(&[0, 1])
        .target_player(P1)
        .target_object(bear)
        .effect_zone(&hand[..2])
        .resolve();

    outcome.assert_zone(&hand[..2], Zone::Exile);
    assert_eq!(outcome.zone_of(hand[2]), Zone::Hand);
    assert_eq!(outcome.counters(bear, CounterType::Plus1Plus1), 0);
}

/// CR 700.2d: a mode chosen twice targets a player each time.
#[test]
fn obscura_confluence_returns_two_cards_when_the_mode_repeats() {
    let mut scenario = main_phase();
    let bear = scenario.add_creature(P1, "Bear", 4, 4).id();
    let cards = ["Elf", "Ogre"].map(|name| scenario.add_creature_to_graveyard(P0, name, 1, 1).id());
    let confluence = scenario
        .add_spell_to_hand_from_oracle(P0, "Obscura Confluence", false, OBSCURA_CONFLUENCE)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();

    let outcome = runner
        .cast(confluence)
        .modes(&[0, 2, 2])
        .target_object(bear)
        .target_players(&[P0, P0])
        .effect_zone(&cards)
        .resolve();

    assert_eq!(outcome.power_toughness(bear), (1, 1));
    outcome.assert_zone(&cards, Zone::Hand);
}

/// CR 700.2c: mode 1 searches and mode 2 targets a card.
#[test]
fn scour_for_scrap_searches_and_returns_an_artifact() {
    let mut scenario = main_phase();
    let relic = scenario.add_artifact_to_graveyard(P0, "Relic").id();
    let trinket = scenario
        .add_creature_to_library_top(P0, "Trinket", 1, 1)
        .as_artifact()
        .id();
    let scour = scenario
        .add_spell_to_hand_from_oracle(P0, "Scour for Scrap", true, SCOUR_FOR_SCRAP)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();

    let outcome = runner
        .cast(scour)
        .modes(&[0, 1])
        .target_object(relic)
        .search_first_legal()
        .resolve();

    outcome.assert_zone(&[relic, trinket], Zone::Hand);
}
