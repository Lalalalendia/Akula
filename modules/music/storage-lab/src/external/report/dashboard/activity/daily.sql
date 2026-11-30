SELECT o.observed_at_ms/86400000 AS day,SUM(o.estimated_ms),COUNT(*)
FROM observation o JOIN observation_session s ON s.id=o.session_id
WHERE s.scope=?1 AND o.observed_at_ms>=?2 AND o.observed_at_ms<?3
GROUP BY day ORDER BY day;
