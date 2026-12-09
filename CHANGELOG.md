# Changelog

## 0.1.0 – Milestone 1: scaffold and engine

- Rust/axum app with askama templates, SQLite (sqlx migrations), htmx with live updates over SSE.
- Login for one user: argon2 hash from the environment, session cookie (`HttpOnly`, `Secure`,
  `SameSite=Strict`), cross-site posts blocked, sign-in pauses after ten failures.
- Light and dark theme, automatic by default; switch in the sidebar, kept in a cookie and applied by
  the server so nothing flickers.
- restic engine behind the `BackupEngine` trait: `init`, `backup`, `snapshots`, `stats`, repository
  check. Always `--json`, fixed cache directory, credentials only in restic's environment
  (`*_FILE` variables resolved by easy-restic). Failures are classified (wrong password, repository
  missing, unreachable, storage full, …) and shown with a next step.
- Job queue: one job at a time, kept in SQLite; interrupted, timed-out and failed jobs are stored as
  failed with restic's stderr.
- Overview: status card (ok, running with live progress, error, setup), figures (protected data,
  storage used with a forecast, restore points), recent backups. One folder source from
  `EASY_RESTIC_DEFAULT_SOURCE`.
- Image for linux/amd64 and linux/arm64 with restic 0.20.0 (checksum-verified); CI runs the tests
  against a local repository and an S3 server.
