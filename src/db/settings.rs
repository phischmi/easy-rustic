//! Settings edited in the UI, stored as JSON documents.

use anyhow::Result;
use serde::{Serialize, de::DeserializeOwned};

use super::Db;

pub async fn load<T: DeserializeOwned + Default>(db: &Db, key: &str) -> Result<T> {
    let raw: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
        .bind(key)
        .fetch_optional(db)
        .await?;
    Ok(match raw {
        Some(r) => serde_json::from_str(&r).unwrap_or_else(|e| {
            tracing::warn!(key, error = %e, "stored settings unreadable, using defaults");
            T::default()
        }),
        None => T::default(),
    })
}

pub async fn store<T: Serialize>(db: &Db, key: &str, value: &T) -> Result<()> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?, ?) \
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(serde_json::to_string(value)?)
    .execute(db)
    .await?;
    Ok(())
}
