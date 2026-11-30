SELECT o.observed_at_ms,o.session_id,o.seq,o.estimated_ms,o.source,o.title,o.artist,o.album
FROM observation o JOIN observation_session s ON s.id=o.session_id
WHERE s.scope=?1 AND o.observed_at_ms>=?2 AND o.observed_at_ms<?3
    AND (?4 IS NULL OR o.source=?4 COLLATE BINARY)
    AND (?5='' OR
        (?6 IN (0,1) AND instr(lower(o.title),lower(?5))>0) OR
        (?6 IN (0,2) AND instr(lower(o.artist),lower(?5))>0) OR
        (?6 IN (0,3) AND instr(lower(o.album),lower(?5))>0))
ORDER BY o.session_id ASC,o.seq ASC;
