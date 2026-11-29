-- v2 histories may have been produced by unguarded laboratory writers.
-- Do not infer death or mark those sessions managed retroactively.
CREATE TABLE owner_sequence (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    last_owner INTEGER NOT NULL CHECK(last_owner>=0)
) STRICT;
INSERT INTO owner_sequence VALUES(1,COALESCE((SELECT MAX(owner) FROM frame_counter),0));
CREATE TABLE managed_session (
    session_id TEXT PRIMARY KEY NOT NULL REFERENCES frame_counter(session_id) ON DELETE CASCADE
) STRICT;
PRAGMA user_version=3;
