-- v1 interval histories are retained verbatim; new sessions choose one mode.
CREATE TABLE frame_counter (
    session_id TEXT PRIMARY KEY NOT NULL REFERENCES session(id) ON DELETE CASCADE,
    owner INTEGER NOT NULL CHECK(owner > 0),
    generation INTEGER NOT NULL CHECK(generation > 0),
    revision INTEGER NOT NULL CHECK(revision >= generation),
    sample_rate INTEGER NOT NULL CHECK(sample_rate BETWEEN 8000 AND 384000),
    frames INTEGER NOT NULL CHECK(frames >= 0),
    UNIQUE(owner,generation)
) STRICT;
CREATE TRIGGER frame_excludes_segments BEFORE INSERT ON frame_counter
WHEN EXISTS(SELECT 1 FROM segment WHERE session_id=NEW.session_id)
BEGIN SELECT RAISE(ABORT,'mixed history mode'); END;
CREATE TRIGGER segment_excludes_frames BEFORE INSERT ON segment
WHEN EXISTS(SELECT 1 FROM frame_counter WHERE session_id=NEW.session_id)
BEGIN SELECT RAISE(ABORT,'mixed history mode'); END;
PRAGMA user_version=2;
