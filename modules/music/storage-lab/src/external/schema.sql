-- External-player estimates only. Never share exact PCM history tables.
CREATE TABLE observation_session (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    scope TEXT NOT NULL
) STRICT;
CREATE INDEX observation_session_scope ON observation_session(scope);
CREATE TABLE observation (
    session_id INTEGER NOT NULL REFERENCES observation_session(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL CHECK(seq>0),
    observed_at_ms INTEGER NOT NULL CHECK(observed_at_ms>=0),
    estimated_ms INTEGER NOT NULL CHECK(estimated_ms BETWEEN 1 AND 8000),
    source TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT NOT NULL,
    PRIMARY KEY(session_id,seq)
) STRICT;
CREATE INDEX observation_session_time ON observation(session_id,observed_at_ms);
PRAGMA application_id=1095454038;
PRAGMA user_version=1;
