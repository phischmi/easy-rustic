# easy-rustic

A simple web UI for backups, made for people who don't want to think about backups, with Home Assistant
integration over MQTT. One container, one static binary with SQLite inside.

The backup engine is [rustic_core](https://github.com/rustic-rs/rustic_core), built into the binary. It
writes plain [restic](https://restic.net) repositories, so you can always restore **without** easy-rustic,
with restic or rustic (see [Emergency restore](#emergency-restore-without-easy-rustic)). CI checks this on
every commit: restic verifies and restores what easy-rustic wrote.

> **Note:** rustic_core is still at version 0.x and its authors don't yet recommend it for production.
> The repository format is restic's, and restic can check it at any time (`restic check --read-data`).

> **Status:** milestone 1 of 4. Working now: login, light/dark theme, a backup of one folder with live
> progress, and an overview with real figures. Next up: sources and schedules in the UI, Home Assistant
> (M2), restoring files and retention (M3), Postgres dumps and automatic restore tests (M4).

The UI is in German.

## Setup

1. **Secrets.** Create the files for your secrets next to `compose.yml` and set `chmod 600` on them:

   ```sh
   mkdir -p secrets
   openssl rand -base64 32 > secrets/repo_password   # keep a copy somewhere safe
   printf '%s' '<access key>' > secrets/s3_key
   printf '%s' '<secret key>' > secrets/s3_secret
   docker run --rm -i ghcr.io/phischmi/easy-rustic:latest hash-password > secrets/admin_hash
   chmod 600 secrets/*
   ```

   Without the repository password the backups can't be read. Store it in your password manager as well.

2. **compose.yml.** Start from [compose.yml](compose.yml): repository URL, mounts, domain.
3. `docker compose up -d`, open the page, sign in, click **Speicherziel einrichten** once (this creates
   the repository), then click **Jetzt sichern**.

## Configuration

Secrets come from environment variables or from a file named in `<NAME>_FILE` (Docker secrets). The UI
never shows them.

| Variable | Default | Meaning |
|---|---|---|
| `RUSTIC_REPOSITORY` | (required) | repository: `s3:https://host/bucket/path` (as in restic), a local path, `rest:…` or `opendal:…` |
| `RUSTIC_PASSWORD_FILE` / `RUSTIC_PASSWORD` | (required) | repository password |
| `AWS_ACCESS_KEY_ID_FILE` / `AWS_ACCESS_KEY_ID` | | S3 access key |
| `AWS_SECRET_ACCESS_KEY_FILE` / `AWS_SECRET_ACCESS_KEY` | | S3 secret key |
| `AWS_DEFAULT_REGION` | `us-east-1` | S3 region, if the provider needs a specific one |
| `EASY_RUSTIC_ADMIN_PASSWORD_HASH_FILE` / `…_HASH` | (required) | argon2 hash of the UI password (`hash-password`) |
| `EASY_RUSTIC_DEFAULT_SOURCE` | | folder to back up, created as the first source on start (M1) |
| `EASY_RUSTIC_STORAGE_QUOTA_GB` | | storage quota; shown as percent with a forecast |
| `EASY_RUSTIC_TARGET_NAME` | repository host | name of the storage target in the sidebar |
| `EASY_RUSTIC_USER_NAME` | | name in the greeting |
| `EASY_RUSTIC_HOSTNAME` | `nas` | host name recorded in snapshots (the container's own changes on every recreate) |
| `EASY_RUSTIC_PUBLIC_URL` | | set to `http://…` only for local tests without TLS: cookies then lose `Secure` |
| `EASY_RUSTIC_DATA_DIR` | `/data` | SQLite database and repository cache |
| `EASY_RUSTIC_BIND` | `0.0.0.0:8080` | listen address |
| `EASY_RUSTIC_LOG_FORMAT` | `json` | `pretty` for readable logs |
| `TZ` / `EASY_RUSTIC_TIMEZONE` | `Europe/Berlin` | time zone for the UI |

Put the hash into a secret file, not into `environment:`: it contains `$` signs, which Compose would try
to expand.

## Mounts

| Path | Mode | Content |
|---|---|---|
| `/sources/...` | read-only | what to back up, ideally the NAS's daily btrfs snapshots |
| `/restore` | read-write | where restored files go (M3) |
| `/data` | read-write | database, repository cache, staging for dumps |

The container runs as root because it has to read files of every owner. The example drops all
capabilities except `DAC_READ_SEARCH`, `CHOWN` and `FOWNER` and sets `no-new-privileges`.

## Behind Traefik

The container has no published port; Traefik reaches it on the `proxy` network (labels in
[compose.yml](compose.yml)). The router rule leaves out `/healthz`, which needs no login and is only
meant for the Docker health check. Put the CrowdSec middleware on the router.

The session cookie is `SameSite=Strict`. A link from another site (e.g. from Home Assistant) is
reloaded once so the cookie is sent, which saves you a second sign-in.

## Emergency restore without easy-rustic

If easy-rustic is broken or gone, any machine with restic can read the backup:

```sh
export RESTIC_REPOSITORY='s3:https://<endpoint>/<bucket>/easy-rustic'
export RESTIC_PASSWORD_FILE=./repo_password        # the password from secrets/
export AWS_ACCESS_KEY_ID='<access key>'
export AWS_SECRET_ACCESS_KEY='<secret key>'

restic snapshots                                  # list the restore points
restic ls latest /sources/volume1/Dokumente       # look inside one
restic restore latest --target ./restore --include /sources/volume1/Dokumente/Steuer
restic mount ./mnt                                # or browse all snapshots as a folder (Linux/macOS)
```

restic runs on Linux, macOS and Windows ([installation](https://restic.readthedocs.io/en/stable/020_installation.html)).
The rustic command line works the same way (`RUSTIC_REPOSITORY`, `RUSTIC_PASSWORD_FILE`).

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

## License

AGPL-3.0-or-later
