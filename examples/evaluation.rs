use std::{hint::black_box, time::Instant};
use tactical_arena::{ai::*, model::*};

fn clear() -> Game {
    let mut game = Game::new(
        42,
        [People::Romans, People::Carthaginians],
        [Controller::Human; 2],
    );
    game.tiles = [[Tile::Grass; SIZE]; SIZE];
    for unit in &mut game.units {
        unit.pos = Pos::new(if unit.team == Team::Blue { 1 } else { 6 }, unit.id % 6 + 1);
    }
    game
}

fn only_units(game: &mut Game, ids: &[u8]) {
    for unit in &mut game.units {
        if !ids.contains(&unit.id) {
            unit.hp = 0;
        }
    }
}

fn compare(name: &str, game: &Game, depth: u8) {
    println!(
        "\n{name}, profondeur {depth}, scores matériel/position : {}/{}",
        evaluate_material(game, game.turn),
        evaluate(game, game.turn)
    );
    for (label, evaluator) in [
        ("matériel", evaluate_material as Evaluator),
        ("position", evaluate as Evaluator),
    ] {
        let start = Instant::now();
        let report = search_report_with_evaluator(game, depth, false, evaluator);
        println!("  {label}: {:?} en {:?}", report.action, start.elapsed());
    }
}

fn measure_cost(game: &Game) {
    let iterations = 100_000;
    println!("\nCoût de 100000 évaluations sur la position d’ouverture :");
    for (label, evaluator) in [
        ("matériel", evaluate_material as Evaluator),
        ("position", evaluate as Evaluator),
    ] {
        let mut checksum = 0_i32;
        let start = Instant::now();
        for _ in 0..iterations {
            checksum = checksum.wrapping_add(black_box(evaluator(black_box(game), game.turn)));
        }
        let elapsed = start.elapsed();
        println!(
            "  {label}: total {:?}, moyenne {:?}, checksum {checksum}",
            elapsed,
            elapsed / iterations
        );
    }
}

fn main() {
    let depth = std::env::args()
        .nth(1)
        .map(|value| value.parse::<u8>().expect("profondeur entière"))
        .unwrap_or(2);
    assert!((1..=4).contains(&depth));

    let opening = Game::new(
        42,
        [People::Romans, People::Carthaginians],
        [Controller::Human; 2],
    );
    compare("Ouverture", &opening, depth);
    measure_cost(&opening);

    let mut elimination = clear();
    only_units(&mut elimination, &[2, 8]);
    elimination.units[2].pos = Pos::new(1, 3);
    elimination.units[8].pos = Pos::new(2, 3);
    compare("Élimination immédiate", &elimination, depth);

    let mut threatened = clear();
    threatened.units[0].pos = Pos::new(3, 3);
    threatened.units[0].hp = 1;
    threatened.units[8].pos = Pos::new(3, 6);
    compare("Soldat menacé par un archer", &threatened, depth);

    let mut protected_archer = clear();
    only_units(&mut protected_archer, &[0, 2, 6, 8, 10]);
    protected_archer.units[0].pos = Pos::new(2, 2);
    protected_archer.units[2].pos = Pos::new(3, 3);
    protected_archer.units[6].pos = Pos::new(5, 5);
    protected_archer.units[8].pos = Pos::new(5, 3);
    protected_archer.units[10].pos = Pos::new(4, 5);
    compare("Archer à protéger", &protected_archer, depth);

    let mut blocked_cavalry = clear();
    only_units(&mut blocked_cavalry, &[2, 4, 6, 8]);
    blocked_cavalry.units[2].pos = Pos::new(1, 1);
    blocked_cavalry.units[4].pos = Pos::new(3, 3);
    blocked_cavalry.units[6].pos = Pos::new(3, 5);
    blocked_cavalry.units[8].pos = Pos::new(6, 6);
    blocked_cavalry.tiles[4][3] = Tile::Rock;
    blocked_cavalry.tiles[3][4] = Tile::Rock;
    compare("Cavalier bloqué", &blocked_cavalry, depth);
}
