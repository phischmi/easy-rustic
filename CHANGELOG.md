# Changelog

## 0.8.4

- Installed as an app on Android or iOS, the icon and the start screen are sharp: easy-rustic now has
  a web app manifest with large icons, like the sibling apps. Remove the app from the home screen
  and install it again to get them.
- Shorter menu items: "What is backed up?" is now **Sources**, "Restore files" is now **Restore**.

## 0.8.3

- The image now ships the Postgres 19 client (Alpine 3.25), so databases that run Postgres 19
  can be dumped again. It still dumps every older server.
- When a database server is newer than the `pg_dump` in the image, the run says so and names both
  versions, instead of asking whether easy-rustic is in the database's Docker network.

## 0.8.2

- Login page: the app name sits next to the logo instead of below it, as in the sibling apps.
- README shows the app logo at the top.

## 0.8.1

- Finer app icon: soft light-to-shade gradients on every surface and fading highlights, same shapes, colours and shadow. Light and dark themes as before.

## 0.8.0 (backup speed)

- **Statistics** shows the speed of the backups per day, week or month: how much data they
  checked per second (size of the sources divided by the duration), with duration and checked
  data in the tooltip. A drop that lasts points to the network or the storage target.
- **Sources by size** on the statistics page has a new column **Ø speed** per source.
- The **All safe** card on the overview sums up the whole last run instead of only its last
  backup: when it finished, how many sources it covered, how long it took and how much new data
  it added. Retries after a network error count to the same run.

## 0.7.1

- **Recent backups** on the overview names the source of each run.
- The cards on **What is backed up?** show an icon for the kind of source (folder, NAS snapshot,
  databases) instead of the first two letters of the name.

## 0.7.0 (statistics)

- New page **Statistics** in the sidebar, with a period switch (30 days, 90 days, 1 year, all time):
  - key figures: storage used and its change, space saved by deduplication, backups with their success
    rate, new data per day;
  - **Storage over time**: stored size next to the size of the protected data, with the quota as a
    dashed line when it is in reach;
  - **New data per day** (per week or month for longer periods): which days added the most;
  - **Sources by size**: size, files, new data, average per backup, average duration and successful runs
    per source;
  - **Largest backups**: the five runs that added the most new data.

  The charts show the values on hover and can be opened as a table.
- The storage box at the bottom of the sidebar is gone; the overview already shows the storage used.
  The name of the storage target (`EASY_RUSTIC_TARGET_NAME`) now appears on the statistics page.

## 0.6.0 (English first)

- **URLs are English:** `/sources`, `/restore`, `/retention`, `/history`, `/settings`, `/lang` and so on,
  including query parameters and anchors (`?path=`, `#storage`). The German paths are gone without
  redirects; update bookmarks.
- The web UI falls back to English when neither a cookie nor the browser asks for a supported language
  (before: German). The Home Assistant language of new installations is English; a language already
  chosen in the settings stays.
- Docs, changelog and code comments name the English UI labels. GitHub release notes are taken from
  `CHANGELOG.md`.

## 0.5.1

- The footer follows the selected language completely ("mit ❤️ und 🤖 programmiert" / "coded with ❤️ and
  🤖"), on the login page too.
- The language switch is labelled in the language it switches to, as in oxwire.
- Releases are built when a version bump is merged; there are no `:main` images any more.

## 0.5.0 (more storage targets)

- New storage targets besides S3, chosen in the settings:
  - **WebDAV** (Nextcloud, Infomaniak kDrive, Hetzner Storage Box, pCloud …).
  - **SFTP** (Hetzner Storage Box, rsync.net, own server). easy-rustic creates its own SSH key and shows
    the public part to add on the server. The server's key is remembered on first contact; if it
    changes, backups stop until it is reset in the settings. The image contains the ssh client.
  - **REST server** (restic's rest-server, e.g. on a second NAS).

  The fields of the other kinds are kept, so switching back restores them. The S3 card names some
  providers it covers. The README describes an emergency restore for each kind.
- The sidebar can be collapsed to its icons; the choice stays in the browser. It stays in place while
  the page scrolls.
- The footer with version and source link sits centred at the bottom of every page, the login included.
  The overview is more compact and fits a laptop screen without scrolling.
- The logo has no tile any more and follows the theme: a two-tone acorn in the theme's green with a soft
  shadow, the check in the page colour. The favicon follows the system theme.
- The example compose.yml no longer sets a user name for the greeting, and pins the image to `:0.5`.
  Change the tag in your own compose.yml to get this release.

## 0.4.1

- New logo: an acorn with a check, stored away for winter. Favicon, sidebar and login page; the
  favicon's URL now changes with its content, so browsers pick up the new one.

## 0.4.0 (M4: databases and restore tests)

- Postgres databases are backed up with `pg_dump`: with `DOCKER_HOST` pointing to a read-only socket
  proxy, easy-rustic creates the source "Datenbanken", finds containers labelled
  `rustic.pg.enable=true` and dumps them over the network before each run. User, password and database
  come from the container's `POSTGRES_*` variables; labels can override them. A failed dump fails the
  backup. The image contains the Postgres 18 client.
- Restore test, monthly by default: reads about 1 % of the stored data, restores 50 random files and
  verifies them against the repository, checks the newest dumps with `pg_restore --list`. The result is
  shown in the overview, the history, the settings and Home Assistant; a failed test is a problem.
- Each source card has its own "Back up now" button.
- The page "What is backed up?" lists the databases found and says when easy-rustic is not in a
  database's network.

## 0.3.7

- A backup that fails on the network is tried once more after 10 minutes.
- A connection that breaks off during a transfer gets its own message instead of "storage target cannot be
  reached".
- The history has its own menu item.
- The language button shows the current language and switches to the other one with one click, like the
  theme button.

## 0.3.6

- The image contains the time zone database: snapshot times follow `TZ` instead of UTC, and the log no
  longer fills with time zone warnings.
- Theme, language and sign-out moved into a bar with icons at the top of the page; one button cycles
  through system, light and dark.
- Retention presets and the preview say how far back they reach ("reaches back 1 year") instead of a
  month that read like an end date.

## 0.3.5

- The storage target is set up in the UI (Settings → Storage target): S3 address, bucket, folder,
  access key, secret key, region. easy-rustic starts without one and points there from the overview.
- The repository password can be left empty: easy-rustic then creates a strong one and shows it once.
  Secret key and password are stored in the database under `/data` and never shown again.
- `RUSTIC_REPOSITORY`, `RUSTIC_PASSWORD(_FILE)` and the `AWS_*` variables still work and win over the UI.
- The form checks the bucket name against the S3 rules (lowercase, no underscores).
- "Back up now" without a storage target leads to the form instead of queueing failing jobs.
- Login works over plain `http://` in the LAN without `EASY_RUSTIC_PUBLIC_URL`: the session cookie gets
  `Secure` only when the request came over HTTPS (`X-Forwarded-Proto` from the proxy). A public URL
  still fixes it either way.
- README: new section "Only in the LAN" (no domain, published port, what stays unencrypted).

## 0.3.4

- "Set up storage target" also creates the S3 bucket if it does not exist yet; an existing bucket is
  left alone. A missing bucket now reads as "not set up yet" instead of "unreachable".

## 0.3.3

- The UI is available in German and English: switch in the sidebar, otherwise the browser's language,
  otherwise German. The choice is a cookie per browser.
- New setting "Language in Home Assistant" for entity names and problem texts (default German; part of
  the configuration export). Entity ids do not change.
- Job results and errors are stored language-neutral and shown in the reader's language; entries from
  older versions stay as they were.
- Another language is one file in `src/i18n/` (see README).
- `hash-password`, the log and the header of the exported configuration are in English.

## 0.3.2

- Bandwidth limit to the storage target (Mbit/s) in the settings, for S3 targets; part of the
  configuration export.
- Exclude patterns for all sources in the settings, by default `.DS_Store`, `._*` and `Thumbs.db`.
- Prune waits until running downloads and file-list builds have finished; it deletes pack files at once.
- The storage limit stops without deleting anything and reports a problem if more than 20 states would
  have to go.
- The rule "Cleanup has not run" is on by default.
- The snapshot name filter from 0.3.1 is gone again (simpler; it comes back if needed).
- README: keep the repository password and S3 keys outside the NAS; no `restic prune` alongside
  easy-rustic.

## 0.3.0 – Milestone 3: restore, retention, storage limit

- "Restore files": one point in time per day (with time, weekly or monthly state), folder browser
  with breadcrumb and search over a file list cached in SQLite (built once per state, in the
  background), multi-select with count and size. Restores go into a new dated folder below `/restore`
  and never overwrite anything; single files download directly, folders as a streamed ZIP.
- "Retention": presets Lean, Balanced (default) and Thorough, fine tuning per rule, the
  matching `restic forget` command, a preview of the points in time kept and of states removed by the
  next cleanup.
- Cleanup (forget, prune, check) every Sunday at 04:00, or at once from the page; missed runs are made
  up. Result in the history.
- Storage limit (needs a quota, on by default): above 85 % the oldest states go until about 75 %, at
  most 20 per run; the last 14 days and the newest state of each source stay. After a backup with
  more than three times the usual new data nothing is deleted. Logged; `last_rollover` on the storage
  sensor.
- Home Assistant: rules for overdue cleanup, storage limit used, held back and quota too small;
  `ransomware_verdacht` and `kontingent_zu_klein` now report real states.
- Configuration export and import as TOML with preview (sources, schedules, retention, HA rules,
  warning folders; no passwords, no MQTT).

## 0.2.0 – Milestone 2: sources, schedule, Home Assistant

- Sources in the UI: cards with size, last backup and exclusions; add, edit and remove with a folder
  browser that stays below `/sources`. NAS-snapshot mode backs up the newest snapshot folder (plus an
  optional subfolder) under a fixed path, and fails if no new snapshot appeared for 36 hours.
- Warning on the sources page for folders listed in the settings that no source covers.
- Schedule: daily at a set time (default 02:00) or a cron expression; a run missed while the container
  was down is caught up within 24 hours.
- History page with every job, its result and technical details of failures.
- Settings page: MQTT broker, user and password (stored in the database, shown only as "set ✓";
  `EASY_RUSTIC_MQTT_PASSWORD_FILE` overrides it), schedule, folders for the warning.
- Home Assistant over MQTT Discovery: device "easy-rustic" with nine entities (status, problem, last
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
