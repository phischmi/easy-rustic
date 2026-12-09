//! Shared application state.

use std::sync::Arc;

use crate::{
    auth::LoginGuard,
    config::{Config, RusticConfig, repository_host},
    db::Db,
    ha,
    queue::Queue,
    settings::SettingsStore,
};

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub cfg: Arc<Config>,
    pub queue: Queue,
    pub login: Arc<LoginGuard>,
    pub settings: SettingsStore,
    pub ha: Arc<ha::Runtime>,
}

impl AppState {
    /// The current storage target, `None` until one is set up.
    pub fn rustic(&self) -> Option<RusticConfig> {
        self.cfg.rustic(&self.settings.get().storage)
    }

    /// Name of the storage target for the UI.
    pub fn target_name(&self) -> String {
        let t = crate::i18n::t();
        match self.rustic() {
            None => t.not_set_up.into(),
            Some(r) => self
                .cfg
                .target_name
                .clone()
                .or_else(|| repository_host(&r.repository.0))
                .unwrap_or_else(|| t.local_folder.into()),
        }
    }
}
