WITH labels AS (
    SELECT
        SUM(CASE WHEN o.observed_at_ms>=?3 THEN o.estimated_ms ELSE 0 END) AS day_ms,
        COUNT(CASE WHEN o.observed_at_ms>=?3 THEN 1 END) AS day_n,
        SUM(CASE WHEN o.observed_at_ms>=?4 THEN o.estimated_ms ELSE 0 END) AS week_ms,
        COUNT(CASE WHEN o.observed_at_ms>=?4 THEN 1 END) AS week_n,
        SUM(CASE WHEN o.observed_at_ms>=?5 THEN o.estimated_ms ELSE 0 END) AS month_ms,
        COUNT(CASE WHEN o.observed_at_ms>=?5 THEN 1 END) AS month_n,
        SUM(o.estimated_ms) AS all_ms, COUNT(*) AS all_n
    FROM observation o JOIN observation_session s ON s.id=o.session_id
    WHERE s.scope=?1 AND o.observed_at_ms>=0 AND o.observed_at_ms<?2
    GROUP BY o.source,o.title,o.artist,o.album
)
SELECT
    COALESCE(SUM(day_ms),0), COALESCE(SUM(day_n),0), COUNT(CASE WHEN day_n>0 THEN 1 END),
    COALESCE(SUM(week_ms),0), COALESCE(SUM(week_n),0), COUNT(CASE WHEN week_n>0 THEN 1 END),
    COALESCE(SUM(month_ms),0), COALESCE(SUM(month_n),0), COUNT(CASE WHEN month_n>0 THEN 1 END),
    COALESCE(SUM(all_ms),0), COALESCE(SUM(all_n),0), COUNT(*)
FROM labels;
