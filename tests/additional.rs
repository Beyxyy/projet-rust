use tactical_arena::{ai::*, model::*, service::Shared};

fn controls() -> [Controller; 2] {
    [
        Controller::Human,
        Controller::Ai {
            difficulty: Difficulty::Recruit,
            parallel: true,
        },
    ]
}

fn game() -> Game {
    Game::new(42, [People::Romans, People::Carthaginians], controls())
}

fn clear() -> Game {
    let mut game = game();
    game.tiles = [[Tile::Grass; SIZE]; SIZE];
    for unit in &mut game.units {
        unit.pos = Pos::new(if unit.team == Team::Blue { 1 } else { 6 }, unit.id % 6 + 1);
    }
    game
}

fn act(unit: u8, to: Option<Pos>, effect: Effect) -> Action {
    Action::Activate { unit, to, effect }
}

#[test]
fn bonus_is_recomputed_from_base() {
    let peoples = [
        People::Romans,
        People::Carthaginians,
        People::Persians,
        People::Numidians,
        People::Greeks,
        People::Egyptians,
        People::Sumerians,
        People::Germans,
    ];
    for people in peoples {
        for &kind in Kind::ALL {
            let expected = people.stats(kind);
            for _ in 0..3 {
                assert_eq!(people.stats(kind), expected);
            }
        }
    }
    assert_eq!(People::Romans.stats(Kind::Soldier).hp, 4);
    assert_eq!(Kind::Soldier.base().hp, 3);
}

#[test]
fn cavalry_diagonal_steps_cost_one_each() {
    let mut game = clear();
    for unit in &mut game.units {
        if unit.id != 4 {
            unit.hp = 0;
        }
    }
    game.units[4].pos = Pos::new(3, 3);
    let reachable = game.reachable(game.unit(4).unwrap());
    assert!(reachable.contains(&Pos::new(5, 5)));
    assert!(!reachable.contains(&Pos::new(6, 6)));
    assert!(!reachable.contains(&Pos::new(3, 3)));
}

#[test]
fn invalid_composite_volley_is_atomic() {
    let mut game = clear();
    let action = act(2, Some(Pos::new(2, 3)), Effect::Volley { target: 8 });
    let before = game.clone();
    assert_eq!(game.apply_action(action), Err(GameError::IllegalAction));
    assert_eq!(game, before);
    assert!(!game.unit(2).unwrap().special_used);
}

#[test]
fn terminal_search_has_no_action() {
    let mut game = clear();
    game.outcome = Outcome::Won(Team::Blue);
    assert_eq!(
        search_report(&game, 6, false),
        SearchReport {
            action: None,
            completed_depth: 0,
        }
    );
    assert_eq!(
        alpha_beta(&game, 6, Team::Blue, i32::MIN, i32::MAX),
        evaluate(&game, Team::Blue)
    );
}

#[test]
fn guard_also_absorbs_volley_damage() {
    let mut game = clear();
    game.units[8].pos = Pos::new(2, 1);
    game.apply_action(act(0, None, Effect::Guard)).unwrap();
    let volley = act(8, None, Effect::Volley { target: 0 });
    assert!(game.legal_actions().contains(&volley));
    game.apply_action(volley).unwrap();
    let defender = game.unit(0).unwrap();
    assert_eq!(defender.hp, 3);
    assert!(!defender.shield);
    assert!(game.unit(8).unwrap().special_used);
}

#[tokio::test]
async fn concurrent_revisions_commit_at_most_once() {
    let mut game = game();
    let movement = game
        .legal_actions()
        .iter()
        .find(|action| {
            matches!(
                action,
                Action::Activate {
                    to: Some(_),
                    effect: Effect::Wait,
                    ..
                }
            )
        })
        .copied()
        .unwrap();
    game.apply_action(movement).unwrap();
    let shared = Shared::new(game);
    let (current, stale) = tokio::join!(shared.ai_turn(0), shared.ai_turn(1));
    assert!(current.is_ok());
    assert!(stale.is_err());
    let session = shared.session.lock().await;
    assert_eq!(session.game.ply, 2);
    assert_eq!(session.revision, 1);
}

#[test]
fn material_evaluation_is_relative_and_terminal() {
    let mut game = clear();
    assert_eq!(
        evaluate_material(&game, Team::Blue),
        -evaluate_material(&game, Team::Red)
    );
    game.outcome = Outcome::Draw;
    assert_eq!(evaluate_material(&game, Team::Blue), 0);
    game.outcome = Outcome::Won(Team::Blue);
    assert!(evaluate_material(&game, Team::Blue) > 0);
    assert!(evaluate_material(&game, Team::Red) < 0);
}

#[test]
fn evaluator_comparison_preserves_parallel_equality() {
    let mut game = clear();
    for unit in &mut game.units {
        if unit.id != 2 && unit.id != 8 {
            unit.hp = 0;
        }
    }
    game.units[2].pos = Pos::new(1, 3);
    game.units[8].pos = Pos::new(2, 3);
    for evaluator in [evaluate_material as Evaluator, evaluate as Evaluator] {
        assert_eq!(
            search_report_with_evaluator(&game, 2, false, evaluator),
            search_report_with_evaluator(&game, 2, true, evaluator)
        );
    }
}

#[tokio::test]
async fn ai_vs_ai_uses_independent_depths() {
    let mut game = clear();
    game.controllers = [
        Controller::Ai {
            difficulty: Difficulty::Recruit,
            parallel: false,
        },
        Controller::Ai {
            difficulty: Difficulty::Scout,
            parallel: true,
        },
    ];
    let shared = Shared::new(game);
    let first = shared.ai_turn(0).await.unwrap();
    assert_eq!(first.game.turn, Team::Red);
    assert_eq!(first.revision, 1);
    let second = shared.ai_turn(1).await.unwrap();
    assert_eq!(second.game.turn, Team::Blue);
    assert_eq!(second.game.ply, 2);
    assert_eq!(second.revision, 2);
    assert!(second
        .game
        .log
        .iter()
        .any(|entry| entry.contains("profondeur 1")));
    assert!(second
        .game
        .log
        .iter()
        .any(|entry| entry.contains("profondeur 2")));
}
