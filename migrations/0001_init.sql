CREATE TABLE ui_sessions (
    token_hash   TEXT PRIMARY KEY,
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL,
    user_agent   TEXT
);

CREATE TABLE sources (
    id          INTEGER PRIMARY KEY,
    kind        TEXT NOT NULL DEFAULT 'folder',
    name        TEXT NOT NULL,
    path        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    excludes    TEXT NOT NULL DEFAULT '',
    enabled     INTEGER NOT NULL DEFAULT 1,
    created_at  INTEGER NOT NULL
);

-- One row per queued, running or finished job. Only one job runs at a time.
CREATE TABLE jobs (
    id              INTEGER PRIMARY KEY,
    kind            TEXT NOT NULL,
    source_id       INTEGER REFERENCES sources(id) ON DELETE SET NULL,
    label           TEXT NOT NULL,
    status          TEXT NOT NULL,
    queued_at       INTEGER NOT NULL,
    started_at      INTEGER,
    finished_at     INTEGER,
    snapshot_id     TEXT,
    files_processed INTEGER,
    bytes_processed INTEGER,
    data_added      INTEGER,
    error           TEXT,
    stderr          TEXT
);
CREATE INDEX jobs_status ON jobs (status, id);
CREATE INDEX jobs_kind ON jobs (kind, id);

-- Repository figures after each job; the history feeds the storage forecast.
CREATE TABLE repo_stats (
    id              INTEGER PRIMARY KEY,
    taken_at        INTEGER NOT NULL,
    stored_bytes    INTEGER NOT NULL,
    protected_bytes INTEGER NOT NULL,
    snapshot_count  INTEGER NOT NULL,
    oldest_snapshot INTEGER
);
