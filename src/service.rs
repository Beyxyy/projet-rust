//! Exercice 5 : pont asynchrone entre le moteur et l'interface HTTP.
use crate::{ai, model::*};
use serde::Serialize;
use std::sync::Arc;
use tokio::sync::{Mutex, Semaphore};

#[derive(Clone)]
pub struct Shared {
    pub session: Arc<Mutex<Session>>,
    pub ai_slot: Arc<Semaphore>,
}

pub struct Session {
    pub game: Game,
    pub revision: u64,
}

#[derive(Serialize)]
pub struct View {
    pub game: Game,
    pub legal: Vec<Action>,
    pub revision: u64,
}

impl Session {
    pub fn view(&self) -> View {
        View {
            game: self.game.clone(),
            legal: self.game.legal_actions(),
            revision: self.revision,
        }
    }

    pub fn replace(&mut self, game: Game) {
        self.game = game;
        self.revision += 1;
    }
}

impl Shared {
    pub fn new(game: Game) -> Self {
        Self {
            session: Arc::new(Mutex::new(Session { game, revision: 0 })),
            ai_slot: Arc::new(Semaphore::new(1)),
        }
    }

    /// Validation serveur commune aux deux camps humains.
    pub async fn human_turn(&self, expected: u64, action: Action) -> Result<View, String> {
        let mut session = self.session.lock().await;
        if session.revision != expected
            || session.game.controllers[session.game.turn.index()].is_ai()
            || session.game.outcome != Outcome::Playing
        {
            return Err("Tour humain obsolète ou non autorisé".into());
        }
        session
            .game
            .apply_action(action)
            .map_err(|error| error.to_string())?;
        session.revision += 1;
        Ok(session.view())
    }

    pub async fn ai_turn(&self, expected: u64) -> Result<View, String> {
        let _permit = self
            .ai_slot
            .clone()
            .try_acquire_owned()
            .map_err(|_| "Un calcul IA est déjà en cours.".to_string())?;

        let game = {
            let session = self.session.lock().await;
            if session.revision != expected {
                return Err("Révision obsolète.".into());
            }
            if session.game.outcome != Outcome::Playing {
                return Err("La partie est terminée.".into());
            }
            if !session.game.controllers[session.game.turn.index()].is_ai() {
                return Err("Le camp courant n'est pas contrôlé par une IA.".into());
            }
            session.game.clone()
        };
        let team = game.turn;

        let (action, depth) = tokio::task::spawn_blocking(move || {
            let mut strategy =
                ai::strategy(&game).ok_or_else(|| "Aucune stratégie IA disponible.".to_string())?;
            let report = strategy.analyze(&game);
            let action = report
                .action
                .ok_or_else(|| "Aucune action disponible.".to_string())?;
            Ok::<(Action, u8), String>((action, report.completed_depth))
        })
        .await
        .map_err(|error| format!("Le calcul IA a échoué : {error}"))??;

        let mut session = self.session.lock().await;
        if session.revision != expected {
            return Err("Révision obsolète.".into());
        }
        session
            .game
            .apply_action(action)
            .map_err(|error| error.to_string())?;
        session
            .game
            .log
            .push(format!("IA {} : profondeur {}.", team.label(), depth));
        session.revision += 1;
        Ok(session.view())
    }
}
