WITH labels AS (
    SELECT o.source AS source,
        CASE WHEN ?4=0 THEN o.title ELSE '' END AS title,
        o.artist AS artist,
        CASE WHEN ?4=1 THEN '' ELSE o.album END AS album,
        o.estimated_ms AS ms
    FROM observation o JOIN observation_session s ON s.id=o.session_id
    WHERE s.scope=?1 AND o.observed_at_ms>=?2 AND o.observed_at_ms<?3
        AND (?4<>1 OR trim(o.artist, char(9,10,11,12,13,32))<>'')
        AND (?4<>2 OR trim(o.album, char(9,10,11,12,13,32))<>'')
)
SELECT source,title,artist,album,SUM(ms) AS estimated_ms,COUNT(*) AS observations
FROM labels
GROUP BY source COLLATE BINARY,title COLLATE BINARY,artist COLLATE BINARY,album COLLATE BINARY
ORDER BY estimated_ms DESC,source COLLATE BINARY,title COLLATE BINARY,artist COLLATE BINARY,album COLLATE BINARY
LIMIT ?5;
