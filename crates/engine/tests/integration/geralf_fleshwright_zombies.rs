//! Geralf, the Fleshwright through real casts, plus the cards that share its
//! "another ... entered under your control this turn" count.

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{CardBuilder, GameRunner, GameScenario, P0, P1};
use engine::game::zones::move_to_zone;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{GameState, StackEntryKind, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::PlayerId;

const GERALF: &str = "Whenever you cast a spell during your turn other than your first spell that turn, create a 2/2 blue and black Zombie Rogue creature token.\nWhenever a Zombie you control enters, put a +1/+1 counter on it for each other Zombie that entered the battlefield under your control this turn.";
const MOAN: &str = "Create two 2/2 black Zombie creature tokens.\nFlashback {5}{B}{B} (You may cast this card from your graveyard for its flashback cost. Then exile it.)";
const CLOUDSHIFT: &str =
    "Exile target creature you control, then return that card to the battlefield under your control.";
const BOLT: &str = "Lightning Bolt deals 3 damage to any target.";
const MURDER: &str = "Destroy target creature.";
const CAVALIER: &str = "This creature has first strike as long as another Knight entered the battlefield under your control this turn.";
const ELK: &str = "As long as you had another creature enter the battlefield under your control this turn, this creature has trample and indestructible.";
const TRAPFINDER: &str = "This creature can't be blocked if you had another Cleric, Rogue, Warrior, or Wizard enter the battlefield under your control this turn.\nAt the beginning of combat on your turn, if you have a full party, creatures you control gain \"Whenever this creature deals combat damage to a player, draw a card\" until end of turn.";

fn scenario() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_life(player, 50);
        scenario.with_library_top(player, &["Plains"; 8]);
    }
    scenario
}

fn geralf_card(card: &mut CardBuilder<'_>) -> ObjectId {
    card.as_legendary()
        .with_subtypes(vec!["Human", "Warlock"])
        .with_mana_cost(ManaCost::zero())
        .from_oracle_text(GERALF)
        .id()
}

fn battlefield_geralf(scenario: &mut GameScenario) -> ObjectId {
    geralf_card(&mut scenario.add_creature(P0, "Geralf, the Fleshwright", 2, 3))
}

// Hand cards cost {0}: payment is not under test.
fn creature(
    scenario: &mut GameScenario,
    player: PlayerId,
    (name, power, toughness): (&str, i32, i32),
    subtypes: &[&str],
) -> ObjectId {
    scenario
        .add_creature_to_hand(player, name, power, toughness)
        .with_subtypes(subtypes.to_vec())
        .with_mana_cost(ManaCost::zero())
        .id()
}

fn zombie(scenario: &mut GameScenario, player: PlayerId) -> ObjectId {
    creature(scenario, player, ("Walking Corpse", 2, 2), &["Zombie"])
}

fn instant(scenario: &mut GameScenario, player: PlayerId, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(player, name, true, text)
        .with_mana_cost(ManaCost::zero())
        .id()
}

/// Enters without a cast, so Geralf's first ability stays silent. The entry is
/// recorded, but its enters triggers are not processed.
fn enter_uncast(runner: &mut GameRunner, id: ObjectId) {
    move_to_zone(runner.state_mut(), id, Zone::Battlefield, &mut Vec::new());
    assert!(entered_this_turn(runner.state(), id));
}

fn entered_this_turn(state: &GameState, id: ObjectId) -> bool {
    state
        .battlefield_entries_this_turn
        .iter()
        .any(|record| record.object_id == id)
}

fn counters(runner: &GameRunner, id: ObjectId) -> u32 {
    runner.state().objects[&id]
        .counters(Reader::Outside)
        .get(&CounterType::Plus1Plus1)
        .copied()
        .unwrap_or(0)
}

/// Battlefield tokens, oldest first.
fn tokens(runner: &GameRunner) -> Vec<ObjectId> {
    let state = runner.state();
    let mut tokens: Vec<_> = state
        .battlefield
        .iter()
        .copied()
        .filter(|id| state.objects[id].is_token)
        .collect();
    tokens.sort_by_key(|id| id.0);
    tokens
}

fn assert_zombie_rogue(runner: &GameRunner, id: ObjectId) {
    let token = &runner.state().objects[&id];
    assert_eq!(token.controller, P0);
    assert_eq!(token.copiable_base_power(Reader::Outside), Some(2));
    assert_eq!(token.copiable_base_toughness(Reader::Outside), Some(2));
    assert_eq!(token.card_types.subtypes, ["Zombie", "Rogue"]);
    assert_eq!(token.color.len(), 2);
    assert!(token.color.contains(&ManaColor::Blue));
    assert!(token.color.contains(&ManaColor::Black));
}

fn give_priority(runner: &mut GameRunner, player: PlayerId) {
    assert!(runner.state().stack.is_empty());
    if runner.state().priority_player != player {
        runner
            .act(GameAction::PassPriority)
            .expect("pass to caster");
    }
    assert_eq!(runner.state().waiting_for, WaitingFor::Priority { player });
}

fn has_keyword(runner: &GameRunner, id: ObjectId, keyword: &Keyword) -> bool {
    runner.state().objects[&id].has_keyword(keyword)
}

// CR 603.2 + CR 608.2k: every spell after the first makes a token, and each
// entering Zombie gets the counters itself. A token enters before the spell that
// caused it resolves.
#[test]
fn geralf_three_zombie_spells() {
    let mut scenario = scenario();
    let geralf = battlefield_geralf(&mut scenario);
    let zombies = [(); 3].map(|()| zombie(&mut scenario, P0));
    let mut runner = scenario.build();
    for id in zombies {
        runner.cast(id).resolve();
        assert_eq!(runner.state().objects[&id].zone, Zone::Battlefield);
    }
    let tokens = tokens(&runner);
    assert_eq!(tokens.len(), 2);
    for &id in &tokens {
        assert_zombie_rogue(&runner, id);
    }
    assert_eq!(zombies.map(|id| counters(&runner, id)), [0, 2, 4]);
    assert_eq!(
        [tokens[0], tokens[1]].map(|id| counters(&runner, id)),
        [1, 3]
    );
    assert_eq!(counters(&runner, geralf), 0);
}

// CR 601.2i: Geralf was the turn's first spell, so the next one triggers.
#[test]
fn geralf_counts_itself_as_first_spell() {
    let mut scenario = scenario();
    let geralf =
        geralf_card(&mut scenario.add_creature_to_hand(P0, "Geralf, the Fleshwright", 2, 3));
    let bears = creature(&mut scenario, P0, ("Grizzly Bears", 2, 2), &["Bear"]);
    let mut runner = scenario.build();
    runner.cast(geralf).resolve();
    assert!(tokens(&runner).is_empty());
    runner.cast(bears).resolve();
    let tokens = tokens(&runner);
    assert_eq!(tokens.len(), 1);
    assert_zombie_rogue(&runner, tokens[0]);
    assert_eq!(counters(&runner, tokens[0]), 0);
    assert_eq!(counters(&runner, geralf), 0);
}

// CR 102.1 + CR 603.2: "during your turn" excludes your spells on another turn.
#[test]
fn geralf_ignores_spells_on_opponents_turn() {
    let mut scenario = scenario();
    let geralf = battlefield_geralf(&mut scenario);
    let bolts = [(); 4].map(|()| instant(&mut scenario, P0, "Lightning Bolt", BOLT));
    let mut runner = scenario.build();
    for id in &bolts[..2] {
        runner.cast(*id).target_player(P1).resolve();
    }
    assert_eq!(tokens(&runner).len(), 1);
    for _ in 0..64 {
        if runner.state().active_player == P1 && runner.state().phase == Phase::PreCombatMain {
            break;
        }
        match runner.state().waiting_for {
            WaitingFor::Priority { .. } => {
                runner
                    .act(GameAction::PassPriority)
                    .expect("advance priority");
            }
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).expect("no attacks");
            }
            ref other => panic!("unexpected turn boundary: {other:?}"),
        }
    }
    assert_eq!(runner.state().active_player, P1);
    for id in &bolts[2..] {
        give_priority(&mut runner, P0);
        runner.cast(*id).target_player(P1).resolve();
    }
    assert_eq!(runner.life(P1), 38, "all four spells resolved");
    assert_eq!(tokens(&runner).len(), 1);
    assert_eq!(counters(&runner, geralf), 0);
}

// CR 603.2c: Zombies that enter together each trigger, and each sees the other.
#[test]
fn geralf_simultaneous_zombies_count_each_other() {
    let mut scenario = scenario();
    let geralf = battlefield_geralf(&mut scenario);
    let moan = scenario
        .add_spell_to_hand_from_oracle(P0, "Moan of the Unhallowed", false, MOAN)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(moan).resolve();
    let counts: Vec<_> = tokens(&runner)
        .into_iter()
        .map(|id| counters(&runner, id))
        .collect();
    assert_eq!(counts, [1, 1]);
    assert_eq!(counters(&runner, geralf), 0);
}

// CR 608.2i: a Zombie that has died still entered; an opponent's never counts.
#[test]
fn geralf_counts_departed_but_not_opposing_zombies() {
    let mut scenario = scenario();
    let geralf = battlefield_geralf(&mut scenario);
    let opposing = zombie(&mut scenario, P1);
    let dying = zombie(&mut scenario, P0);
    let entering = zombie(&mut scenario, P0);
    let murder = instant(&mut scenario, P1, "Murder", MURDER);
    let mut runner = scenario.build();
    enter_uncast(&mut runner, opposing);
    enter_uncast(&mut runner, dying);
    give_priority(&mut runner, P1);
    runner.cast(murder).target_object(dying).resolve();
    assert_eq!(runner.state().objects[&dying].zone, Zone::Graveyard);
    runner.cast(entering).resolve();
    assert!(tokens(&runner).is_empty());
    assert_eq!(counters(&runner, entering), 1);
    assert_eq!(counters(&runner, geralf), 0);
}

// CR 400.7: a blinked Zombie is a new object, so its earlier self is another Zombie.
#[test]
fn geralf_blinked_zombie_counts_its_earlier_entry() {
    let mut scenario = scenario();
    let geralf = battlefield_geralf(&mut scenario);
    let blinked = zombie(&mut scenario, P0);
    let cloudshift = instant(&mut scenario, P0, "Cloudshift", CLOUDSHIFT);
    let mut runner = scenario.build();
    enter_uncast(&mut runner, blinked);
    let incarnation = runner.state().objects[&blinked].incarnation;
    runner.cast(cloudshift).target_object(blinked).resolve();
    let returned = &runner.state().objects[&blinked];
    assert_eq!(returned.zone, Zone::Battlefield);
    assert_ne!(returned.incarnation, incarnation);
    assert!(tokens(&runner).is_empty());
    assert_eq!(counters(&runner, blinked), 1);
    assert_eq!(counters(&runner, geralf), 0);
}

// CR 603.6 + CR 400.7: "it" is only the Zombie that entered. Once that is gone,
// nothing gets counters.
#[test]
fn geralf_entrant_gone_before_resolution() {
    let mut scenario = scenario();
    let geralf = battlefield_geralf(&mut scenario);
    let earlier = zombie(&mut scenario, P0);
    let entering = zombie(&mut scenario, P0);
    let murder = instant(&mut scenario, P1, "Murder", MURDER);
    let mut runner = scenario.build();
    enter_uncast(&mut runner, earlier);
    runner.cast(entering).commit();
    runner.act(GameAction::PassPriority).expect("P0 passes");
    runner
        .act(GameAction::PassPriority)
        .expect("P1 passes; the Zombie resolves");
    assert_eq!(runner.state().objects[&entering].zone, Zone::Battlefield);
    let stack = &runner.state().stack;
    assert_eq!(stack.len(), 1);
    assert_eq!(stack[0].source_id, geralf);
    assert!(matches!(
        stack[0].kind,
        StackEntryKind::TriggeredAbility { .. }
    ));
    runner.act(GameAction::PassPriority).expect("P0 passes");
    runner.cast(murder).target_object(entering).resolve();
    assert!(runner.state().stack.is_empty());
    assert_eq!(runner.state().objects[&entering].zone, Zone::Graveyard);
    assert_eq!(
        [earlier, entering, geralf].map(|id| counters(&runner, id)),
        [0, 0, 0]
    );
}

// CR 400.7: per its ruling, a blinked Cavalier sees its earlier self as another Knight.
#[test]
fn swordsworn_cavalier_blinked_has_first_strike() {
    let mut scenario = scenario();
    let cavalier = scenario
        .add_creature_to_hand_from_oracle(P0, "Swordsworn Cavalier", 3, 1, CAVALIER)
        .with_subtypes(vec!["Human", "Knight"])
        .with_mana_cost(ManaCost::zero())
        .id();
    let cloudshift = instant(&mut scenario, P0, "Cloudshift", CLOUDSHIFT);
    let mut runner = scenario.build();
    runner.cast(cavalier).resolve();
    assert!(entered_this_turn(runner.state(), cavalier));
    assert!(!has_keyword(&runner, cavalier, &Keyword::FirstStrike));
    runner.cast(cloudshift).target_object(cavalier).resolve();
    assert_eq!(runner.state().objects[&cavalier].zone, Zone::Battlefield);
    assert!(has_keyword(&runner, cavalier, &Keyword::FirstStrike));
}

// CR 611.3a: the static follows each later entry, for its controller only.
#[test]
fn bellowing_elk_follows_your_entries() {
    let mut scenario = scenario();
    let elk = scenario
        .add_creature_from_oracle(P0, "Bellowing Elk", 4, 2, ELK)
        .with_subtypes(vec!["Elk"])
        .id();
    let viper = scenario
        .add_creature_to_hand(P1, "Ambush Viper", 2, 1)
        .with_subtypes(vec!["Snake"])
        .with_mana_cost(ManaCost::zero())
        .from_oracle_text_with_keywords(&["Flash", "Deathtouch"], "Flash\nDeathtouch")
        .id();
    let bears = ["Grizzly Bears", "Runeclaw Bear"]
        .map(|name| creature(&mut scenario, P0, (name, 2, 2), &["Bear"]));
    let mut runner = scenario.build();
    let gained = |runner: &GameRunner| {
        [Keyword::Trample, Keyword::Indestructible].map(|kw| has_keyword(runner, elk, &kw))
    };
    assert_eq!(gained(&runner), [false, false]);
    give_priority(&mut runner, P1);
    runner.cast(viper).resolve();
    assert!(entered_this_turn(runner.state(), viper));
    assert_eq!(gained(&runner), [false, false], "opponent's entry");
    for bear in bears {
        give_priority(&mut runner, P0);
        runner.cast(bear).resolve();
        assert_eq!(gained(&runner), [true, true], "own entry");
    }
}

// CR 509.1b: Trapfinder can't be blocked once another Warrior entered this turn.
#[test]
fn nimble_trapfinder_unblockable_after_warrior() {
    for cast_warrior in [true, false] {
        let mut scenario = scenario();
        let trapfinder = scenario
            .add_creature_from_oracle(P0, "Nimble Trapfinder", 2, 1, TRAPFINDER)
            .with_subtypes(vec!["Human", "Rogue"])
            .id();
        let bears = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
        let blocker = scenario.add_creature(P1, "Runeclaw Bear", 2, 2).id();
        let warrior = creature(
            &mut scenario,
            P0,
            ("Elvish Warrior", 2, 3),
            &["Elf", "Warrior"],
        );
        let mut runner = scenario.build();
        if cast_warrior {
            runner.cast(warrior).resolve();
            assert!(entered_this_turn(runner.state(), warrior));
        }
        runner.advance_to_combat();
        runner
            .declare_attackers(&[
                (trapfinder, AttackTarget::Player(P1)),
                (bears, AttackTarget::Player(P1)),
            ])
            .expect("both can attack");
        runner.pass_both_players();
        let WaitingFor::DeclareBlockers {
            valid_block_targets,
            ..
        } = &runner.state().waiting_for
        else {
            panic!("expected blocks, got {}", runner.waiting_for_kind());
        };
        let blockable = &valid_block_targets[&blocker];
        assert!(blockable.contains(&bears));
        assert_eq!(blockable.contains(&trapfinder), !cast_warrior);
        assert_eq!(
            runner.declare_blockers(&[(blocker, trapfinder)]).is_ok(),
            !cast_warrior
        );
    }
}
