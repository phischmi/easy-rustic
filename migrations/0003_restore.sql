-- Parameters of jobs that need more than a source (restore: snapshot, paths, target).
ALTER TABLE jobs ADD COLUMN payload TEXT;
-- What a job did, in words ("3 alte Stände gelöscht, 1,2 GB frei").
ALTER TABLE jobs ADD COLUMN result TEXT;

-- Snapshots as of the last refresh, so pages don't have to ask the repository.
CREATE TABLE snapshots (
    id       TEXT PRIMARY KEY,
    time     INTEGER NOT NULL,
    hostname TEXT NOT NULL,
    paths    TEXT NOT NULL,
    bytes    INTEGER
);

-- File lists of opened snapshots, for browsing and search.
CREATE TABLE snapshot_index (
    snapshot_id TEXT PRIMARY KEY,
    indexed_at  INTEGER NOT NULL
);
CREATE TABLE snapshot_files (
    snapshot_id TEXT NOT NULL REFERENCES snapshot_index(snapshot_id) ON DELETE CASCADE,
    path        TEXT NOT NULL,
    parent      TEXT NOT NULL,
    name        TEXT NOT NULL,
    is_dir      INTEGER NOT NULL,
    size        INTEGER NOT NULL,
    mtime       INTEGER,
    PRIMARY KEY (snapshot_id, path)
) WITHOUT ROWID;
CREATE INDEX snapshot_files_parent ON snapshot_files (snapshot_id, parent);
