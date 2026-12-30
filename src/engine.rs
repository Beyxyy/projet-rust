use crate::model::*;
use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
use std::collections::{HashSet, VecDeque};

pub fn connected(tiles: &[[Tile; SIZE]; SIZE]) -> bool {
    let mut start = None;
    let mut passable_count = 0;
    for (y, row) in tiles.iter().enumerate() {
        for (x, &tile) in row.iter().enumerate() {
            if tile.passable() {
                passable_count += 1;
                if start.is_none() {
                    start = Some(Pos::new(x as u8, y as u8));
                }
            }
        }
    }

    let Some(start) = start else {
        return true;
    };
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    visited.insert(start);
    queue.push_back(start);

    while let Some(current) = queue.pop_front() {
        for next in current
            .neighbors()
            .filter(|next| next.x == current.x || next.y == current.y)
        {
            if tiles[next.y as usize][next.x as usize].passable() && visited.insert(next) {
                queue.push_back(next);
            }
        }
    }
    visited.len() == passable_count
}

pub fn generate_map(seed: u32) -> [[Tile; SIZE]; SIZE] {
    let mut rng = StdRng::seed_from_u64(u64::from(seed));
    let mut cells: Vec<Pos> = (0..SIZE as u8)
        .flat_map(|y| (0..SIZE as u8).map(move |x| Pos::new(x, y)))
        .collect();

    loop {
        cells.shuffle(&mut rng);
        let mut tiles = [[Tile::Grass; SIZE]; SIZE];
        for &pos in cells.iter().take(4) {
            tiles[pos.y as usize][pos.x as usize] = Tile::Rock;
        }
        for &pos in cells.iter().skip(4).take(4) {
            tiles[pos.y as usize][pos.x as usize] = Tile::Forest;
        }
        if connected(&tiles) {
            return tiles;
        }
    }
}

type Fraction = (i64, i64);

fn fraction_le(left: Fraction, right: Fraction) -> bool {
    left.0 * right.1 <= right.0 * left.1
}

fn fraction_max(left: Fraction, right: Fraction) -> Fraction {
    if fraction_le(left, right) {
        right
    } else {
        left
    }
}

fn fraction_min(left: Fraction, right: Fraction) -> Fraction {
    if fraction_le(left, right) {
        left
    } else {
        right
    }
}

fn axis_interval(
    position: i64,
    delta: i64,
    minimum: i64,
    maximum: i64,
) -> Option<(Fraction, Fraction)> {
    if delta == 0 {
        return (position >= minimum && position <= maximum).then_some(((0, 1), (1, 1)));
    }

    let mut first = (minimum - position, delta);
    let mut second = (maximum - position, delta);
    if first.1 < 0 {
        first = (-first.0, -first.1);
    }
    if second.1 < 0 {
        second = (-second.0, -second.1);
    }
    if fraction_le(first, second) {
        Some((first, second))
    } else {
        Some((second, first))
    }
}

fn segment_touches_cell(from: Pos, to: Pos, cell: Pos) -> bool {
    let start_x = 2 * i64::from(from.x) + 1;
    let start_y = 2 * i64::from(from.y) + 1;
    let delta_x = 2 * i64::from(to.x) - 2 * i64::from(from.x);
    let delta_y = 2 * i64::from(to.y) - 2 * i64::from(from.y);
    let minimum_x = 2 * i64::from(cell.x);
    let minimum_y = 2 * i64::from(cell.y);

    let Some((first_x_low, first_x_high)) =
        axis_interval(start_x, delta_x, minimum_x, minimum_x + 2)
    else {
        return false;
    };
    let Some((first_y_low, first_y_high)) =
        axis_interval(start_y, delta_y, minimum_y, minimum_y + 2)
    else {
        return false;
    };

    let low = fraction_max((0, 1), fraction_max(first_x_low, first_y_low));
    let high = fraction_min((1, 1), fraction_min(first_x_high, first_y_high));
    fraction_le(low, high)
}

impl Game {
    pub fn new(seed: u32, peoples: [People; 2], controllers: [Controller; 2]) -> Self {
        let tiles = generate_map(seed);
        let mut units = Vec::new();
        let mut spawn_rng = StdRng::seed_from_u64(u64::from(seed) ^ 0xA7E9_513C_6B82_D40F);
        let mut positions: Vec<Pos> = (0..SIZE as u8)
            .flat_map(|y| (0..SIZE as u8).map(move |x| Pos::new(x, y)))
            .filter(|pos| tiles[pos.y as usize][pos.x as usize].passable())
            .collect();
        positions.shuffle(&mut spawn_rng);

        for team in [Team::Blue, Team::Red] {
            for (index, &kind) in Kind::ALL.iter().enumerate() {
                let stats = peoples[team.index()].stats(kind);
                for copy in 0..2 {
                    let id = (team.index() * 6 + 2 * index + copy) as u8;
                    let pos = positions[units.len()];
                    units.push(Unit {
                        id,
                        team,
                        kind,
                        pos,
                        stats,
                        hp: stats.hp,
                        special_used: false,
                        shield: false,
                    });
                }
            }
        }

        Self {
            seed,
            peoples,
            controllers,
            tiles,
            units,
            turn: Team::Blue,
            last: [None; 2],
            ply: 0,
            outcome: Outcome::Playing,
            log: vec!["La bataille commence. Aux Bleus de jouer.".into()],
        }
    }

    pub fn unit(&self, id: u8) -> Option<&Unit> {
        self.units.iter().find(|unit| unit.id == id && unit.alive())
    }

    pub fn occupant(&self, pos: Pos) -> Option<&Unit> {
        self.units
            .iter()
            .find(|unit| unit.alive() && unit.pos == pos)
    }

    pub fn free(&self, pos: Pos) -> bool {
        pos.valid()
            && self.tiles[pos.y as usize][pos.x as usize].passable()
            && self.occupant(pos).is_none()
    }

    pub fn eligible(&self, unit: &Unit) -> bool {
        unit.alive() && unit.team == self.turn && self.last[unit.team.index()] != Some(unit.id)
    }

    pub fn reachable(&self, unit: &Unit) -> Vec<Pos> {
        let mut distances = [[u8::MAX; SIZE]; SIZE];
        let mut queue = VecDeque::new();
        distances[unit.pos.y as usize][unit.pos.x as usize] = 0;
        queue.push_back(unit.pos);

        while let Some(current) = queue.pop_front() {
            let distance = distances[current.y as usize][current.x as usize];
            if distance >= unit.stats.movement {
                continue;
            }
            for next in current.neighbors() {
                if distances[next.y as usize][next.x as usize] != u8::MAX {
                    continue;
                }
                let is_free = |pos| self.free(pos) || pos == unit.pos;
                if !is_free(next) {
                    continue;
                }
                if next.x != current.x && next.y != current.y {
                    let first_side = Pos::new(current.x, next.y);
                    let second_side = Pos::new(next.x, current.y);
                    if !is_free(first_side) || !is_free(second_side) {
                        continue;
                    }
                }
                distances[next.y as usize][next.x as usize] = distance + 1;
                queue.push_back(next);
            }
        }

        let mut result = Vec::new();
        for (y, row) in distances.iter().enumerate() {
            for (x, &distance) in row.iter().enumerate() {
                if distance != 0 && distance != u8::MAX {
                    result.push(Pos::new(x as u8, y as u8));
                }
            }
        }
        result
    }

    /// Assaut : portée Chebyshev 2, bloqué par les rochers sur le segment.
    pub fn charge_clear(&self, from: Pos, target: Pos) -> bool {
        if from.distance(target) > 2 {
            return false;
        }
        let minimum_x = from.x.min(target.x);
        let maximum_x = from.x.max(target.x);
        let minimum_y = from.y.min(target.y);
        let maximum_y = from.y.max(target.y);

        for y in minimum_y..=maximum_y {
            for x in minimum_x..=maximum_x {
                let pos = Pos::new(x, y);
                if pos == from || pos == target {
                    continue;
                }
                if self.tiles[y as usize][x as usize] == Tile::Rock
                    && segment_touches_cell(from, target, pos)
                {
                    return false;
                }
            }
        }
        true
    }

    /// Les effets sont vérifiés depuis la destination éventuelle, sans muter le jeu.
    pub fn effects_at(&self, unit: &Unit, pos: Pos) -> Vec<Effect> {
        let targets_in_range = |range: u16| {
            self.units
                .iter()
                .filter(|target| {
                    target.alive() && target.team != unit.team && pos.distance(target.pos) <= range
                })
                .map(|target| target.id)
                .collect::<Vec<u8>>()
        };

        let mut effects = Vec::new();
        effects.extend(
            targets_in_range(u16::from(unit.stats.range))
                .into_iter()
                .map(|target| Effect::Attack { target }),
        );

        if !unit.special_used {
            match unit.kind {
                Kind::Soldier => effects.push(Effect::Guard),
                Kind::Archer => effects.extend(
                    targets_in_range(u16::from(unit.stats.range))
                        .into_iter()
                        .map(|target| Effect::Volley { target }),
                ),
                Kind::Cavalry => {
                    for target in self.units.iter().filter(|target| {
                        target.alive() && target.team != unit.team && pos.distance(target.pos) <= 2
                    }) {
                        if self.charge_clear(pos, target.pos) {
                            effects.push(Effect::Charge { target: target.id });
                        }
                    }
                }
            }
        }
        effects
    }

    pub fn legal_actions(&self) -> Vec<Action> {
        if self.outcome != Outcome::Playing {
            return Vec::new();
        }

        let mut actions = Vec::new();
        for unit in &self.units {
            if !self.eligible(unit) {
                continue;
            }
            for effect in self.effects_at(unit, unit.pos) {
                actions.push(Action::Activate {
                    unit: unit.id,
                    to: None,
                    effect,
                });
            }
            for destination in self.reachable(unit) {
                actions.push(Action::Activate {
                    unit: unit.id,
                    to: Some(destination),
                    effect: Effect::Wait,
                });
                for effect in self.effects_at(unit, destination) {
                    actions.push(Action::Activate {
                        unit: unit.id,
                        to: Some(destination),
                        effect,
                    });
                }
            }
        }
        actions.push(Action::Pass);
        actions
    }

    pub fn winner(&self) -> Option<Team> {
        match self.outcome {
            Outcome::Won(team) => Some(team),
            Outcome::Playing | Outcome::Draw => None,
        }
    }

    pub fn apply_action(&mut self, action: Action) -> Result<(), GameError> {
        if self.outcome != Outcome::Playing {
            return Err(GameError::Finished);
        }
        if !self.legal_actions().contains(&action) {
            return Err(GameError::IllegalAction);
        }
        self.apply_legal(action, true);
        Ok(())
    }

    pub(crate) fn apply_legal(&mut self, action: Action, record: bool) {
        let team = self.turn;
        match action {
            Action::Activate { unit, to, effect } => {
                if let Some(destination) = to {
                    if let Some(active) =
                        self.units.iter_mut().find(|candidate| candidate.id == unit)
                    {
                        active.pos = destination;
                    }
                }

                match effect {
                    Effect::Wait => {}
                    Effect::Guard => {
                        if let Some(active) =
                            self.units.iter_mut().find(|candidate| candidate.id == unit)
                        {
                            active.shield = true;
                            active.special_used = true;
                        }
                    }
                    Effect::Attack { target }
                    | Effect::Volley { target }
                    | Effect::Charge { target } => {
                        let empowered =
                            matches!(effect, Effect::Volley { .. } | Effect::Charge { .. });
                        let base_damage = self
                            .units
                            .iter()
                            .find(|active| active.id == unit)
                            .map_or(0, |active| active.stats.attack);
                        let mut damage = if empowered {
                            base_damage.saturating_add(1)
                        } else {
                            base_damage
                        };

                        if let Some(target_unit) = self
                            .units
                            .iter_mut()
                            .find(|target_unit| target_unit.id == target && target_unit.alive())
                        {
                            if target_unit.shield {
                                damage = damage.saturating_sub(1);
                                target_unit.shield = false;
                            }
                            target_unit.hp = target_unit.hp.saturating_sub(damage);
                        }

                        if empowered {
                            if let Some(active) =
                                self.units.iter_mut().find(|active| active.id == unit)
                            {
                                active.special_used = true;
                            }
                        }
                    }
                }
                self.last[team.index()] = Some(unit);
            }
            Action::Pass => {
                self.last[team.index()] = None;
            }
        }

        self.ply += 1;
        let blue_alive = self
            .units
            .iter()
            .any(|unit| unit.team == Team::Blue && unit.alive());
        let red_alive = self
            .units
            .iter()
            .any(|unit| unit.team == Team::Red && unit.alive());
        self.outcome = match (blue_alive, red_alive) {
            (true, false) => Outcome::Won(Team::Blue),
            (false, true) => Outcome::Won(Team::Red),
            (false, false) => Outcome::Draw,
            (true, true) if self.ply >= MAX_TURNS => Outcome::Draw,
            (true, true) => Outcome::Playing,
        };
        self.turn = team.other();

        if record {
            let entry = match action {
                Action::Activate { unit, to, effect } => format!(
                    "{} : unité {}, destination {:?}, effet {:?}.",
                    team.label(),
                    unit,
                    to,
                    effect
                ),
                Action::Pass => format!("{} passe.", team.label()),
            };
            self.log.push(entry);
        }
    }

    /// Simulation sans historique : l'action doit provenir de legal_actions.
    pub(crate) fn simulated(&self, action: Action) -> Self {
        let mut next = Self {
            log: Vec::new(),
            ..self.clone()
        };
        next.apply_legal(action, false);
        next
    }
}
