SELECT
    COUNT(DISTINCT CASE WHEN o.observed_at_ms>=?3 THEN o.session_id END),
    COUNT(DISTINCT CASE WHEN o.observed_at_ms>=?3 THEN o.source END COLLATE BINARY),
    COUNT(DISTINCT CASE WHEN o.observed_at_ms>=?3 THEN (o.observed_at_ms/86400000) END),
    MIN(CASE WHEN o.observed_at_ms>=?3 THEN o.observed_at_ms END),
    MAX(CASE WHEN o.observed_at_ms>=?3 THEN o.observed_at_ms END),
    COUNT(DISTINCT CASE WHEN o.observed_at_ms>=?4 THEN o.session_id END),
    COUNT(DISTINCT CASE WHEN o.observed_at_ms>=?4 THEN o.source END COLLATE BINARY),
    COUNT(DISTINCT CASE WHEN o.observed_at_ms>=?4 THEN (o.observed_at_ms/86400000) END),
    MIN(CASE WHEN o.observed_at_ms>=?4 THEN o.observed_at_ms END),
    MAX(CASE WHEN o.observed_at_ms>=?4 THEN o.observed_at_ms END),
    COUNT(DISTINCT CASE WHEN o.observed_at_ms>=?5 THEN o.session_id END),
    COUNT(DISTINCT CASE WHEN o.observed_at_ms>=?5 THEN o.source END COLLATE BINARY),
    COUNT(DISTINCT CASE WHEN o.observed_at_ms>=?5 THEN (o.observed_at_ms/86400000) END),
    MIN(CASE WHEN o.observed_at_ms>=?5 THEN o.observed_at_ms END),
    MAX(CASE WHEN o.observed_at_ms>=?5 THEN o.observed_at_ms END),
    COUNT(DISTINCT o.session_id),
    COUNT(DISTINCT o.source COLLATE BINARY),
    COUNT(DISTINCT (o.observed_at_ms/86400000)),
    MIN(o.observed_at_ms),
    MAX(o.observed_at_ms)
FROM observation o JOIN observation_session s ON s.id=o.session_id
WHERE s.scope=?1 AND o.observed_at_ms>=0 AND o.observed_at_ms<?2;
