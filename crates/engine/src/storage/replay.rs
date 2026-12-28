//! The read-only local replay projection excludes recordings and forwards only the bounded turns.

use rusqlite::params;
use uuid::Uuid;

use super::{Store, read};
use crate::{Result, types::Source};

pub struct ReplayTurn {
    pub event_id: Uuid,
    pub segment_id: Uuid,
    pub start_ms: i64,
    pub end_ms: i64,
    pub source: Source,
    pub speaker: Option<String>,
    pub mixed: bool,
    pub phone: bool,
    pub audio: bool,
    pub text: String,
}

impl Store {
    /// Text turns intersecting the inclusive time window. Reads at most one row beyond the
    /// protocol page and one character beyond each text cap, so truncation can be reported.
    pub fn replay_turns(&self, from_ms: i64, to_ms: i64) -> Result<Vec<ReplayTurn>> {
        let conn = self.connection.lock();
        let mut statement = conn.prepare(
            "SELECT e.id, t.id, e.started_at, t.start_ms, t.end_ms, e.source,
                    substr(COALESCE(p.label, s.label), 1, 81), visit.mixed, visit.local_only,
                    (a.rel_path IS NOT NULL AND a.expired_at IS NULL), substr(trim(t.text), 1, 501)
             FROM audio_events e JOIN transcript_segments t ON t.event_id = e.id
             JOIN sessions visit ON visit.id = e.session_id
             LEFT JOIN speakers p ON p.id = t.speaker_id
             LEFT JOIN speakers s ON s.id = e.speaker_id
             LEFT JOIN audio_assets a ON a.id = e.asset_id
             WHERE e.started_at <= ?2 AND e.ended_at >= ?1 AND e.status = 'done'
               AND t.start_ms <= ?2 - e.started_at AND t.end_ms >= ?1 - e.started_at
               AND t.start_ms <= t.end_ms AND trim(t.text) != ''
             ORDER BY e.started_at + t.start_ms, t.id LIMIT 81",
        )?;
        let mut rows = statement.query(params![from_ms, to_ms])?;
        let mut turns = Vec::new();
        while let Some(row) = rows.next()? {
            let start: i64 = row.get(2)?;
            let Some(start_ms) = start.checked_add(row.get(3)?) else {
                continue;
            };
            let Some(end_ms) = start.checked_add(row.get(4)?) else {
                continue;
            };
            let text: String = row.get(10)?;
            if start_ms > to_ms || end_ms < from_ms || end_ms < start_ms || text.trim().is_empty() {
                continue;
            }
            turns.push(ReplayTurn {
                event_id: read::uuid(row, 0)?,
                segment_id: read::uuid(row, 1)?,
                start_ms,
                end_ms,
                source: read::source(row, 5)?,
                speaker: row.get(6)?,
                mixed: row.get(7)?,
                phone: row.get(8)?,
                audio: row.get(9)?,
                text,
            });
        }
        Ok(turns)
    }
}
