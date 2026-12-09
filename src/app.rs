//! Shared application state.

use std::sync::Arc;

use crate::{auth::LoginGuard, config::Config, db::Db, ha, queue::Queue, settings::SettingsStore};

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub cfg: Arc<Config>,
    pub queue: Queue,
    pub login: Arc<LoginGuard>,
    pub settings: SettingsStore,
    pub ha: Arc<ha::Runtime>,
}
