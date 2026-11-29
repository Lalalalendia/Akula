WITH history AS (
    SELECT s.provider,s.track,f.frames,
        (f.frames / f.sample_rate) * 1000
          + (f.frames % f.sample_rate) * 1000 / f.sample_rate AS ms,
        f.frames >= (MIN(s.duration_ms,30000) * f.sample_rate + 999) / 1000 AS qualified
    FROM session s JOIN frame_counter f ON f.session_id=s.id
    WHERE s.account=?1
)
SELECT COALESCE(SUM(ms),0),
       COALESCE(SUM(frames>0),0),
       COALESCE(SUM(qualified),0),
       (SELECT COUNT(*) FROM (
          SELECT provider,track FROM history WHERE qualified GROUP BY provider,track
       ))
FROM history;
