//! Alpha-bêta sur des tours complets. Rayon seulement à la racine.
use crate::model::*;
use rayon::prelude::*;
use std::cmp::Reverse;

pub trait Strategy: Send {
    fn analyze(&mut self, game: &Game) -> SearchReport;

    fn choose_action(&mut self, game: &Game) -> Option<Action> {
        self.analyze(game).action
    }
}

pub struct SequentialStrategy {
    pub depth: u8,
}

pub struct ParallelStrategy {
    pub depth: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchReport {
    pub action: Option<Action>,
    pub completed_depth: u8,
}

pub type Evaluator = fn(&Game, Team) -> i32;

const WIN_SCORE: i32 = 1_000_000;

fn kind_value(kind: Kind) -> i32 {
    match kind {
        Kind::Soldier => 100,
        Kind::Archer => 90,
        Kind::Cavalry => 110,
    }
}

fn material_team_score(game: &Game, team: Team) -> i32 {
    game.units
        .iter()
        .filter(|unit| unit.alive() && unit.team == team)
        .map(|unit| kind_value(unit.kind) + 12 * i32::from(unit.hp))
        .sum()
}

fn team_score(game: &Game, team: Team) -> i32 {
    let enemy_positions: Vec<Pos> = game
        .units
        .iter()
        .filter(|unit| unit.alive() && unit.team != team)
        .map(|unit| unit.pos)
        .collect();

    game.units
        .iter()
        .filter(|unit| unit.alive() && unit.team == team)
        .map(|unit| {
            let mut score = kind_value(unit.kind) + 12 * i32::from(unit.hp);
            if !unit.special_used {
                score += 15;
            }
            if unit.shield {
                score += 8;
            }
            let engagement_range = u16::from(unit.stats.range.saturating_add(unit.stats.movement));
            let threats = enemy_positions
                .iter()
                .filter(|&&pos| unit.pos.distance(pos) <= engagement_range)
                .count() as i32;
            score + 5 * threats
        })
        .sum()
}

fn outcome_score(game: &Game, root: Team, playing_score: i32) -> i32 {
    match game.outcome {
        Outcome::Won(winner) => {
            if winner == root {
                WIN_SCORE
            } else {
                -WIN_SCORE
            }
        }
        Outcome::Draw => 0,
        Outcome::Playing => playing_score,
    }
}

pub fn evaluate_material(game: &Game, root: Team) -> i32 {
    let score = material_team_score(game, root) - material_team_score(game, root.other());
    outcome_score(game, root, score)
}

/// Score toujours exprimé du point de vue du camp racine.
pub fn evaluate(game: &Game, root: Team) -> i32 {
    let score = team_score(game, root) - team_score(game, root.other());
    outcome_score(game, root, score)
}

fn action_priority(game: &Game, action: &Action) -> i32 {
    let Action::Activate { unit, to, effect } = action else {
        return 0;
    };
    let mut priority = match effect {
        Effect::Wait => 1,
        Effect::Guard => 2,
        Effect::Attack { .. } => 4,
        Effect::Volley { .. } | Effect::Charge { .. } => 5,
    };
    if to.is_some() {
        priority += 1;
    }

    if let Some(target_id) = effect.target() {
        let empowered = matches!(*effect, Effect::Volley { .. } | Effect::Charge { .. });
        let damage = game.unit(*unit).map_or(0, |active| {
            i32::from(active.stats.attack) + if empowered { 1 } else { 0 }
        });
        if let Some(target) = game.unit(target_id) {
            let damage = if target.shield {
                (damage - 1).max(0)
            } else {
                damage
            };
            if damage >= i32::from(target.hp) {
                priority += 20;
            }
        }
    }
    priority
}

/// Ordre de recherche : éliminations, attaques, rapprochement, garde, passage.
/// Aucun coup légal n'est supprimé : l'ordre ne modifie pas le résultat exact.
fn ordered_actions(game: &Game) -> Vec<Action> {
    let mut actions = game.legal_actions();
    actions.sort_by_key(|action| Reverse(action_priority(game, action)));
    actions
}

fn alpha_beta_with(
    game: &Game,
    depth: u8,
    root: Team,
    mut alpha: i32,
    mut beta: i32,
    evaluator: Evaluator,
) -> i32 {
    if depth == 0 || game.outcome != Outcome::Playing {
        return evaluator(game, root);
    }

    if game.turn == root {
        let mut value = i32::MIN;
        for action in ordered_actions(game) {
            let next = game.simulated(action);
            value = value.max(alpha_beta_with(
                &next,
                depth - 1,
                root,
                alpha,
                beta,
                evaluator,
            ));
            alpha = alpha.max(value);
            if alpha >= beta {
                break;
            }
        }
        value
    } else {
        let mut value = i32::MAX;
        for action in ordered_actions(game) {
            let next = game.simulated(action);
            value = value.min(alpha_beta_with(
                &next,
                depth - 1,
                root,
                alpha,
                beta,
                evaluator,
            ));
            beta = beta.min(value);
            if alpha >= beta {
                break;
            }
        }
        value
    }
}

pub fn alpha_beta(game: &Game, depth: u8, root: Team, alpha: i32, beta: i32) -> i32 {
    alpha_beta_with(game, depth, root, alpha, beta, evaluate)
}

fn score_action_with(game: &Game, action: Action, depth: u8, evaluator: Evaluator) -> i32 {
    let next = game.simulated(action);
    alpha_beta_with(
        &next,
        depth.saturating_sub(1),
        game.turn,
        i32::MIN,
        i32::MAX,
        evaluator,
    )
}

pub fn score_action(game: &Game, action: Action, depth: u8) -> i32 {
    score_action_with(game, action, depth, evaluate)
}

fn select(actions: Vec<Action>, scores: Vec<i32>) -> Option<Action> {
    let mut best: Option<(i32, Action)> = None;
    for (action, score) in actions.into_iter().zip(scores) {
        match best {
            Some((best_score, _)) if score < best_score => {}
            _ => best = Some((score, action)),
        }
    }
    best.map(|(_, action)| action)
}

pub fn search_report_with_evaluator(
    game: &Game,
    depth: u8,
    parallel: bool,
    evaluator: Evaluator,
) -> SearchReport {
    let actions = ordered_actions(game);
    if actions.is_empty() {
        return SearchReport {
            action: None,
            completed_depth: 0,
        };
    }

    let scores: Vec<i32> = if parallel {
        actions
            .par_iter()
            .map(|&action| score_action_with(game, action, depth, evaluator))
            .collect()
    } else {
        actions
            .iter()
            .map(|&action| score_action_with(game, action, depth, evaluator))
            .collect()
    };

    SearchReport {
        action: select(actions, scores),
        completed_depth: depth,
    }
}

pub fn search_report(game: &Game, depth: u8, parallel: bool) -> SearchReport {
    search_report_with_evaluator(game, depth, parallel, evaluate)
}

impl Strategy for SequentialStrategy {
    fn analyze(&mut self, game: &Game) -> SearchReport {
        search_report(game, self.depth, false)
    }
}

impl Strategy for ParallelStrategy {
    fn analyze(&mut self, game: &Game) -> SearchReport {
        search_report(game, self.depth, true)
    }
}

pub fn decide<S: Strategy + ?Sized>(strategy: &mut S, game: &Game) -> Option<Action> {
    strategy.choose_action(game)
}

pub fn strategy(game: &Game) -> Option<Box<dyn Strategy>> {
    match game.controllers[game.turn.index()] {
        Controller::Human => None,
        Controller::Ai {
            difficulty,
            parallel: false,
        } => Some(Box::new(SequentialStrategy {
            depth: difficulty.depth(),
        })),
        Controller::Ai {
            difficulty,
            parallel: true,
        } => Some(Box::new(ParallelStrategy {
            depth: difficulty.depth(),
        })),
    }
}
