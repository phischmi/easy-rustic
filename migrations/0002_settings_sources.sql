-- App settings edited in the UI, one JSON document per key.
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- A source can point at a folder of dated NAS snapshots; each run then
-- backs up the newest one (plus an optional subfolder inside it).
ALTER TABLE sources ADD COLUMN snapshot_mode INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sources ADD COLUMN subpath TEXT NOT NULL DEFAULT '';
