# Changelog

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
