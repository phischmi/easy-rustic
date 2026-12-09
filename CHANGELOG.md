# Changelog

## 0.2.0 – Milestone 2: sources, schedule, Home Assistant

- Sources in the UI: cards with size, last backup and exclusions; add, edit and remove with a folder
  browser that stays below `/sources`. NAS-snapshot mode backs up the newest snapshot folder (plus an
  optional subfolder) under a fixed path, and fails if the newest snapshot is older than 36 hours.
- Warning on the sources page for folders listed in the settings that no source covers.
- Schedule: daily at a set time (default 02:00) or a cron expression; a run missed while the container
  was down is caught up within 24 hours.
- History page with every job, its result and technical details of failures.
- Settings page: MQTT broker, user and password (stored in the database, shown only as „gesetzt ✓“;
  `EASY_RUSTIC_MQTT_PASSWORD_FILE` overrides it), schedule, folders for the warning.
- Home Assistant over MQTT Discovery: device „easy-rustic“ with nine entities (status, problem, last
  backup, storage, progress, restore test, start button, suspicious backup, quota too small), retained
  states, availability with last will, reconnect with backoff. Entities can be switched off; problem
  rules with thresholds; test message; example automation to copy.
- Overview shows the real Home Assistant connection and any reported problem; the storage box in the
  sidebar refreshes every minute.

## 0.1.0 – Milestone 1: scaffold and engine

- Rust/axum app with askama templates, SQLite (sqlx migrations), htmx with live updates over SSE.
- Login for one user: argon2 hash from the environment, session cookie (`HttpOnly`, `Secure`,
  `SameSite=Strict`), cross-site posts blocked, sign-in pauses after ten failures.
- Light and dark theme, automatic by default; switch in the sidebar, kept in a cookie and applied by
  the server so nothing flickers.
- Backup engine rustic_core 0.14 (in-process) behind the `BackupEngine` trait: `init`, `backup`,
  `snapshots`, `stats`, repository check. Repositories stay restic-compatible; restic's
  `s3:https://host/bucket/path` form is accepted. Credentials only from the environment or Docker
  secrets (`*_FILE`), never in arguments or logs. Failures are classified (wrong password, repository
  missing, unreachable, storage full, …) and shown with a next step.
- Job queue: one job at a time, kept in SQLite; interrupted and failed jobs are stored as
  failed with the engine's details.
- Overview: status card (ok, running with live progress, error, setup), figures (protected data,
  storage used with a forecast, restore points), recent backups. One folder source from
  `EASY_RUSTIC_DEFAULT_SOURCE`.
- Image for linux/amd64 and linux/arm64, no external programs; CI runs the tests against a local
  repository and an S3 server, and restic 0.20.0 checks and restores what easy-rustic wrote.
