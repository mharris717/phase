//! CR 608.2m + CR 117.2e + CR 800.4a: a player leaves the game while their own spell or ability
//! is part-way through resolving and waits on a choice of theirs. The choice ends, the
//! remaining instructions are followed, and only then does a player get priority; the player who
//! left is never asked again.
//!
//! Rows marked "synthetic" use wording no printed card has, so that the instruction after
//! the choice shows on a surviving player. Every other text is verbatim AtomicCards
//! (5.3.0+20261229).

use engine::ai_support::legal_actions;
use engine::game::engine::apply;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::events::GameEvent;
use engine::types::format::FormatConfig;
use engine::types::game_state::{PersistedGameState, PersistedRestoreFinalization, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::shared_card_db;

const P2: PlayerId = PlayerId(2);

const PREORDAIN: &str = "Scry 2, then draw a card. (To scry 2, look at the top two cards of your library, then put any number of them on the bottom and the rest on top in any order.)";
const PONDER: &str = "Look at the top three cards of your library, then put them back in any order. You may shuffle.\nDraw a card.";
const OPT: &str = "Scry 1. (Look at the top card of your library. You may put that card on the bottom.)\nDraw a card.";
const CONSIDER: &str = "Surveil 1. (Look at the top card of your library. You may put it into your graveyard.)\nDraw a card.";
const CONTENTIOUS_PLAN: &str = "Proliferate. (Choose any number of permanents and/or players, then give each another counter of each kind already there.)\nDraw a card.";
const ZIMONES_HYPOTHESIS: &str = "You may put a +1/+1 counter on a creature. Then choose odd or even. Return each creature with power of the chosen quality to its owner's hand. (Zero is even.)";
const DURESS: &str = "Target opponent reveals their hand. You choose a noncreature, nonland card from it. That player discards that card.";
const HUMILIATE: &str = "Target opponent reveals their hand. You choose a nonland card from it. That player discards that card. Put a +1/+1 counter on a creature you control.";
const GREEN_GOBLIN: &str = "Flying, menace\nAt the beginning of combat on your turn, you may discard a card. If you do, each opponent discards a card.\nMayhem {3}{B}{B} (You may cast this card from your graveyard for {3}{B}{B} if you discarded it this turn. Timing rules still apply.)";
const STEAM_AUGURY: &str = "Reveal the top five cards of your library and separate them into two piles. An opponent chooses one of those piles. Put that pile into your hand and the other into your graveyard.";
const PIXIE_GUIDE: &str = "Flying\nGrant an Advantage — If you would roll one or more dice, instead roll that many dice plus one and ignore the lowest roll.";
const INNOCENT_BLOOD: &str = "Each player sacrifices a creature of their choice.";
const COMMANDEER: &str = "You may exile two blue cards from your hand rather than pay this spell's mana cost.\nGain control of target noncreature spell. You may choose new targets for it. (If that spell is an artifact, enchantment, or planeswalker, the permanent enters under your control.)";
const REVERBERATE: &str =
    "Copy target instant or sorcery spell. You may choose new targets for the copy.";

/// Synthetic: the effect of Bontu the Glorified's ability without its cost.
const SCRY_THEN_DRAIN: &str = "Scry 1. Each opponent loses 1 life and you gain 1 life.";

fn board(seats: u8) -> GameScenario {
    fill(GameScenario::new_n_player(seats, 42), seats)
}

/// Each player has a 2/2 with a +1/+1 counter, a plain 2/2, two cards in hand and six in
/// their library.
fn fill(mut scenario: GameScenario, seats: u8) -> GameScenario {
    scenario.at_phase(Phase::PreCombatMain);
    for player in (0..seats).map(PlayerId) {
        scenario
            .add_creature(player, "Bear A", 2, 2)
            .with_plus_counters(1);
        scenario.add_creature(player, "Bear B", 2, 2);
        for name in ["Hand A", "Hand B"] {
            scenario.add_spell_to_hand_from_oracle(player, name, false, "Draw a card.");
        }
        scenario.with_library_top(player, &["La", "Lb", "Lc", "Ld", "Le", "Lf"]);
    }
    scenario
}

fn free_spell(scenario: &mut GameScenario, player: PlayerId, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(player, name, true, text)
        .with_mana_cost(ManaCost::zero())
        .id()
}

fn activate(runner: &mut GameRunner, player: PlayerId, source_id: ObjectId) {
    act(
        runner,
        player,
        GameAction::ActivateAbility {
            source_id,
            ability_index: 0,
            payment_mode: Default::default(),
        },
    );
}

/// Only a player still in the game may act, and only when asked.
fn act(runner: &mut GameRunner, player: PlayerId, action: GameAction) -> Vec<GameEvent> {
    let state = runner.state();
    assert!(
        !state.players[player.0 as usize].is_eliminated,
        "{player:?} has left"
    );
    if !matches!(action, GameAction::Concede { .. }) {
        assert_eq!(
            state.waiting_for.acting_player(),
            Some(player),
            "{:?}",
            state.waiting_for
        );
    }
    apply(runner.state_mut(), player, action.clone())
        .unwrap_or_else(|error| panic!("{action:?}: {error:?}"))
        .events
}

fn concede(runner: &mut GameRunner, player_id: PlayerId) -> Vec<GameEvent> {
    act(runner, player_id, GameAction::Concede { player_id })
}

fn pass(runner: &mut GameRunner) {
    let holder = runner
        .state()
        .waiting_for
        .acting_player()
        .expect("a priority holder");
    act(runner, holder, GameAction::PassPriority);
}

/// Every holder passes until something other than priority is asked.
fn to_question(runner: &mut GameRunner) {
    for _ in 0..40 {
        if !matches!(runner.state().waiting_for, WaitingFor::Priority { .. }) {
            return;
        }
        pass(runner);
    }
    panic!("no question was asked");
}

/// The player asked accepts a "may", or answers with the first legal action.
fn answer(runner: &mut GameRunner) {
    let (player, action) = (
        runner
            .state()
            .waiting_for
            .acting_player()
            .expect("an asked player"),
        match runner.state().waiting_for {
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            _ => legal_actions(runner.state())
                .into_iter()
                .find(|action| {
                    !matches!(action, GameAction::CancelCast | GameAction::Concede { .. })
                })
                .expect("a legal answer"),
        },
    );
    act(runner, player, action);
}

fn prompt(runner: &GameRunner) -> String {
    format!("{:?}", runner.state().waiting_for)
        .chars()
        .take_while(|c| c.is_alphanumeric())
        .collect()
}

fn hand(runner: &GameRunner, player: PlayerId) -> usize {
    runner.state().players[player.0 as usize].hand.len()
}

fn plus_counters(runner: &GameRunner) -> u32 {
    runner
        .state()
        .battlefield
        .iter()
        .filter_map(|id| runner.state().objects.get(id))
        .filter_map(|object| {
            object
                .counters(Reader::Ability)
                .get(&CounterType::Plus1Plus1)
        })
        .sum()
}

/// The resolution is over, `holder` has priority, and the game reaches the next turn without a
/// question to a player who has left.
fn assert_finished(runner: &mut GameRunner, holder: PlayerId, row: &str) {
    let state = runner.state();
    assert_eq!(
        state.waiting_for,
        WaitingFor::Priority { player: holder },
        "{row}"
    );
    assert!(
        state.resolution_stack.is_empty(),
        "{row}: instructions are still parked"
    );
    assert!(
        state.resolving_stack_entry.is_none(),
        "{row}: still resolving"
    );
    let turn = state.turn_number;
    for _ in 0..60 {
        if runner.state().turn_number > turn {
            return;
        }
        if matches!(runner.state().waiting_for, WaitingFor::Priority { .. }) {
            pass(runner);
        } else {
            answer(runner);
        }
    }
    panic!(
        "{row}: the next turn is never reached, {:?}",
        runner.state().waiting_for
    );
}

/// `text`, P0's, is asked `answered` questions that P0 answers, then `asks`, where P0 concedes.
struct Row {
    name: &'static str,
    text: &'static str,
    answered: usize,
    asks: &'static str,
    /// What each of P1 and P2 loses in life and draws.
    life_lost: i32,
    cards_drawn: usize,
}

const fn row(name: &'static str, text: &'static str, answered: usize, asks: &'static str) -> Row {
    Row {
        name,
        text,
        answered,
        asks,
        life_lost: 0,
        cards_drawn: 0,
    }
}

const fn drains(mut row: Row) -> Row {
    row.life_lost = 1;
    row
}

const ROWS: &[Row] = &[
    row("Preordain", PREORDAIN, 0, "ScryChoice"),
    row("Consider", CONSIDER, 0, "SurveilChoice"),
    row("Ponder", PONDER, 0, "DigChoice"),
    row("Ponder", PONDER, 1, "OptionalEffectChoice"),
    row("Contentious Plan", CONTENTIOUS_PLAN, 0, "ProliferateChoice"),
    row("Zimone's Hypothesis", ZIMONES_HYPOTHESIS, 0, "OptionalEffectChoice"),
    row("Zimone's Hypothesis", ZIMONES_HYPOTHESIS, 1, "ChooseFromZoneChoice"),
    // Synthetic from here on.
    drains(row("Drain", SCRY_THEN_DRAIN, 0, "ScryChoice")),
    drains(row(
        "Two questions",
        "Scry 1. Surveil 1. Each opponent loses 1 life.",
        0,
        "ScryChoice",
    )),
    drains(row(
        "Spread",
        "Proliferate. Each opponent loses 1 life.",
        0,
        "ProliferateChoice",
    )),
    drains(row(
        "Glance",
        "Look at the top three cards of your library, then put them back in any order. You may shuffle. Each opponent loses 1 life.",
        0,
        "DigChoice",
    )),
    drains(row(
        "Toll",
        "Sacrifice a creature. Each opponent loses 1 life.",
        0,
        "EffectZoneChoice",
    )),
    drains(row(
        "Loss",
        "Discard a card. Each opponent loses 1 life.",
        0,
        "DiscardChoice",
    )),
    drains(row(
        "Growth",
        "Put a +1/+1 counter on a creature. Each opponent loses 1 life.",
        0,
        "ChooseFromZoneChoice",
    )),
    drains(row(
        "Offer",
        "You may draw a card. Each opponent loses 1 life.",
        0,
        "OptionalEffectChoice",
    )),
    // "If you do" is not satisfied by an action nobody took.
    row(
        "Discard for discards",
        "You may discard a card. If you do, each opponent discards a card.",
        0,
        "OptionalEffectChoice",
    ),
    row(
        "Discard for discards",
        "You may discard a card. If you do, each opponent discards a card.",
        1,
        "DiscardChoice",
    ),
    row(
        "Bargain",
        "You may pay any amount of life. If you do, draw that many cards.",
        1,
        "PayAmountChoice",
    ),
    // The first pass is over when the repeat is offered; the scry is asked before it.
    row(
        "Ritual",
        "Scry 1. Each opponent loses 1 life. You may repeat this process any number of times.",
        1,
        "RepeatDecision",
    ),
    drains(row(
        "Ritual",
        "Scry 1. Each opponent loses 1 life. You may repeat this process any number of times.",
        0,
        "ScryChoice",
    )),
    drains(row(
        "Tithe",
        "Draw two cards. You may pay any amount of life. Each opponent loses that much life. Each opponent loses 1 life.",
        1,
        "PayAmountChoice",
    )),
    Row {
        cards_drawn: 1,
        ..row(
            "If you don't",
            "You may pay 2 life. If you don't, each opponent draws a card.",
            0,
            "OptionalEffectChoice",
        )
    },
];

/// Each row as a spell and as an activated ability of an artifact that leaves with its owner.
#[test]
fn a_resolution_finishes_when_its_controller_leaves_at_their_own_choice() {
    for row in ROWS {
        for ability in [false, true] {
            let label = format!("{} (ability: {ability}) at {}", row.name, row.asks);
            let mut scenario = board(3);
            let source = if ability {
                let text = format!("{{T}}: {}", row.text.replace('\n', " "));
                scenario.add_artifact_from_oracle(P0, row.name, &text).id()
            } else {
                free_spell(&mut scenario, P0, row.name, row.text)
            };
            let mut runner = scenario.build();
            if ability {
                activate(&mut runner, P0, source);
            } else {
                drop(runner.cast(source).commit());
            }
            to_question(&mut runner);
            for _ in 0..row.answered {
                answer(&mut runner);
            }
            assert_eq!(prompt(&runner), row.asks, "{label}");
            assert_eq!(
                runner.state().waiting_for.acting_player(),
                Some(P0),
                "{label}"
            );
            let before: Vec<_> = [P1, P2]
                .map(|player| (runner.life(player), hand(&runner, player)))
                .into();

            concede(&mut runner, P0);

            for (player, (life, cards)) in [P1, P2].into_iter().zip(before) {
                assert_eq!(
                    runner.life(player),
                    life - row.life_lost,
                    "{label}: {player:?} life"
                );
                assert_eq!(
                    hand(&runner, player),
                    cards + row.cards_drawn,
                    "{label}: {player:?} hand"
                );
            }
            // P1's and P2's creatures keep the one counter each started with.
            assert_eq!(plus_counters(&runner), 2, "{label}: counters");
            assert_finished(&mut runner, P1, &label);
        }
    }
}

/// CR 609.3: nobody picks for the departed player, so nothing is discarded, and the player
/// whose hand it is does not choose instead.
#[test]
fn a_hand_pick_nobody_makes_discards_nothing() {
    for (name, text) in [("Duress", DURESS), ("Humiliate", HUMILIATE)] {
        let mut scenario = board(3);
        let spell = free_spell(&mut scenario, P0, name, text);
        let mut runner = scenario.build();
        drop(runner.cast(spell).target_player(P1).commit());
        to_question(&mut runner);
        assert_eq!(
            runner.state().waiting_for.acting_player(),
            Some(P0),
            "{name}"
        );
        concede(&mut runner, P0);
        assert_eq!(hand(&runner, P1), 2, "{name}");
        assert_eq!(plus_counters(&runner), 2, "{name}");
        assert_finished(&mut runner, P1, name);
    }
}

/// A triggered ability with two questions: Green Goblin's own text, at the beginning of combat.
#[test]
fn a_triggered_ability_finishes_without_its_unpaid_reward() {
    for answered in [0, 1] {
        let mut scenario = board(3);
        scenario.add_creature_from_oracle(P0, "Green Goblin, Back for More", 3, 3, GREEN_GOBLIN);
        let mut runner = scenario.build();
        to_question(&mut runner);
        for _ in 0..answered {
            answer(&mut runner);
        }
        assert_eq!(runner.state().phase, Phase::BeginCombat);
        assert_eq!(runner.state().waiting_for.acting_player(), Some(P0));
        concede(&mut runner, P0);
        assert_eq!(
            (hand(&runner, P1), hand(&runner, P2)),
            (2, 2),
            "after {answered} answers"
        );
        assert_finished(&mut runner, P1, "Green Goblin, Back for More");
    }
}

/// Synthetic: the ability's source was sacrificed for its cost.
#[test]
fn an_ability_whose_source_is_gone_finishes() {
    let mut scenario = board(3);
    let source = scenario
        .add_artifact_from_oracle(
            P0,
            "Relic",
            &format!("{{T}}, Sacrifice this artifact: {SCRY_THEN_DRAIN}"),
        )
        .id();
    let mut runner = scenario.build();
    activate(&mut runner, P0, source);
    to_question(&mut runner);
    assert_eq!(prompt(&runner), "ScryChoice");
    concede(&mut runner, P0);
    assert_eq!((runner.life(P1), runner.life(P2)), (19, 19));
    assert_finished(&mut runner, P1, "source gone");
}

/// CR 117.3b: on P2's turn the priority after P0's Opt is P2's, not that of the next player
/// after P0. The second text is synthetic: the question is the last instruction.
#[test]
fn the_active_player_gets_priority_after_the_resolution() {
    for (name, text) in [("Opt", OPT), ("Peek", "Scry 1.")] {
        let mut scenario = board(3);
        let opt = free_spell(&mut scenario, P0, name, text);
        let mut runner = scenario.build();
        let state = runner.state_mut();
        state.active_player = P2;
        state.priority_player = P0;
        state.waiting_for = WaitingFor::Priority { player: P0 };
        drop(runner.cast(opt).commit());
        to_question(&mut runner);
        assert_eq!(prompt(&runner), "ScryChoice");
        concede(&mut runner, P0);
        assert_finished(&mut runner, P2, name);
    }
}

/// P0 casts `spell` and P1 takes it with Commandeer; then it asks P1.
fn steal(scenario: GameScenario, spell: ObjectId, commandeer: ObjectId) -> GameRunner {
    let mut runner = scenario.build();
    drop(runner.cast(spell).commit());
    while runner.state().waiting_for != (WaitingFor::Priority { player: P1 }) {
        pass(&mut runner);
    }
    drop(runner.cast(commandeer).target_object(spell).commit());
    for _ in 0..20 {
        let commandeered = runner.state().objects[&commandeer].zone == Zone::Graveyard;
        match runner.state().waiting_for {
            WaitingFor::Priority { .. } => pass(&mut runner),
            _ if commandeered => break,
            _ => {
                act(
                    &mut runner,
                    P1,
                    GameAction::DecideOptionalEffect { accept: false },
                );
            }
        }
    }
    assert_eq!(runner.state().waiting_for.acting_player(), Some(P1));
    runner
}

/// CR 109.5 + CR 800.4a: P1 has taken P0's spell with Commandeer. When P1 leaves, the spell is
/// P0's again: P0 draws its card, and it goes to P0's graveyard. "Spread" is synthetic.
#[test]
fn a_stolen_spell_goes_on_for_its_caster() {
    for (name, text, answered, asks, drawn) in [
        ("Preordain", PREORDAIN, 0, "ScryChoice", 1),
        ("Ponder", PONDER, 1, "OptionalEffectChoice", 1),
        ("Spread", "Proliferate.", 0, "ProliferateChoice", 0),
    ] {
        let mut scenario = board(3);
        let spell = free_spell(&mut scenario, P0, name, text);
        let commandeer = free_spell(&mut scenario, P1, "Commandeer", COMMANDEER);
        let mut runner = steal(scenario, spell, commandeer);
        for _ in 0..answered {
            answer(&mut runner);
        }
        assert_eq!(prompt(&runner), asks, "{name}");
        let cards = hand(&runner, P0);

        let events = concede(&mut runner, P1);

        assert_eq!(hand(&runner, P0), cards + drawn, "{name}: P0 draws");
        assert_eq!(runner.state().objects[&spell].zone, Zone::Graveyard);
        let resolved = events
            .iter()
            .filter(|event| {
                matches!(event, GameEvent::StackResolved { object_id, .. } if *object_id == spell)
            })
            .count();
        assert_eq!(resolved, 1, "{name} is reported resolved once");
        assert_finished(&mut runner, P0, name);
    }
}

/// CR 702.99a: P1 leaves at the encode offer of P0's Last Thoughts, which P1 had taken. The card
/// is not encoded and goes to P0's graveyard.
#[test]
fn a_stolen_spells_encode_offer_ends() {
    let Some(db) = shared_card_db() else { return };
    let mut scenario = board(3);
    for _ in 0..4 {
        scenario.add_real_card(P0, "Island", Zone::Battlefield, db);
    }
    let spell = scenario.add_real_card(P0, "Last Thoughts", Zone::Hand, db);
    let commandeer = free_spell(&mut scenario, P1, "Commandeer", COMMANDEER);
    let mut runner = steal(scenario, spell, commandeer);
    assert_eq!(prompt(&runner), "CipherEncodeChoice");
    concede(&mut runner, P1);
    assert_eq!(runner.state().objects[&spell].zone, Zone::Graveyard);
    assert_finished(&mut runner, P0, "stolen Last Thoughts");
}

/// P1's copy of P0's spell ends with P1; the original resolves afterwards, for P0.
#[test]
fn a_copy_finishes_and_the_original_still_resolves() {
    let mut scenario = board(3);
    let drain = free_spell(&mut scenario, P0, "Drain", SCRY_THEN_DRAIN);
    let reverberate = free_spell(&mut scenario, P1, "Reverberate", REVERBERATE);
    let mut runner = scenario.build();
    drop(runner.cast(drain).commit());
    while runner.state().waiting_for != (WaitingFor::Priority { player: P1 }) {
        pass(&mut runner);
    }
    drop(runner.cast(reverberate).target_object(drain).commit());
    to_question(&mut runner);
    assert_eq!(prompt(&runner), "ScryChoice");
    assert_eq!(runner.state().waiting_for.acting_player(), Some(P1));

    concede(&mut runner, P1);

    assert_eq!(
        runner.state().waiting_for,
        WaitingFor::Priority { player: P0 }
    );
    assert_eq!(
        (runner.life(P0), runner.life(P2)),
        (19, 19),
        "the copy's drain"
    );
    assert_eq!(
        runner.state().stack.len(),
        1,
        "the original is still on the stack"
    );
    to_question(&mut runner);
    assert_eq!(runner.state().waiting_for.acting_player(), Some(P0));
    answer(&mut runner);
    assert_eq!(
        (runner.life(P0), runner.life(P2)),
        (20, 18),
        "the original's drain"
    );
    assert_finished(&mut runner, P0, "the original");
}

/// A surviving player's ability beneath waits on the stack and resolves as usual. Synthetic.
#[test]
fn a_survivors_ability_underneath_resolves_afterwards() {
    let mut scenario = board(3);
    let font = scenario
        .add_artifact_from_oracle(P1, "Font", "{T}: You gain 3 life.")
        .id();
    let drain = free_spell(&mut scenario, P0, "Drain", SCRY_THEN_DRAIN);
    let mut runner = scenario.build();
    pass(&mut runner);
    activate(&mut runner, P1, font);
    while runner.state().waiting_for != (WaitingFor::Priority { player: P0 }) {
        pass(&mut runner);
    }
    drop(runner.cast(drain).commit());
    to_question(&mut runner);
    concede(&mut runner, P0);
    assert_eq!(runner.state().stack.len(), 1);
    assert_eq!(runner.life(P1), 19);
    pass(&mut runner);
    pass(&mut runner);
    assert_eq!(runner.life(P1), 22);
    assert_finished(&mut runner, P1, "survivor's ability");
}

/// CR 702.99a: the encode offer is declined; the card left with its owner.
#[test]
fn an_open_encode_offer_ends() {
    let Some(db) = shared_card_db() else { return };
    let mut scenario = board(3);
    for _ in 0..4 {
        scenario.add_real_card(P0, "Island", Zone::Battlefield, db);
    }
    let spell = scenario.add_real_card(P0, "Last Thoughts", Zone::Hand, db);
    let mut runner = scenario.build();
    drop(runner.cast(spell).commit());
    to_question(&mut runner);
    assert_eq!(prompt(&runner), "CipherEncodeChoice");
    concede(&mut runner, P0);
    assert_finished(&mut runner, P1, "Last Thoughts");
}

/// Cultivate: the choice of which found land enters.
#[test]
fn an_unsplit_search_result_ends() {
    let Some(db) = shared_card_db() else { return };
    let mut scenario = board(3);
    for zone in [Zone::Battlefield, Zone::Library] {
        for _ in 0..3 {
            scenario.add_real_card(P0, "Forest", zone, db);
        }
    }
    let spell = scenario.add_real_card(P0, "Cultivate", Zone::Hand, db);
    let mut runner = scenario.build();
    drop(runner.cast(spell).commit());
    to_question(&mut runner);
    let WaitingFor::SearchChoice { cards, .. } = runner.state().waiting_for.clone() else {
        panic!("a search: {}", prompt(&runner));
    };
    act(
        &mut runner,
        P0,
        GameAction::SelectCards {
            cards: cards[..2].to_vec(),
        },
    );
    assert_eq!(prompt(&runner), "SearchPartitionChoice");
    concede(&mut runner, P0);
    assert_finished(&mut runner, P1, "Cultivate");
}

/// P0 leaves while P1 answers a question of P0's spell. P1's question stays; the one that would
/// come to P0 after it is not asked. Fact or Fiction asks P0 to take a pile. The second text is
/// synthetic.
#[test]
fn a_question_that_comes_after_the_departure_is_not_asked() {
    let Some(db) = shared_card_db() else { return };
    let mut scenario = board(3);
    for _ in 0..4 {
        scenario.add_real_card(P0, "Island", Zone::Battlefield, db);
    }
    let fact = scenario.add_real_card(P0, "Fact or Fiction", Zone::Hand, db);
    let mut runner = scenario.build();
    drop(runner.cast(fact).commit());
    to_question(&mut runner);
    answer(&mut runner);
    assert_eq!(prompt(&runner), "SeparatePilesPartition");
    let asked = runner
        .state()
        .waiting_for
        .acting_player()
        .expect("an opponent");
    assert_ne!(asked, P0);
    concede(&mut runner, P0);
    answer(&mut runner);
    assert_finished(&mut runner, P1, "Fact or Fiction");

    let mut scenario = board(3);
    let toll = free_spell(
        &mut scenario,
        P0,
        "Toll",
        "Each opponent sacrifices a creature of their choice. Scry 1. Each opponent loses 1 life.",
    );
    let mut runner = scenario.build();
    drop(runner.cast(toll).commit());
    to_question(&mut runner);
    assert_eq!(runner.state().waiting_for.acting_player(), Some(P1));
    concede(&mut runner, P0);
    answer(&mut runner);
    assert_eq!(runner.state().waiting_for.acting_player(), Some(P2));
    answer(&mut runner);
    assert_eq!((runner.life(P1), runner.life(P2)), (19, 19));
    assert_finished(&mut runner, P1, "Toll");
}

/// Steam Augury: P0 leaves while choosing which opponent picks a pile.
#[test]
fn an_unchosen_opponent_picks_nothing() {
    let mut scenario = board(3);
    let spell = free_spell(&mut scenario, P0, "Steam Augury", STEAM_AUGURY);
    let mut runner = scenario.build();
    drop(runner.cast(spell).commit());
    to_question(&mut runner);
    assert_eq!(prompt(&runner), "ChooseFromZoneOpponentChooser");
    concede(&mut runner, P0);
    assert_finished(&mut runner, P1, "Steam Augury");
}

/// CR 706.6: with Pixie Guide, two equal dice ask P0 which one to ignore. The result is the same
/// whichever it is, so its row is followed. The spell is synthetic.
#[test]
fn a_tied_die_roll_keeps_its_result() {
    let mut runner = (0..100)
        .find_map(|seed| {
            let mut scenario = fill(GameScenario::new_n_player(3, seed), 3);
            scenario.add_creature_from_oracle(P0, "Pixie Guide", 1, 3, PIXIE_GUIDE);
            let spell = free_spell(
                &mut scenario,
                P0,
                "Gamble",
                "Roll a four-sided die.\n1—4 | Each opponent loses 1 life.",
            );
            let mut runner = scenario.build();
            drop(runner.cast(spell).commit());
            to_question(&mut runner);
            (prompt(&runner) == "DieKeepChoice").then_some(runner)
        })
        .expect("a seed that rolls two equal dice");
    concede(&mut runner, P0);
    assert_eq!((runner.life(P1), runner.life(P2)), (19, 19));
    assert_finished(&mut runner, P1, "Gamble");
}

/// Abilities that trigger on the instructions after the departure go on the stack once each.
/// P1's watcher has Soul Warden's text; the spell is synthetic.
#[test]
fn survivors_abilities_trigger_once_on_the_remaining_instructions() {
    let mut scenario = board(3);
    scenario.add_creature_from_oracle(
        P1,
        "Soul Warden",
        1,
        1,
        "Whenever another creature enters, you gain 1 life.",
    );
    let muster = free_spell(
        &mut scenario,
        P0,
        "Muster",
        "Scry 1. Each opponent creates a 1/1 white Soldier creature token.",
    );
    let mut runner = scenario.build();
    drop(runner.cast(muster).commit());
    to_question(&mut runner);
    concede(&mut runner, P0);
    for _ in 0..20 {
        if runner.state().stack.is_empty() {
            break;
        }
        if matches!(runner.state().waiting_for, WaitingFor::Priority { .. }) {
            pass(&mut runner);
        } else {
            answer(&mut runner);
        }
    }
    assert_eq!(runner.life(P1), 22, "one life for each Soldier");
    assert_finished(&mut runner, P1, "Soul Warden");
}

/// Archenemy: a hero leaves at their own question. Their teammates play on, the archenemy's
/// life is drained, and the heroes' next representative gets priority.
#[test]
fn a_teammates_resolution_finishes_for_the_rest_of_the_team() {
    let p3 = PlayerId(3);
    let mut scenario = fill(
        GameScenario::new_with_format(FormatConfig::archenemy(), 4, 42),
        4,
    );
    let drain = free_spell(&mut scenario, P1, "Drain", SCRY_THEN_DRAIN);
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.active_player = P1;
    state.priority_player = P1;
    state.waiting_for = WaitingFor::Priority { player: P1 };
    drop(runner.cast(drain).commit());
    to_question(&mut runner);
    assert_eq!(prompt(&runner), "ScryChoice");
    let life = [P0, P2, p3].map(|player| runner.life(player));
    concede(&mut runner, P1);
    assert_eq!(
        [P0, P2, p3].map(|player| runner.life(player)),
        [life[0] - 1, life[1], life[2]]
    );
    assert_finished(&mut runner, P2, "hero");
}

/// A game saved at the question and loaded again continues the same way.
#[test]
fn a_reloaded_question_ends_the_same_way() {
    for (name, text, asks) in [
        ("Drain", SCRY_THEN_DRAIN, "ScryChoice"),
        (
            "Spread",
            "Proliferate. Each opponent loses 1 life.",
            "ProliferateChoice",
        ),
    ] {
        let mut scenario = board(3);
        let spell = free_spell(&mut scenario, P0, name, text);
        let mut runner = scenario.build();
        drop(runner.cast(spell).commit());
        to_question(&mut runner);
        let json = serde_json::to_string(&PersistedGameState::capture(runner.state().clone()))
            .expect("the state serializes");
        let state = serde_json::from_str::<PersistedGameState>(&json)
            .expect("the save decodes")
            .prepare_for_restore(PersistedRestoreFinalization::DeferUntilRehydrated)
            .expect("the save is admissible")
            .finalize_after_rehydration(|_| Ok(()))
            .expect("the save is publishable");
        let mut runner = GameRunner::from_state(state);
        assert_eq!(prompt(&runner), asks);
        concede(&mut runner, P0);
        assert_eq!((runner.life(P1), runner.life(P2)), (19, 19), "{name}");
        assert_finished(&mut runner, P1, name);
    }
}

/// CR 704.3 + CR 704.4: a player at 0 life is still in the game until the resolution ends. They
/// answer, the rest happens, and only then do they lose. Synthetic.
#[test]
fn a_player_due_to_lose_still_answers_first() {
    let mut scenario = board(3);
    let spell = free_spell(
        &mut scenario,
        P0,
        "Overreach",
        "You lose 20 life. Scry 1. Each opponent loses 1 life.",
    );
    let mut runner = scenario.build();
    drop(runner.cast(spell).commit());
    to_question(&mut runner);
    assert_eq!(prompt(&runner), "ScryChoice");
    assert!(!runner.state().players[0].is_eliminated);
    answer(&mut runner);
    assert!(runner.state().players[0].is_eliminated);
    assert_eq!((runner.life(P1), runner.life(P2)), (19, 19));
    assert_finished(&mut runner, P1, "loss by state-based action");
}

/// The concession leaves one player, or one team: the game ends at once (CR 104.1), and the
/// remaining instructions are not followed.
#[test]
fn a_concession_that_ends_the_game_follows_no_more_instructions() {
    for two_headed in [false, true] {
        let mut scenario = if two_headed {
            fill(
                GameScenario::new_with_format(FormatConfig::two_headed_giant(), 4, 42),
                4,
            )
        } else {
            board(2)
        };
        let spell = free_spell(&mut scenario, P0, "Drain", SCRY_THEN_DRAIN);
        let mut runner = scenario.build();
        drop(runner.cast(spell).commit());
        to_question(&mut runner);
        assert_eq!(prompt(&runner), "ScryChoice");
        let opponent = if two_headed { P2 } else { P1 };
        let life = runner.life(opponent);
        concede(&mut runner, P0);
        assert!(
            matches!(
                runner.state().waiting_for,
                WaitingFor::GameOver { winner: Some(_) }
            ),
            "two-headed {two_headed}: {:?}",
            runner.state().waiting_for
        );
        assert_eq!(runner.life(opponent), life);
    }
}

/// Questions to players still in the game are untouched: another player's concession does not
/// answer P0's scry, and P0's does not answer P1's sacrifice.
#[test]
fn a_survivors_question_stays_open() {
    let mut scenario = board(3);
    let drain = free_spell(&mut scenario, P0, "Drain", SCRY_THEN_DRAIN);
    let mut runner = scenario.build();
    drop(runner.cast(drain).commit());
    to_question(&mut runner);
    let asked = runner.state().waiting_for.clone();
    concede(&mut runner, P2);
    assert_eq!(runner.state().waiting_for, asked);
    answer(&mut runner);
    assert_eq!((runner.life(P0), runner.life(P1)), (21, 19));
    assert_finished(&mut runner, P0, "bystander");

    let mut scenario = board(3);
    let blood = free_spell(&mut scenario, P0, "Innocent Blood", INNOCENT_BLOOD);
    let mut runner = scenario.build();
    drop(runner.cast(blood).commit());
    to_question(&mut runner);
    answer(&mut runner);
    assert_eq!(runner.state().waiting_for.acting_player(), Some(P1));
    concede(&mut runner, P0);
    assert_eq!(prompt(&runner), "EffectZoneChoice");
    assert_eq!(runner.state().waiting_for.acting_player(), Some(P1));
    answer(&mut runner);
    assert_eq!(runner.state().waiting_for.acting_player(), Some(P2));
    answer(&mut runner);
    assert_finished(&mut runner, P1, "Innocent Blood");
}
