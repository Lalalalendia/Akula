# MUSIC-09d-a — top external playback labels

Read-only ranking contract, independent of the native period-report UI.
It reuses the same SQLite format validation and read transaction as
period totals. A single ranking request returns tracks, artists and
albums from one committed snapshot for a caller-supplied UTC [lo, hi)
window and a top limit of 1–50 per list. Missing history returns an
explicit absent/empty result; invalid/foreign data remains an error.

Order is summed estimated playback milliseconds descending, then exact
metadata in binary order to resolve ties deterministically. Each list
reports whether more rows exist. Receipt counts are contributing
observations, not plays. Track identity is source/title/artist/album;
artist identity is source/artist; album identity is source/artist/album.
Missing or ASCII-whitespace-only artist and album names are omitted from
their respective rankings. Labels are not normalized, split, mapped to
provider IDs or merged across different source values. Consequently
artist/album totals need not sum to the complete playback total.

Only bounded output is guaranteed; SQL aggregation cost depends on the
size of stored history. Run on a background reader. A separate ranking
request is not the same committed snapshot as an earlier period-total
request, even with identical date bounds. Native integration should
make the snapshot distinction explicit or compute both in one read
transaction. No history creation, migration, new registry dependency,
network access or actual-audio claims.

Six real SQLite tests cover validation and missing history, duration
versus receipt count, period/scope isolation, metadata grouping, stable
top limits, uncommitted WAL rows and foreign database refusal.

MUSIC-09d-b adds a native dashboard snapshot: all four periods' totals
and rankings share one read transaction. Three metadata groupings
produce the top ten for each calendar window, with a bounded 120-label
result. The same reader supports standalone totals or dashboard results;
exclusive admission is shared. The UI switches period and category from
the cached snapshot without new I/O or changing the snapshot timestamp.
