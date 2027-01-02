//! CR 120.4c — "damage that would reduce your life total to less than N reduces
//! it to N instead" (Worship, Ali from Cairo, Angel's Grace) replaces what the
//! damage does to the life total. The damage itself is dealt in full, damage
//! from several sources at once cannot together pass the floor, and life gained
//! in the same damage event counts (CR 120.4d): the floor judges each loss
//! against the total the event began with and the gains the event holds.

use engine::game::combat::AttackTarget;
use engine::game::effects::deal_damage::DivisionDamage;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::events::GameEvent;
use engine::types::format::FormatConfig;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const WURMCOIL_ENGINE: &str = "Deathtouch, lifelink\nWhen this creature dies, create a 3/3 colorless Phyrexian Wurm artifact creature token with deathtouch and a 3/3 colorless Phyrexian Wurm artifact creature token with lifelink.";
const PHIAL_OF_GALADRIEL: &str = "If you would draw a card while you have no cards in hand, draw two cards instead.\nIf you would gain life while you have 5 or less life, you gain twice that much life instead.\n{T}: Add one mana of any color.";
const LEYLINE_OF_HOPE: &str = "If this card is in your opening hand, you may begin the game with it on the battlefield.\nIf you would gain life, you gain that much life plus 1 instead.\nAs long as you have at least 7 life more than your starting life total, creatures you control get +2/+2.";
const BOON_REFLECTION: &str = "If you would gain life, you gain twice that much life instead.";
const ANGELS_GRACE: &str = "Split second (As long as this spell is on the stack, players can't cast spells or activate abilities that aren't mana abilities.)\nYou can't lose the game this turn and your opponents can't win the game this turn. Until end of turn, damage that would reduce your life total to less than 1 reduces it to 1 instead.";
const SIGN_IN_BLOOD: &str = "Target player draws two cards and loses 2 life.";
const BASILISK_COLLAR: &str = "Equipped creature has deathtouch and lifelink. (Any amount of damage it deals to a creature is enough to destroy it. Damage dealt by this creature also causes you to gain that much life.)\nEquip {2}";
const PRODIGAL_PYROMANCER: &str = "{T}: This creature deals 1 damage to any target.";
const TAINTED_REMEDY: &str =
    "If an opponent would gain life, that player loses that much life instead.";
const KAMAHL_PIT_FIGHTER: &str = "Haste (This creature can attack and {T} as soon as it comes under your control.)\n{T}: Kamahl deals 3 damage to any target.";
const HARMS_WAY: &str = "The next 2 damage that a source of your choice would deal to you and/or permanents you control this turn is dealt to any target instead.";
const INTERVENTION_PACT: &str = "The next time a source of your choice would deal damage to you this turn, prevent that damage. You gain life equal to the damage prevented this way.\nAt the beginning of your next upkeep, pay {1}{W}{W}. If you don't, you lose the game.";
const WORSHIP: &str = "If you control a creature, damage that would reduce your life total to less than 1 reduces it to 1 instead.";
const ALI_FROM_CAIRO: &str =
    "Damage that would reduce your life total to less than 1 reduces it to 1 instead.";

fn wurmcoil_engine(scenario: &mut GameScenario, player: PlayerId) -> ObjectId {
    scenario
        .add_creature(player, "Wurmcoil Engine", 6, 6)
        .from_oracle_text_with_keywords(&["deathtouch", "lifelink"], WURMCOIL_ENGINE)
        .id()
}

fn sunstriker(scenario: &mut GameScenario, player: PlayerId) -> ObjectId {
    scenario
        .add_creature(player, "Ajani's Sunstriker", 2, 2)
        .with_keyword(Keyword::Lifelink)
        .id()
}

/// Pass priority until the defending side is asked to block.
fn pass_to_blocks(runner: &mut GameRunner) {
    while !matches!(
        runner.state().waiting_for,
        WaitingFor::DeclareBlockers { .. }
    ) {
        runner
            .act(GameAction::PassPriority)
            .expect("priority passes to blocks");
    }
}

/// Declare `attackers` against P1 and drive combat damage with no blocks.
fn attack_p1(runner: &mut GameRunner, attackers: &[ObjectId]) {
    runner.advance_to_combat();
    let attacks: Vec<_> = attackers
        .iter()
        .map(|&id| (id, AttackTarget::Player(P1)))
        .collect();
    runner.declare_attackers(&attacks).expect("attack is legal");
    runner.pass_both_players();
    runner.declare_blockers(&[]).expect("no blocks is legal");
    runner.combat_damage();
}

/// Two 3/3 attackers into a player at 3: each hit alone would leave less than 1,
/// and so would both together.
#[test]
fn worship_holds_against_two_simultaneous_attackers() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let first = scenario.add_vanilla(P0, 3, 3);
    let second = scenario.add_vanilla(P0, 3, 3);
    scenario.add_enchantment_from_oracle(P1, "Worship", WORSHIP);
    scenario.add_vanilla(P1, 0, 1);
    scenario.with_life(P1, 3);
    let mut runner = scenario.build();

    attack_p1(&mut runner, &[first, second]);

    assert_eq!(runner.life(P1), 1);
    assert!(!runner.state().players[1].is_eliminated);
}

/// CR 702.15b: the damage is dealt in full, so lifelink gains all of it even
/// though the life total stops at the floor.
#[test]
fn life_floor_leaves_lifelink_the_full_damage() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let attacker = wurmcoil_engine(&mut scenario, P0);
    scenario.add_creature_from_oracle(P1, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    scenario.with_life(P0, 20).with_life(P1, 3);
    let mut runner = scenario.build();

    attack_p1(&mut runner, &[attacker]);

    let gained = runner.life(P0) - 20;
    assert_eq!(gained, 6, "lifelink gains the damage, not the life lost");
    let dealt: u32 = runner
        .state()
        .damage_dealt_this_turn
        .iter()
        .filter(|record| record.target == TargetRef::Player(P1))
        .map(|record| record.amount)
        .sum();
    assert_eq!(dealt, 6, "the damage is dealt in full");
    assert_eq!(runner.life(P1), 1);
}

/// CR 810.9a: a Two-Headed Giant team shares one life total, so a floor on one
/// teammate also covers damage dealt to the other.
#[test]
fn life_floor_covers_a_two_headed_giant_teammate() {
    const TEAMMATE: PlayerId = PlayerId(1);
    let mut scenario = GameScenario::new_with_format(FormatConfig::two_headed_giant(), 4, 42);
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P0, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    scenario.with_life(P0, 2).with_life(TEAMMATE, 1);
    let bolt = scenario.add_bolt_to_hand(P0);
    let mut runner = scenario.build();

    runner.cast(bolt).target_player(TEAMMATE).resolve();

    assert_eq!(
        engine::game::players::team_life_total(runner.state(), P0),
        1
    );
}

/// The forecast that judges a divided or targeted hit reads the floor too, so a
/// floored player is not reported as killable.
#[test]
fn damage_forecast_reads_the_life_floor() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let source = scenario.add_vanilla(P0, 1, 1);
    scenario.add_creature_from_oracle(P1, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    scenario.with_life(P1, 3);
    let runner = scenario.build();

    let forecast = DivisionDamage::from_source(runner.state(), source)
        .try_forecast(&TargetRef::Player(P1), 5)
        .expect("a first probe is within budget");

    assert_eq!(forecast.life_loss, 2);
    assert!(!forecast.lethal_to_player);
}

const AWE_STRIKE: &str = "The next time target creature would deal damage this turn, prevent that damage. You gain life equal to the damage prevented this way.";
const BLOODLETTER: &str = "Flying\nIf an opponent would lose life during your turn, they lose twice that much life instead.";

/// Every life change reported for `player`, in order.
fn life_changes(events: &[GameEvent], player: PlayerId) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event {
            GameEvent::LifeChanged {
                player_id, amount, ..
            } if *player_id == player => Some(*amount),
            _ => None,
        })
        .collect()
}

/// P1 at 2 with Worship and a creature is attacked by two creatures and casts
/// Awe Strike on the second before blocks.
fn awe_strike_against_two_attackers(first_power: i32) -> (GameRunner, Vec<i32>) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let first = scenario.add_vanilla(P0, first_power, 5);
    let second = scenario.add_vanilla(P0, 5, 5);
    scenario.add_enchantment_from_oracle(P1, "Worship", WORSHIP);
    scenario.add_vanilla(P1, 0, 1);
    let awe_strike = scenario
        .add_spell_to_hand_from_oracle(P1, "Awe Strike", true, AWE_STRIKE)
        .id();
    scenario.with_life(P1, 2);
    let mut runner = scenario.build();

    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (first, AttackTarget::Player(P1)),
            (second, AttackTarget::Player(P1)),
        ])
        .expect("attack is legal");
    runner.act(GameAction::PassPriority).expect("P0 passes");
    runner.cast(awe_strike).target_object(second).resolve();
    runner.pass_both_players();
    runner.declare_blockers(&[]).expect("no blocks is legal");
    let outcome = runner.combat_damage();
    let changes = life_changes(outcome.events(), P1);
    (runner, changes)
}

/// CR 120.4d's own example: five life lost and five gained in one damage event
/// never takes the total below 1, so Worship doesn't apply.
#[test]
fn life_floor_counts_life_gained_from_prevented_damage() {
    let (runner, changes) = awe_strike_against_two_attackers(5);

    assert_eq!(changes, vec![-5, 5]);
    assert_eq!(runner.life(P1), 2);
}

/// The same with more damage than the gain covers: the floor keeps the net at 1.
#[test]
fn life_floor_applies_to_the_net_of_damage_and_gain() {
    let (runner, changes) = awe_strike_against_two_attackers(10);

    assert_eq!(changes, vec![-6, 5]);
    assert_eq!(runner.life(P1), 1);
}

/// CR 120.4d + CR 702.15b: a lifelink blocker's gain is part of the same damage
/// event as the unblocked attacker's life loss.
#[test]
fn life_floor_counts_lifelink_gained_at_the_same_time() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let unblocked = scenario.add_vanilla(P0, 5, 5);
    let blocked = scenario.add_vanilla(P0, 1, 9);
    scenario.add_creature_from_oracle(P1, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    let blocker = wurmcoil_engine(&mut scenario, P1);
    scenario.with_life(P1, 2);
    let mut runner = scenario.build();

    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (unblocked, AttackTarget::Player(P1)),
            (blocked, AttackTarget::Player(P1)),
        ])
        .expect("attack is legal");
    runner.pass_both_players();
    runner
        .declare_blockers(&[(blocker, blocked)])
        .expect("block is legal");
    let outcome = runner.combat_damage();

    assert_eq!(life_changes(outcome.events(), P1), vec![-5, 6]);
    assert_eq!(runner.life(P1), 3);
}

/// CR 904.5: Archenemy allies have their own life totals, so one ally's floor
/// does nothing for another.
#[test]
fn life_floor_does_not_cover_an_ally_with_a_separate_total() {
    const ALLY: PlayerId = PlayerId(2);
    let mut scenario = GameScenario::new_with_format(FormatConfig::archenemy(), 4, 42);
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P1, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    scenario.with_life(ALLY, 2);
    let bolt = scenario.add_bolt_to_hand(P0);
    let mut runner = scenario.build();

    let outcome = runner.cast(bolt).target_player(ALLY).resolve();

    assert_eq!(life_changes(outcome.events(), ALLY), vec![-3]);
    assert_eq!(runner.life(ALLY), -1);
}

/// P1 at 2 with Ali from Cairo takes 2 damage from a Bloodletter's controller,
/// choosing the replacement at `choice` first.
fn doubled_damage_against_a_floor(choice: usize) -> (String, i32) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P0, "Bloodletter of Aclazotz", 2, 4, BLOODLETTER);
    scenario.add_creature_from_oracle(P1, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    scenario.with_life(P1, 2);
    let shock = scenario
        .add_spell_to_hand_from_oracle(P0, "Shock", true, "Shock deals 2 damage to any target.")
        .id();
    let mut runner = scenario.build();

    runner.cast(shock).target_player(P1).resolve();

    let WaitingFor::ReplacementChoice {
        player, candidates, ..
    } = runner.state().waiting_for.clone()
    else {
        panic!(
            "expected an ordering choice, got {:?}",
            runner.state().waiting_for
        );
    };
    assert_eq!(player, P1, "the damaged player orders them");
    let chosen = format!("{:?}", candidates[choice]);
    runner
        .act(GameAction::ChooseReplacement { index: choice })
        .expect("a listed choice");
    let dealt: u32 = runner
        .state()
        .damage_dealt_this_turn
        .iter()
        .filter(|record| record.target == TargetRef::Player(P1))
        .map(|record| record.amount)
        .sum();
    assert_eq!(dealt, 2);
    (chosen, runner.life(P1))
}

/// CR 616.1 + CR 120.4c: the damaged player orders the floor against a doubler.
/// Floor first leaves 1 life lost, doubled to 2; doubling first leaves 4, floored
/// to 1.
#[test]
fn life_floor_is_ordered_against_other_changes_to_the_loss() {
    let outcomes = [
        doubled_damage_against_a_floor(0),
        doubled_damage_against_a_floor(1),
    ];
    for (chosen, life) in &outcomes {
        let expected = if chosen.contains("Ali from Cairo") {
            0
        } else {
            1
        };
        assert_eq!(*life, expected, "chose {chosen}");
    }
    assert_ne!(outcomes[0].1, outcomes[1].1);
}

/// Two floors reach the same total in either order, so there is nothing to ask.
#[test]
fn two_life_floors_apply_without_an_ordering_choice() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P1, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    scenario.add_enchantment_from_oracle(P1, "Worship", WORSHIP);
    scenario.with_life(P1, 2);
    let bolt = scenario.add_bolt_to_hand(P0);
    let mut runner = scenario.build();

    let outcome = runner.cast(bolt).target_player(P1).resolve();

    assert_eq!(life_changes(outcome.events(), P1), vec![-1]);
    assert_eq!(runner.life(P1), 1);
}

/// The same choice opens in the middle of combat damage, and the batch resumes
/// after the answer.
#[test]
fn life_floor_ordering_choice_resumes_combat() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let attacker = scenario.add_vanilla(P0, 2, 2);
    scenario.add_creature_from_oracle(P0, "Bloodletter of Aclazotz", 2, 4, BLOODLETTER);
    scenario.add_creature_from_oracle(P1, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    scenario.with_life(P1, 2);
    let mut runner = scenario.build();

    runner.advance_to_combat();
    runner
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .expect("attack is legal");
    runner.pass_both_players();
    runner.declare_blockers(&[]).expect("no blocks is legal");
    runner.combat_damage();

    let WaitingFor::ReplacementChoice { candidates, .. } = runner.state().waiting_for.clone()
    else {
        panic!(
            "expected an ordering choice, got {:?}",
            runner.state().waiting_for
        );
    };
    let doubler_first = candidates
        .iter()
        .position(|candidate| !format!("{candidate:?}").contains("Ali from Cairo"))
        .expect("the doubler is listed");
    runner
        .act(GameAction::ChooseReplacement {
            index: doubler_first,
        })
        .expect("a listed choice");
    runner.combat_damage();

    assert_eq!(runner.life(P1), 1);
    assert_eq!(runner.state().phase, Phase::EndCombat);
}

/// P1 at 2 with Worship, Phial of Galadriel and Ajani's Sunstriker, holding Awe
/// Strikes, attacked by a Colossapede for each of `powers`.
struct PhialBoard {
    runner: GameRunner,
    attackers: Vec<ObjectId>,
    striker: ObjectId,
    awe_strikes: Vec<ObjectId>,
}

fn phial_board(leyline: bool, powers: &[i32], players: u8) -> PhialBoard {
    let mut scenario = if players == 2 {
        GameScenario::new()
    } else {
        GameScenario::new_n_player(players, 42)
    };
    scenario.at_phase(Phase::PreCombatMain);
    let attackers = powers
        .iter()
        .map(|&power| scenario.add_creature(P0, "Colossapede", power, 5).id())
        .collect();
    scenario.add_enchantment_from_oracle(P1, "Worship", WORSHIP);
    scenario.add_artifact_from_oracle(P1, "Phial of Galadriel", PHIAL_OF_GALADRIEL);
    if leyline {
        scenario.add_enchantment_from_oracle(P1, "Leyline of Hope", LEYLINE_OF_HOPE);
    }
    let striker = sunstriker(&mut scenario, P1);
    let awe_strikes = (0..2)
        .map(|_| {
            scenario
                .add_spell_to_hand_from_oracle(P1, "Awe Strike", true, AWE_STRIKE)
                .id()
        })
        .collect();
    scenario.with_life(P1, 2);
    PhialBoard {
        runner: scenario.build(),
        attackers,
        striker,
        awe_strikes,
    }
}

impl PhialBoard {
    /// Attack, Awe Strike the first `prevented` attackers, block the first one
    /// with the Sunstriker if `block`, and run combat damage. Returns its events.
    fn fight(&mut self, prevented: usize, block: bool) -> Vec<GameEvent> {
        let attacks: Vec<_> = self
            .attackers
            .iter()
            .map(|&id| (id, AttackTarget::Player(P1)))
            .collect();
        self.runner.advance_to_combat();
        self.runner
            .declare_attackers(&attacks)
            .expect("attack is legal");
        for index in 0..prevented {
            self.runner
                .act(GameAction::PassPriority)
                .expect("the active player passes");
            self.runner
                .cast(self.awe_strikes[index])
                .target_object(self.attackers[index])
                .resolve();
        }
        pass_to_blocks(&mut self.runner);
        let blocks: Vec<_> = block
            .then_some((self.striker, self.attackers[0]))
            .into_iter()
            .collect();
        self.runner
            .declare_blockers(&blocks)
            .expect("block is legal");
        self.runner.combat_damage().events().to_vec()
    }
}

/// Save the game and load it again.
fn reload(runner: &GameRunner) -> GameRunner {
    let json = serde_json::to_string(runner.state()).expect("the prompt saves");
    GameRunner::from_state(serde_json::from_str(&json).expect("the save loads"))
}

/// Answer each ordering choice by applying the replacement named next in `order`
/// first, after saving and loading the prompt. Appends the events.
fn answer_choices(runner: &mut GameRunner, order: &[&str], events: &mut Vec<GameEvent>) -> usize {
    let mut answered = 0;
    while let WaitingFor::ReplacementChoice { candidates, .. } = runner.state().waiting_for.clone()
    {
        *runner = reload(runner);
        let name = order[answered];
        let index = candidates
            .iter()
            .position(|candidate| format!("{candidate:?}").contains(name))
            .unwrap_or_else(|| panic!("{name} is not offered: {candidates:?}"));
        let result = runner
            .act(GameAction::ChooseReplacement { index })
            .expect("a listed choice");
        events.extend(result.events);
        answered += 1;
    }
    answered
}

/// CR 120.4c + CR 616.1: the prevention's gain and the lifelink gain belong to
/// one damage event, so Phial of Galadriel doubles both while the player is still
/// at 2: 2 + 10 + 4 - 5.
#[test]
fn life_floor_doubles_every_gain_of_the_damage_event() {
    let mut board = phial_board(false, &[5, 5], 2);

    let events = board.fight(1, true);

    // The gains are simultaneous: Sunstriker's 2 and Awe Strike's 5, each doubled.
    assert_eq!(life_changes(&events, P1), vec![-5, 10, 4]);
    assert_eq!(board.runner.life(P1), 11);
}

/// CR 616.1: each of the two gains asks its own ordering, and the floor counts
/// what was chosen, across a save and load at each prompt.
#[test]
fn life_floor_counts_each_gain_as_its_player_ordered_it() {
    let cases = [
        (["Leyline", "Leyline"], 15),
        (["Phial", "Phial"], 13),
        (["Leyline", "Phial"], 14),
        (["Phial", "Leyline"], 14),
    ];
    for (order, life) in cases {
        let mut board = phial_board(true, &[5, 5], 2);
        let mut events = board.fight(1, true);

        let answered = answer_choices(&mut board.runner, &order, &mut events);
        board.runner.combat_damage();

        assert_eq!(answered, 2, "{order:?}");
        assert_eq!(board.runner.life(P1), life, "{order:?}");
        assert_eq!(board.runner.state().phase, Phase::EndCombat, "{order:?}");
    }
}

/// CR 120.4d: two preventions each hold their gain for the same event, and the
/// floor counts both: 2 - 25 + 12 + 12.
#[test]
fn life_floor_holds_two_prevention_gains_together() {
    let mut board = phial_board(true, &[5, 5, 30], 2);
    let mut events = board.fight(2, false);

    let answered = answer_choices(&mut board.runner, &["Leyline", "Leyline"], &mut events);
    board.runner.combat_damage();

    assert_eq!(answered, 2);
    assert_eq!(board.runner.life(P1), 1);
}

/// CR 104.3a + CR 616.1: the player conceding at their own ordering prompt drops
/// their gain and their loss, and combat finishes for the rest.
#[test]
fn concede_at_the_prevention_gain_choice_finishes_combat() {
    let mut board = phial_board(true, &[5, 5], 3);
    board.fight(1, true);
    assert!(matches!(
        board.runner.state().waiting_for,
        WaitingFor::ReplacementChoice { player: P1, .. }
    ));

    board
        .runner
        .act(GameAction::Concede { player_id: P1 })
        .expect("a player may concede");
    board.runner.combat_damage();

    assert!(board.runner.state().players[1].is_eliminated);
    assert!(
        !matches!(
            board.runner.state().waiting_for,
            WaitingFor::ReplacementChoice { .. }
        ),
        "{:?}",
        board.runner.state().waiting_for
    );
    assert!(board.runner.state().pending_combat_lifelink.is_none());
}

/// A bystander conceding at the prompt leaves the choice and its result alone.
#[test]
fn a_bystander_conceding_keeps_the_gain_choice() {
    let mut board = phial_board(true, &[5, 5], 3);
    let mut events = board.fight(1, true);
    board
        .runner
        .act(GameAction::Concede {
            player_id: PlayerId(2),
        })
        .expect("a player may concede");

    let answered = answer_choices(&mut board.runner, &["Leyline", "Leyline"], &mut events);
    board.runner.combat_damage();

    assert_eq!(answered, 2);
    assert_eq!(board.runner.life(P1), 15);
}

/// Awe Strike cast by the attacking player gains them the life: the floored
/// player holds no gain from it and loses down to 1.
#[test]
fn life_floor_ignores_a_prevention_gain_of_another_player() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let first = scenario.add_vanilla(P0, 5, 5);
    let second = scenario.add_vanilla(P0, 5, 5);
    scenario.add_enchantment_from_oracle(P1, "Worship", WORSHIP);
    scenario.add_vanilla(P1, 0, 1);
    let awe_strike = scenario
        .add_spell_to_hand_from_oracle(P0, "Awe Strike", true, AWE_STRIKE)
        .id();
    scenario.with_life(P0, 20).with_life(P1, 2);
    let mut runner = scenario.build();

    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (first, AttackTarget::Player(P1)),
            (second, AttackTarget::Player(P1)),
        ])
        .expect("attack is legal");
    runner.cast(awe_strike).target_object(second).resolve();
    runner.pass_both_players();
    runner.declare_blockers(&[]).expect("no blocks is legal");
    runner.combat_damage();

    assert_eq!(runner.life(P1), 1);
    assert_eq!(runner.life(P0), 25);
}

/// A floor protects a total that was at least 1 when the damage event began.
/// This one was 0, so a gain in the same event doesn't bring it under the floor:
/// 0 + 2 - 5.
#[test]
fn life_floor_does_not_catch_a_player_who_started_below_it() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let unblocked = scenario.add_vanilla(P0, 5, 5);
    let blocked = scenario.add_vanilla(P0, 1, 5);
    let sign_in_blood = scenario
        .add_spell_to_hand_from_oracle(P0, "Sign in Blood", false, SIGN_IN_BLOOD)
        .id();
    let grace = scenario
        .add_spell_to_hand(P1, "Angel's Grace", true)
        .from_oracle_text_with_keywords(&["Split second"], ANGELS_GRACE)
        .id();
    let striker = sunstriker(&mut scenario, P1);
    scenario.with_library_top(P1, &["First", "Second"]);
    scenario.with_life(P1, 2);
    let mut runner = scenario.build();

    runner.act(GameAction::PassPriority).expect("P0 passes");
    runner.cast(grace).resolve();
    runner.cast(sign_in_blood).target_player(P1).resolve();
    assert_eq!(runner.life(P1), 0);

    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (unblocked, AttackTarget::Player(P1)),
            (blocked, AttackTarget::Player(P1)),
        ])
        .expect("attack is legal");
    runner.pass_both_players();
    runner
        .declare_blockers(&[(striker, blocked)])
        .expect("block is legal");
    runner.combat_damage();

    assert_eq!(runner.life(P1), -3);
    assert!(!runner.state().players[1].is_eliminated);
}

/// Equip the Collar on the battlefield to `creature` through its ability.
fn equip(runner: &mut GameRunner, collar: ObjectId, creature: ObjectId) {
    runner
        .act(GameAction::ActivateAbility {
            source_id: collar,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("Equip {2} is activatable");
    runner.resolve_top();
    if matches!(
        runner.state().waiting_for,
        WaitingFor::TargetSelection { .. }
    ) {
        runner
            .act(GameAction::SelectTargets {
                targets: vec![TargetRef::Object(creature)],
            })
            .expect("a legal creature to equip");
        runner.resolve_top();
    }
    assert!(runner.state().objects[&creature]
        .keywords
        .contains(&Keyword::Lifelink));
}

/// P0 at 1 with Ali from Cairo equips Basilisk Collar to Prodigal Pyromancer,
/// has `modifiers` among their life-gain replacements, and pings themself.
fn collar_self_ping(modifiers: &[(&str, &str)]) -> GameRunner {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P0, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    let pyromancer = scenario
        .add_creature_from_oracle(P0, "Prodigal Pyromancer", 1, 1, PRODIGAL_PYROMANCER)
        .id();
    let collar = scenario
        .add_artifact_from_oracle(P0, "Basilisk Collar", BASILISK_COLLAR)
        .with_subtypes(vec!["Equipment"])
        .id();
    for (name, text) in modifiers {
        scenario.add_enchantment_from_oracle(P0, name, text);
    }
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Red, ObjectId(0), false, vec![]); 2],
    );
    scenario.with_life(P0, 1);
    let mut runner = scenario.build();

    equip(&mut runner, collar, pyromancer);
    runner.activate(pyromancer, 0).target_player(P0).resolve();
    runner
}

/// CR 702.15b + CR 120.4c: the ping's lifelink gain is part of the same damage
/// event as its life loss, so nothing reduces the total below 1: 1 - 1 + 1.
#[test]
fn life_floor_counts_the_lifelink_of_the_hit_it_judges() {
    let runner = collar_self_ping(&[]);

    assert_eq!(runner.life(P0), 1);
    assert!(!runner.state().players[0].is_eliminated);
}

/// A gain that a replacement changes is counted as changed: 1 - 1 + 2.
#[test]
fn life_floor_counts_a_replaced_lifelink_gain() {
    let runner = collar_self_ping(&[("Boon Reflection", BOON_REFLECTION)]);

    assert_eq!(runner.life(P0), 2);
}

/// Two replacements on the ping's gain ask their order after the loss, across a
/// save and load.
#[test]
fn life_floor_leaves_the_lifelink_ordering_choice_to_its_player() {
    for (first, life) in [("Boon Reflection", 3), ("Leyline", 4)] {
        let mut runner = collar_self_ping(&[
            ("Boon Reflection", BOON_REFLECTION),
            ("Leyline of Hope", LEYLINE_OF_HOPE),
        ]);

        let answered = answer_choices(&mut runner, &[first], &mut Vec::new());

        assert_eq!(answered, 1, "{first}");
        assert_eq!(runner.life(P0), life, "{first}");
    }
}

/// CR 810.9a: a teammate's lifelink gain is life for the shared total, and the
/// floor counts it: 2 + 2 - 3.
#[test]
fn life_floor_counts_a_teammate_lifelink_gain() {
    const DEFENDER: PlayerId = PlayerId(2);
    const TEAMMATE: PlayerId = PlayerId(3);
    let mut scenario = GameScenario::new_with_format(FormatConfig::two_headed_giant(), 4, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let unblocked = scenario.add_vanilla(P0, 5, 5);
    let blocked = scenario.add_vanilla(P0, 1, 5);
    scenario.add_creature_from_oracle(DEFENDER, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    let striker = sunstriker(&mut scenario, TEAMMATE);
    scenario.with_life(DEFENDER, 1).with_life(TEAMMATE, 1);
    let mut runner = scenario.build();

    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (unblocked, AttackTarget::Player(DEFENDER)),
            (blocked, AttackTarget::Player(DEFENDER)),
        ])
        .expect("attack is legal");
    pass_to_blocks(&mut runner);
    // CR 805.10d: the defending team blocks; the engine asks each teammate.
    runner
        .declare_blockers(&[])
        .expect("the defender blocks nothing");
    runner
        .declare_blockers(&[(striker, blocked)])
        .expect("a teammate may block");
    runner.combat_damage();

    assert_eq!(
        engine::game::players::team_life_total(runner.state(), DEFENDER),
        1
    );
}

/// CR 616.1: the loss keeps what the event holds while its ordering waits, across
/// a save and load. Doubling first floors 20 to 3; the floor first loses 3,
/// doubled to 6.
#[test]
fn life_floor_ordering_keeps_the_held_gain_across_a_pause() {
    for (floor_first, life) in [(false, 1), (true, -2)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let unblocked = scenario.add_vanilla(P0, 10, 10);
        let blocked = scenario.add_vanilla(P0, 1, 5);
        scenario.add_creature_from_oracle(P0, "Bloodletter of Aclazotz", 2, 4, BLOODLETTER);
        scenario.add_creature_from_oracle(P1, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
        let striker = sunstriker(&mut scenario, P1);
        scenario.with_life(P1, 2);
        let mut runner = scenario.build();

        runner.advance_to_combat();
        runner
            .declare_attackers(&[
                (unblocked, AttackTarget::Player(P1)),
                (blocked, AttackTarget::Player(P1)),
            ])
            .expect("attack is legal");
        runner.pass_both_players();
        runner
            .declare_blockers(&[(striker, blocked)])
            .expect("block is legal");
        runner.combat_damage();

        let mut runner = reload(&runner);
        let WaitingFor::ReplacementChoice { candidates, .. } = runner.state().waiting_for.clone()
        else {
            panic!(
                "expected an ordering choice, got {:?}",
                runner.state().waiting_for
            );
        };
        let index = candidates
            .iter()
            .position(|candidate| {
                format!("{candidate:?}").contains("Ali from Cairo") == floor_first
            })
            .expect("both are listed");
        runner
            .act(GameAction::ChooseReplacement { index })
            .expect("a listed choice");
        runner.combat_damage();

        assert_eq!(runner.life(P1), life, "floor first: {floor_first}");
    }
}

/// No floor is checked while none is in play, and a damage event's own life loss
/// reads only damage replacements from the replacement index, so unrelated
/// permanents add nothing. (Combat also forecasts whether a hit will ask for a
/// choice, which walks the board as every such forecast does.)
#[test]
fn life_floor_lookup_does_not_grow_with_the_board() {
    let work = |worship_zone: Option<Zone>, others: usize, combat: bool| {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.add_vanilla(P1, 0, 1);
        let attacker = scenario.add_vanilla(P0, 2, 2);
        for _ in 0..others {
            scenario.add_enchantment_from_oracle(P0, "Boon Reflection", BOON_REFLECTION);
        }
        match worship_zone {
            Some(Zone::Battlefield) => {
                scenario.add_enchantment_from_oracle(P1, "Worship", WORSHIP);
            }
            Some(_) => {
                scenario
                    .add_spell_to_hand_from_oracle(P1, "Worship", false, WORSHIP)
                    .as_enchantment();
            }
            None => {}
        }
        let bolt = scenario.add_bolt_to_hand(P0);
        let mut runner = scenario.build();
        let (_, work) = engine::game::replacement::measure_replacement_work(|| {
            if combat {
                attack_p1(&mut runner, &[attacker]);
            } else {
                runner.cast(bolt).target_player(P1).resolve();
            }
        });
        assert!(runner.life(P1) < 20, "damage was dealt");
        (work.life_floor_checks, work.life_floor_definitions_read)
    };

    assert_eq!(work(None, 5, false), (0, 0));
    assert_eq!(work(None, 5, true).0, 0);
    // A floor card in hand is read from the index and found not to function.
    let in_hand = work(Some(Zone::Hand), 0, false);
    assert_eq!(in_hand.0, 0);
    assert_eq!(work(Some(Zone::Hand), 5, false), in_hand);
    assert_eq!(work(Some(Zone::Hand), 5, true).0, 0);
    let in_play = work(Some(Zone::Battlefield), 0, false);
    assert!(in_play.0 > 0);
    assert_eq!(work(Some(Zone::Battlefield), 5, false), in_play);
    assert!(work(Some(Zone::Battlefield), 5, true).0 > 0);
}

/// A lifelink gain that a replacement turns into a loss (Tainted Remedy) is not
/// life the event holds: the floor stops the ping at 1, and the Remedy's own
/// loss, which no damage causes, takes the last point.
#[test]
fn life_floor_does_not_count_a_lifelink_gain_turned_into_a_loss() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P0, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    let pyromancer = scenario
        .add_creature_from_oracle(P0, "Prodigal Pyromancer", 1, 1, PRODIGAL_PYROMANCER)
        .id();
    let collar = scenario
        .add_artifact_from_oracle(P0, "Basilisk Collar", BASILISK_COLLAR)
        .with_subtypes(vec!["Equipment"])
        .id();
    scenario.add_enchantment_from_oracle(P1, "Tainted Remedy", TAINTED_REMEDY);
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Red, ObjectId(0), false, vec![]); 2],
    );
    scenario.with_life(P0, 1);
    let mut runner = scenario.build();

    equip(&mut runner, collar, pyromancer);
    let outcome = runner.activate(pyromancer, 0).target_player(P0).resolve();

    assert_eq!(life_changes(outcome.events(), P0), vec![-1]);
    assert_eq!(outcome.state().players[0].life, 0);
}

/// CR 614.9 + CR 702.15b: Harm's Way splits one lifelink hit into two. Only 1
/// damage reaches the floored player, and the whole 3 life is gained in the same
/// event: 1 - 1 + 3.
#[test]
fn life_floor_counts_the_lifelink_of_a_split_hit() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P0, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    let kamahl = scenario
        .add_creature(P0, "Kamahl, Pit Fighter", 6, 1)
        .from_oracle_text_with_keywords(&["haste"], KAMAHL_PIT_FIGHTER)
        .id();
    let collar = scenario
        .add_artifact_from_oracle(P0, "Basilisk Collar", BASILISK_COLLAR)
        .with_subtypes(vec!["Equipment"])
        .id();
    let harms_way = scenario
        .add_spell_to_hand_from_oracle(P0, "Harm's Way", true, HARMS_WAY)
        .id();
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Red, ObjectId(0), false, vec![]); 2],
    );
    scenario.with_life(P0, 1).with_life(P1, 20);
    let mut runner = scenario.build();

    equip(&mut runner, collar, kamahl);
    runner.cast(harms_way).target_player(P1).resolve();
    runner
        .act(GameAction::ChooseDamageSource { source: kamahl })
        .expect("Harm's Way asks for its source");
    runner.activate(kamahl, 0).target_player(P0).resolve();

    assert_eq!(runner.life(P1), 18);
    assert_eq!(runner.life(P0), 3);
}

/// CR 101.4 + CR 616.1: the prevention's gain joins the same ordering as the
/// lifelink gains, so the active player chooses before the defender does.
#[test]
fn prevention_gain_choice_waits_for_the_active_players_lifelink_choice() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let lifelinker = wurmcoil_engine(&mut scenario, P0);
    let prevented = scenario.add_vanilla(P0, 5, 5);
    for player in [P0, P1] {
        scenario.add_enchantment_from_oracle(player, "Boon Reflection", BOON_REFLECTION);
        scenario.add_enchantment_from_oracle(player, "Leyline of Hope", LEYLINE_OF_HOPE);
    }
    scenario.add_enchantment_from_oracle(P1, "Worship", WORSHIP);
    scenario.add_vanilla(P1, 0, 1);
    let awe_strike = scenario
        .add_spell_to_hand_from_oracle(P1, "Awe Strike", true, AWE_STRIKE)
        .id();
    scenario.with_life(P0, 20).with_life(P1, 2);
    let mut runner = scenario.build();

    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (lifelinker, AttackTarget::Player(P1)),
            (prevented, AttackTarget::Player(P1)),
        ])
        .expect("attack is legal");
    runner.act(GameAction::PassPriority).expect("P0 passes");
    runner.cast(awe_strike).target_object(prevented).resolve();
    pass_to_blocks(&mut runner);
    runner.declare_blockers(&[]).expect("no blocks is legal");
    runner.combat_damage();

    let mut asked = Vec::new();
    while let WaitingFor::ReplacementChoice {
        player, candidates, ..
    } = runner.state().waiting_for.clone()
    {
        asked.push(player);
        let index = candidates
            .iter()
            .position(|candidate| format!("{candidate:?}").contains("Leyline"))
            .expect("the Leyline is offered");
        runner
            .act(GameAction::ChooseReplacement { index })
            .expect("a listed choice");
    }
    runner.combat_damage();

    assert_eq!(asked, vec![P0, P1]);
    assert_eq!(runner.life(P0), 34);
    assert_eq!(runner.life(P1), 8);
}

/// Intervention Pact's gain is part of the damage event like Awe Strike's, and
/// its next-upkeep payment is still set up: 2 - 6 + 5.
#[test]
fn life_floor_counts_the_gain_of_intervention_pact() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let unprevented = scenario.add_vanilla(P0, 10, 10);
    let prevented = scenario.add_vanilla(P0, 5, 5);
    scenario.add_enchantment_from_oracle(P1, "Worship", WORSHIP);
    scenario.add_vanilla(P1, 0, 1);
    let pact = scenario
        .add_spell_to_hand_from_oracle(P1, "Intervention Pact", true, INTERVENTION_PACT)
        .id();
    scenario.with_life(P1, 2);
    let mut runner = scenario.build();

    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (unprevented, AttackTarget::Player(P1)),
            (prevented, AttackTarget::Player(P1)),
        ])
        .expect("attack is legal");
    runner.act(GameAction::PassPriority).expect("P0 passes");
    runner.cast(pact).resolve();
    runner
        .act(GameAction::ChooseDamageSource { source: prevented })
        .expect("the Pact asks for its source");
    assert!(runner.state().delayed_triggers.is_empty());
    pass_to_blocks(&mut runner);
    runner.declare_blockers(&[]).expect("no blocks is legal");
    runner.combat_damage();

    assert_eq!(runner.life(P1), 1);
    assert_eq!(runner.state().delayed_triggers.len(), 1);
}

/// The forecast of a lifelink source hitting its own floored controller counts
/// the gain, so it isn't reported lethal.
#[test]
fn damage_forecast_counts_the_lifelink_of_a_self_hit() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let source = wurmcoil_engine(&mut scenario, P0);
    scenario.add_creature_from_oracle(P0, "Ali from Cairo", 0, 1, ALI_FROM_CAIRO);
    scenario.with_life(P0, 1);
    let runner = scenario.build();

    let forecast = DivisionDamage::from_source(runner.state(), source)
        .try_forecast(&TargetRef::Player(P0), 1)
        .expect("a first probe is within budget");

    assert_eq!(forecast.life_loss, 1);
    assert!(!forecast.lethal_to_player);
}

/// Pass priority until `player` holds it.
fn pass_to(runner: &mut GameRunner, player: PlayerId) {
    while !matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { player: holder } if holder == player
    ) {
        runner
            .act(GameAction::PassPriority)
            .expect("priority passes around");
    }
}

/// CR 101.4: an earlier defender orders their prevention gain before a later
/// floored defender does, though the earlier one has no floor to hold it for.
#[test]
fn prevention_gain_choices_of_two_defenders_follow_turn_order() {
    const P2: PlayerId = PlayerId(2);
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let at_p1 = scenario.add_vanilla(P0, 5, 5);
    let at_p2 = scenario.add_vanilla(P0, 20, 20);
    let prevented_at_p2 = scenario.add_vanilla(P0, 5, 5);
    let mut awe_strikes = Vec::new();
    for player in [P1, P2] {
        scenario.add_enchantment_from_oracle(player, "Boon Reflection", BOON_REFLECTION);
        scenario.add_enchantment_from_oracle(player, "Leyline of Hope", LEYLINE_OF_HOPE);
        awe_strikes.push(
            scenario
                .add_spell_to_hand_from_oracle(player, "Awe Strike", true, AWE_STRIKE)
                .id(),
        );
    }
    scenario.add_enchantment_from_oracle(P2, "Worship", WORSHIP);
    scenario.add_vanilla(P2, 0, 1);
    scenario.with_life(P1, 20).with_life(P2, 2);
    let mut runner = scenario.build();

    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (at_p1, AttackTarget::Player(P1)),
            (at_p2, AttackTarget::Player(P2)),
            (prevented_at_p2, AttackTarget::Player(P2)),
        ])
        .expect("attack is legal");
    pass_to(&mut runner, P1);
    runner.cast(awe_strikes[0]).target_object(at_p1).resolve();
    pass_to(&mut runner, P2);
    runner
        .cast(awe_strikes[1])
        .target_object(prevented_at_p2)
        .resolve();
    pass_to_blocks(&mut runner);
    while matches!(
        runner.state().waiting_for,
        WaitingFor::DeclareBlockers { .. }
    ) {
        runner.declare_blockers(&[]).expect("no blocks is legal");
    }
    runner.combat_damage();

    let mut asked = Vec::new();
    while let WaitingFor::ReplacementChoice {
        player, candidates, ..
    } = runner.state().waiting_for.clone()
    {
        asked.push(player);
        let index = candidates
            .iter()
            .position(|candidate| format!("{candidate:?}").contains("Leyline"))
            .expect("the Leyline is offered");
        runner
            .act(GameAction::ChooseReplacement { index })
            .expect("a listed choice");
    }
    runner.combat_damage();

    assert_eq!(asked, vec![P1, P2]);
    assert_eq!(runner.life(P1), 32);
    assert_eq!(runner.life(P2), 1);
}
