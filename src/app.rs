//! Shared application state.

use std::sync::Arc;

use crate::{auth::LoginGuard, config::Config, db::Db, queue::Queue};

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub cfg: Arc<Config>,
    pub queue: Queue,
    pub login: Arc<LoginGuard>,
}
