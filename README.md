<img src="static/favicon.svg" alt="" width="72" align="right">

# easy-rustic

A simple web UI for backups, made for people who don't want to think about backups, with Home Assistant
integration over MQTT. One container, one static binary with SQLite inside.

The backup engine is [rustic_core](https://github.com/rustic-rs/rustic_core), built into the binary. It
writes plain [restic](https://restic.net) repositories, so you can always restore **without** easy-rustic,
with restic or rustic (see [Emergency restore](#emergency-restore-without-easy-rustic)). CI checks this on
every commit: restic verifies and restores what easy-rustic wrote.

> **Note:** rustic_core is still at version 0.x and its authors don't yet recommend it for production.
> The repository format is restic's, and restic can check it at any time (`restic check --read-data`).

> **Status:** milestone 3 of 4. Working now: login, light/dark theme, sources with a folder browser and
> NAS-snapshot mode, a nightly schedule, history, statistics, Home Assistant over MQTT with problem rules,
> restoring files (browse, search, download, ZIP), retention with a weekly cleanup, the storage limit
> and configuration export/import. Next up: Postgres dumps and automatic restore tests (M4).

The UI is in English and German.

## Languages

Each browser picks its own language: the language switch in the top bar, otherwise the browser's
language, otherwise English. Texts sent to Home Assistant (entity names, problem messages) use the
language set under **Settings → Home Assistant (MQTT)** (English unless changed); the entity ids stay the
same in every language.

To add a language, copy `src/i18n/en.rs`, translate it and add a variant to `Lang` in
`src/i18n/mod.rs`. A missing text is a compile error. Texts with numbers or names are functions, so
plurals and word order are up to each language.

## Setup

1. **Login password.** Create the hash of your UI password as a Docker secret:

   ```sh
   mkdir -p secrets
   docker run --rm -i ghcr.io/phischmi/easy-rustic:0.5 hash-password > secrets/admin_hash
   chmod 600 secrets/*
   ```

2. **compose.yml.** Start from [compose.yml](compose.yml): mounts, domain.
3. `docker compose up -d`, open the page and sign in.
4. Under **Settings → Storage target** choose the kind of target and fill in its fields:
   - **S3 storage** (Infomaniak Swiss Backup, Backblaze B2, Wasabi, Hetzner Object Storage, Cloudflare
     R2, Scaleway, MinIO …): S3 address, bucket, access key and secret key.
   - **WebDAV** (Nextcloud, Infomaniak kDrive, Hetzner Storage Box, pCloud …): the address including
     the folder for the backups, e.g. `https://cloud.example.com/remote.php/dav/files/name/backup`, plus
     user and password (an app password where the service offers one). The folder is created.
   - **SFTP** (Hetzner Storage Box, rsync.net, your own server with ssh): server (with `:port` if not
     22), user and the folder on the server, e.g. `backups/nas`. easy-rustic logs in with its own SSH key,
     not with a password: the page shows the public key, add it to `~/.ssh/authorized_keys` on the server
     or where your provider manages SSH keys. The private key stays in `/data/ssh`. The server's key is
     remembered on first contact; if it changes later, the backup fails until you reset it in the
     settings (protection against someone posing as your server).
   - **REST server** ([rest-server](https://github.com/restic/rest-server), e.g. on a second NAS):
     its address, e.g. `https://nas2.example.com:8000/easy-rustic`, plus user and password if it
     requires a login. Over the internet use https only.

   Leave the repository password empty: easy-rustic creates a strong one and shows it **once**. Store it in
   your password manager; without it the backups can't be read. For an existing repository enter its
   password instead.
5. In the overview click **Set up storage target** once. This creates the repository and the bucket if
   it does not exist yet (for S3 the key needs the right to create buckets for that; otherwise create the
   bucket at your provider first).
6. Under **What is backed up?** add your folders, under **Settings** enter your MQTT broker and
   the backup time, then click **Back up now** once.

## Configuration

The storage target is entered in the UI. Its secret key or REST password and the repository password are stored in the
database under `/data` and never shown again (the generated password is shown once). Whoever can read
`/data` can therefore read the backups; keep `/data` as protected as the NAS itself.

Each of the following variables, if set, wins over the value in the UI, e.g. to keep the password in a
Docker secret instead. Secrets may also come from a file named in `<NAME>_FILE`.

| Variable | Default | Meaning |
|---|---|---|
| `RUSTIC_REPOSITORY` | from the UI | repository: `s3:https://host/bucket/path` (as in restic), `webdav:https://user:pw@host/path`, `sftp://user@host/path`, `rest:…`, a local path or `opendal:…` |
| `RUSTIC_PASSWORD_FILE` / `RUSTIC_PASSWORD` | from the UI | repository password |
| `AWS_ACCESS_KEY_ID_FILE` / `AWS_ACCESS_KEY_ID` | from the UI | S3 access key |
| `AWS_SECRET_ACCESS_KEY_FILE` / `AWS_SECRET_ACCESS_KEY` | from the UI | S3 secret key |
| `AWS_DEFAULT_REGION` | from the UI, else `us-east-1` | S3 region, if the provider needs a specific one |
| `EASY_RUSTIC_ADMIN_PASSWORD_HASH_FILE` / `…_HASH` | (required) | argon2 hash of the UI password (`hash-password`) |
| `EASY_RUSTIC_SOURCES_ROOT` | `/sources` | the folder browser shows only folders below this |
| `EASY_RUSTIC_MQTT_PASSWORD_FILE` / `…_PASSWORD` | | MQTT password; overrides the one entered in the UI |
| `EASY_RUSTIC_DEFAULT_SOURCE` | | optional: created as the first source if there is none yet |
| `EASY_RUSTIC_STORAGE_QUOTA_GB` | | storage quota; shown as percent with a forecast, needed for the storage limit |
| `EASY_RUSTIC_RESTORE_DIR` | `/restore` | restored files go into a new dated folder below this |
| `EASY_RUSTIC_TARGET_NAME` | repository host | name of the storage target in the UI |
| `EASY_RUSTIC_USER_NAME` | | name in the greeting |
| `EASY_RUSTIC_HOSTNAME` | `nas` | host name recorded in snapshots (the container's own changes on every recreate) |
| `EASY_RUSTIC_PUBLIC_URL` | | address of the UI, e.g. `https://backup.example.com` or `http://192.168.1.10:8080`; Home Assistant links to it. It also fixes the cookie's `Secure` flag: on with `https://`, off with `http://`; without it, `Secure` is set when the proxy reports HTTPS (`X-Forwarded-Proto`) |
| `DOCKER_HOST` | | Docker API behind the socket proxy, e.g. `tcp://socket-proxy:2375`; turns on the database source (see [Databases](#databases-postgres)) |
| `EASY_RUSTIC_DATA_DIR` | `/data` | SQLite database, repository cache, dumps (`/data/dumps`), restore test (`/data/restore-test`) |
| `EASY_RUSTIC_BIND` | `0.0.0.0:8080` | listen address |
| `EASY_RUSTIC_LOG_FORMAT` | `json` | `pretty` for readable logs |
| `TZ` / `EASY_RUSTIC_TIMEZONE` | `Europe/Berlin` | time zone for the UI |

Put the hash into a secret file, not into `environment:`: it contains `$` signs, which Compose would try
to expand.

## Mounts

| Path | Mode | Content |
|---|---|---|
| `/sources/...` | read-only | the NAS volumes; you pick folders and snapshot folders in the UI |
| `/restore` | read-write | where restored files go, one folder per restore, e.g. `/restore/2026-12-09_1430/…` |
| `/data` | read-write | database, repository cache, staging for dumps |

The container runs as root because it has to read files of every owner. The example drops all
capabilities except `DAC_READ_SEARCH`, `CHOWN` and `FOWNER` and sets `no-new-privileges`.

## NAS snapshots

Backing up a live folder can catch files mid-change. UGOS makes daily btrfs snapshots, which don't
change. Point a source at the folder that holds them and tick **The folder holds the NAS's daily
snapshots**: each backup then takes the newest snapshot (plus an optional subfolder such as
`Fotos`). It is recorded under the folder's fixed path, so every backup builds on the previous one
even though the snapshot's name changes daily. "Newest" means the highest name in natural order
(dates and counters sort correctly); the form shows which one that is. If no new snapshot appears
for 36 hours, the backup fails rather than silently saving an old state.

## Bandwidth

Under **Settings → Bandwidth to the storage target** you can cap the transfer rate to the storage target
in Mbit/s, so the first large upload does not fill your line. It applies in both directions (also to
restores and downloads) and only to S3 targets. A running backup keeps its rate; a change applies to the
next one.

## Excludes

Each source has its own exclude patterns, one per line (`*.tmp`, `**/Cache`). Patterns under
**Settings → Exclude for all sources** apply to every source; by default `.DS_Store`, `._*`
and `Thumbs.db`. A pattern without `/` matches in every folder.

Under **Settings → Show folders not backed up** you can list folders that should be backed up (for
example the VM images). As long as no source contains them, the sources page warns about them.

## Home Assistant

easy-rustic announces itself through MQTT Discovery; no YAML in Home Assistant is needed.

1. In Home Assistant, install the Mosquitto add-on and the MQTT integration, and create a user for
   easy-rustic (Settings → People → Users, or the add-on's login list).
2. In easy-rustic under **Settings**, enter the broker (Home Assistant's IP address, port 1883),
   the user and the password. The password is stored in the database under `/data` and never shown;
   if you prefer a Docker secret, set `EASY_RUSTIC_MQTT_PASSWORD_FILE` instead.
3. The device **easy-rustic** appears in Home Assistant with these entities:

| Entity | Content |
|---|---|
| `sensor.rustic_status` | `ok`, `running` or `error` |
| `binary_sensor.rustic_problem` | on when a problem rule applies; attribute `messages` says why |
| `sensor.rustic_letztes_backup` | time of the last successful backup |
| `sensor.rustic_speicher_belegt` | storage used in percent; attribute `last_rollover` (time, removed states, freed bytes) |
| `sensor.rustic_fortschritt` | progress of the running backup |
| `sensor.rustic_restore_test` | result of the last restore test (M4) |
| `button.rustic_backup_starten` | starts a backup of all sources |
| `binary_sensor.rustic_ransomware_verdacht` | the storage limit held back after a suspiciously large backup |
| `binary_sensor.rustic_kontingent_zu_klein` | quota too small despite the storage limit |

The **Home Assistant** page lets you switch entities off and set when the problem sensor turns on (no
backup for 36 hours, a failed backup, storage above 80 %, …). **Send test message** turns it on for a
minute so you can check your automation; the page also has an example automation to copy.

If the broker is unreachable, backups keep running; easy-rustic reconnects on its own. When the
container stops, the entities show as unavailable.

## Restoring files

**Restore files** shows one point in time per day. Pick one, open folders or search by name (the
file list of a state is read once and kept in the database), tick files or folders and press
**Restore**. They go into a new folder below `/restore`, e.g.
`/restore/2026-12-09_1430/sources/volume1/Fotos/…`; nothing is ever overwritten. A single file can be
downloaded directly, a folder as a ZIP. Restoring to the original place comes later.

## Retention, cleanup and storage limit

**Retention** has three presets (Lean 7 days/6 months, Balanced 14 days/8 weeks/12 months,
Thorough 30 days/26 weeks/24 months/5 years) and fine tuning per rule; the page shows the matching
`restic forget` command. The cleanup (forget, prune, integrity check) runs every Sunday at 04:00; a run
missed while the container was down is made up. Home Assistant can report when it has not run for
14 days.

The **storage limit** needs `EASY_RUSTIC_STORAGE_QUOTA_GB` and is on by default. After a backup, if
the repository fills more than 85 % of the quota, easy-rustic deletes the oldest states until about
75 % is reached (at most 20 per run) and prunes once. The states of the last 14 days and the newest
state of every source always stay. If the new backup added more than three times the usual amount of
data (median of the last 14 runs of that source), nothing is deleted and Home Assistant is told:
after ransomware, the old states may be the only intact ones. Each run is logged and shown in the
history.

## Databases (Postgres)

Copying the data folder of a running database gives an inconsistent copy, so Postgres is backed up
with `pg_dump`. With `DOCKER_HOST` set, easy-rustic creates a source **Datenbanken**. Before each of its
runs it asks Docker (read-only, through the socket proxy) for containers with the label
`rustic.pg.enable=true`, dumps each database over the network into `/data/dumps` (custom format) and
backs that folder up. If one dump fails, the whole backup of this source fails: a backup without a
current dump would only look safe.

1. Add the socket proxy and `DOCKER_HOST` as in [`compose.yml`](compose.yml). The proxy allows
   nothing but reading the container list (`CONTAINERS=1`, `POST=0`).
2. Put easy-rustic into the Docker network of each database (`immich-app_default` in the example,
   declared as `external`). `pg_dump` reaches the database by its container name.
3. Label the database container, e.g. in Immich's `docker-compose.yml`:

   ```yaml
   database:
     labels:
       rustic.pg.enable: "true"
   ```

User, password and database name come from the container's `POSTGRES_USER`, `POSTGRES_PASSWORD` and
`POSTGRES_DB` (the official image's variables). Other names can be set with labels:

| Label | Default | Meaning |
|---|---|---|
| `rustic.pg.enable` | | `true` to back up this container |
| `rustic.pg.database` | `POSTGRES_DB`, else the user | database name; several separated by commas |
| `rustic.pg.user` | `POSTGRES_USER`, else `postgres` | user for `pg_dump` |
| `rustic.pg.password_env` | `POSTGRES_PASSWORD` | the container variable that holds the password |
| `rustic.pg.port` | `5432` | port inside the network |

The password goes to `pg_dump` in its environment, never on the command line or into a log. The page
**What is backed up?** lists the databases found and says when easy-rustic is not in a database's
network. The image contains the Postgres 19 client, which can dump every server up to version 19. A newer
server is reported as such on the run, not as a network problem.

## Restore test

A backup is only as good as its restore. Once a month (1st at 05:00, changeable or off under
**Settings → Restore test**, or **Test now**) easy-rustic

1. runs `check` and reads about 1 % of the stored data back (`--read-data-subset=1%`),
2. restores 50 random files of up to 64 MB from the newest state of every source into
   `/data/restore-test` and reads them again against the repository (like `restore --verify`),
3. restores the newest database dumps and checks them with `pg_restore --list`,

then deletes the test folder. The result appears in the overview, the history and Home Assistant
(`sensor.rustic_restore_test`: `passed`, `failed` or `never`); a failed test turns the problem sensor
on. Big files are left out of the sample to keep the test to minutes; the data check in step 1 still
covers them.

## Configuration file

Under **Settings → Configuration as a file** you can export sources, schedules, retention, Home
Assistant rules and the warning folders as TOML, and import such a file on another installation.
Passwords and MQTT settings are not part of it. An import shows a preview first and then replaces
everything; sources with the same name keep their history.

## Only in the LAN

easy-rustic needs no domain, no certificate and no access from the internet. The page loads nothing
from outside (scripts and font are in the image), the login is checked locally, and Home Assistant is
reached over MQTT in your network. Only the storage target is wherever you put it: an S3 provider, a
WebDAV service, an SFTP server, a `rest:` server or an S3 server in the LAN.

Without Traefik, drop the `labels` and the `proxy` network from [compose.yml](compose.yml), publish
the port and set the address you open in the browser:

```yaml
    environment:
      EASY_RUSTIC_PUBLIC_URL: http://192.168.1.10:8080   # the NAS's IP address
    ports: ["8080:8080"]
```

Over plain `http://`, the session cookie is sent without `Secure`, since browsers would otherwise
drop it and the login would start over and over. Password and cookie then travel unencrypted through
your network; that is fine in a home network you trust, not on a shared or guest network.

## Behind Traefik

The container has no published port; Traefik reaches it on the `proxy` network (labels in
[compose.yml](compose.yml)). The router rule leaves out `/healthz`, which needs no login and is only
meant for the Docker health check. Put the CrowdSec middleware on the router.

The session cookie is `SameSite=Strict`. A link from another site (e.g. from Home Assistant) is
reloaded once so the cookie is sent, which saves you a second sign-in.

## Updates

`compose.yml` pins the image to a minor version (`:0.5`): fixes (0.5.x) arrive with `docker compose pull`,
a new feature release (0.6) only when you change the tag. Releases and their changes are listed on the
GitHub releases page and in `CHANGELOG.md`.

To try unreleased changes, use the tag `:dev`: it is built on demand from a branch (Actions → CI → "Run
workflow", amd64 only) and fetched with `docker compose pull && docker compose up -d`. Switch back to `:0.5`
afterwards; `:dev` is overwritten by the next such build.

## Emergency restore without easy-rustic

**Keep the repository password and the S3 keys outside the NAS too**, e.g. in your password manager or
on paper in a safe place. If the NAS is lost, the database under `/data` is lost with it, and without
the password the backup cannot be read by anyone.

If easy-rustic is broken or gone, any machine with restic can read the backup:

```sh
export RESTIC_REPOSITORY='s3:https://<endpoint>/<bucket>/easy-rustic'
export RESTIC_PASSWORD='<repository password>'    # from your password manager
export AWS_ACCESS_KEY_ID='<access key>'
export AWS_SECRET_ACCESS_KEY='<secret key>'

restic snapshots                                  # list the restore points
restic ls latest /sources/volume1/Dokumente       # look inside one
restic restore latest --target ./restore --include /sources/volume1/Dokumente/Steuer
restic mount ./mnt                                # or browse all snapshots as a folder (Linux/macOS)
```

restic runs on Linux, macOS and Windows ([installation](https://restic.readthedocs.io/en/stable/020_installation.html)).
The rustic command line works the same way (`RUSTIC_REPOSITORY`, `RUSTIC_PASSWORD_FILE`).

restic has no WebDAV backend of its own. For a WebDAV target use rustic with a profile
(`rustic -P webdav snapshots`, the file `webdav.toml`):

```toml
[repository]
repository = "opendal:webdav"
password = "<repository password>"

[repository.options]
endpoint = "https://cloud.example.com"
root = "/remote.php/dav/files/name/backup"
username = "name"
password = "<app password>"
```

or restic through rclone (`restic -r rclone:<remote>:<folder>` with a WebDAV remote in rclone).

restic reads an SFTP target directly. It needs an SSH key the server accepts: easy-rustic's from
`/data/ssh/id_ed25519` if you still have it, otherwise add a new one on the server.

```sh
restic -r sftp:user@host:/backups/nas -o sftp.args='-i ~/.ssh/id_ed25519' snapshots
```

For another port use `sftp://user@host:23//backups/nas`.

A database comes back from its dump. Restore the file, then load it into an **empty** database with
`pg_restore` of version 19 or newer (the dumps are made by the Postgres 19 client), e.g. with the
official image:

```sh
restic restore latest --target ./restore --include /data/dumps
docker run --rm -it --network <db-network> -v ./restore/data/dumps:/dumps postgres:19 \
  pg_restore -h <db-container> -U <user> -d <empty-database> --no-owner /dumps/<container>-<db>.dump
```

With a server older than 17 (Immich uses 14), `pg_restore` reports
`unrecognized configuration parameter "transaction_timeout"` and "errors ignored on restore: 1". That
setting only exists in newer versions; the data is restored completely.

For Immich, follow its own [restore guide](https://immich.app/docs/administration/backup-and-restore)
and use the dump from `/data/dumps` instead of Immich's own backup file.

Reading (`snapshots`, `ls`, `restore`, `check`) is safe at any time. Do not run `restic prune` or
`restic forget` while easy-rustic is running: rustic does not see restic's locks, and two programs
cleaning up the same repository at once can damage it. Stop the container first.

## Development

```sh
cargo test                       # unit and integration tests; with restic installed also the compatibility check
docker compose -f tests/compose.yml up -d   # local S3 server for the S3 test
EASY_RUSTIC_TEST_S3_REPOSITORY=s3:http://localhost:9000/easy-rustic-test/local \
  AWS_ACCESS_KEY_ID=testkey AWS_SECRET_ACCESS_KEY=testsecret123 cargo test
```


The product name lives in `Cargo.toml` (`name`). The environment prefix, binary name and UI title derive
from it; the image name comes from the GitHub repository. The short key for Home Assistant (`rustic`)
is `HA_KEY` in `src/config.rs`.

CI, branches, the Docker build and the files kept identical with the sibling repository are described in
[`CLAUDE.md`](CLAUDE.md).

## License

AGPL-3.0-or-later
