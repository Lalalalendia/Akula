-- Preserve receipt identities while retiring sessions affected by deletion.
-- No deleted metadata is retained. The trigger also fences old open clients.
CREATE TABLE observation_retired_session (
    id INTEGER PRIMARY KEY REFERENCES observation_session(id) ON DELETE CASCADE
) STRICT;
CREATE TRIGGER observation_retired_guard BEFORE INSERT ON observation
WHEN EXISTS(SELECT 1 FROM observation_retired_session WHERE id=NEW.session_id)
BEGIN
    SELECT RAISE(ABORT,'retired observation session');
END;
PRAGMA user_version=2;
