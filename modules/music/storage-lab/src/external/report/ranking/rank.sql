WITH labels AS (
    SELECT o.source AS source,
        CASE WHEN ?4=0 THEN o.title ELSE '' END AS title,
        o.artist AS artist,
        CASE WHEN ?4=1 THEN '' ELSE o.album END AS album,
        SUM(CASE WHEN o.observed_at_ms>=?6 THEN o.estimated_ms ELSE 0 END) AS day_ms,
        COUNT(CASE WHEN o.observed_at_ms>=?6 THEN 1 END) AS day_n,
        SUM(CASE WHEN o.observed_at_ms>=?7 THEN o.estimated_ms ELSE 0 END) AS week_ms,
        COUNT(CASE WHEN o.observed_at_ms>=?7 THEN 1 END) AS week_n,
        SUM(CASE WHEN o.observed_at_ms>=?8 THEN o.estimated_ms ELSE 0 END) AS month_ms,
        COUNT(CASE WHEN o.observed_at_ms>=?8 THEN 1 END) AS month_n,
        SUM(o.estimated_ms) AS all_ms, COUNT(*) AS all_n
    FROM observation o JOIN observation_session s ON s.id=o.session_id
    WHERE s.scope=?1 AND o.observed_at_ms>=?3 AND o.observed_at_ms<?2
        AND (?4<>1 OR trim(o.artist, char(9,10,11,12,13,32))<>'')
        AND (?4<>2 OR trim(o.album, char(9,10,11,12,13,32))<>'')
    GROUP BY o.source COLLATE BINARY,(CASE WHEN ?4=0 THEN o.title ELSE '' END) COLLATE BINARY,
        o.artist COLLATE BINARY,(CASE WHEN ?4=1 THEN '' ELSE o.album END) COLLATE BINARY
), windows AS (
    SELECT 0 AS period,source,title,artist,album,day_ms AS ms,day_n AS n FROM labels WHERE day_n>0
    UNION ALL SELECT 1,source,title,artist,album,week_ms,week_n FROM labels WHERE week_n>0
    UNION ALL SELECT 2,source,title,artist,album,month_ms,month_n FROM labels WHERE month_n>0
    UNION ALL SELECT 3,source,title,artist,album,all_ms,all_n FROM labels
), ranked AS (
    SELECT *, ROW_NUMBER() OVER (PARTITION BY period ORDER BY ms DESC,
        source COLLATE BINARY,title COLLATE BINARY,artist COLLATE BINARY,album COLLATE BINARY) AS position
    FROM windows
)
SELECT period,source,title,artist,album,ms,n
FROM ranked WHERE position<=?5
ORDER BY period,position;
