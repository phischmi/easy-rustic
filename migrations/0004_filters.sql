-- Optional regular expression: only snapshot folders whose name matches.
ALTER TABLE sources ADD COLUMN snapshot_pattern TEXT NOT NULL DEFAULT '';
