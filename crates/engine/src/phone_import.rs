use super::Engine;
use crate::encode::{decode_ogg_opus_bounded, peaks};
use crate::storage::{NewAudio, NewEvent};
use crate::types::{EngineEvent, Source};
use crate::{Error, Result};
use std::io::Cursor;
use uuid::Uuid;
use zeroize::Zeroizing;

pub struct PhoneClip {
    pub offset_ms: i64,
    pub duration_ms: i64,
    pub opus: Zeroizing<Vec<u8>>,
}

pub struct PhoneReceipt {
    pub clips: usize,
    pub already_received: bool,
}

impl Engine {
    pub fn import_phone_visit(
        &self,
        id: Uuid,
        started_at: i64,
        ended_at: i64,
        clips: Vec<PhoneClip>,
    ) -> Result<PhoneReceipt> {
        let shared = &self.shared;
        let store = &shared.store;
        if id.get_version_num() != 4 || clips.is_empty() || clips.len() > 2048
            || started_at <= 0 || ended_at < started_at || ended_at - started_at > 86_400_000
        {
            return Err(Error::Other("Invalid visit bounds".into()));
        }
        let mut previous_offset = -1;
        let mut prepared = Vec::with_capacity(clips.len());
        for clip in clips {
            let start = started_at.checked_add(clip.offset_ms);
            let end = start.and_then(|start| start.checked_add(clip.duration_ms));
            let (Some(start), Some(end)) = (start, end) else {
                return Err(Error::Other("Invalid visit timestamp".into()));
            };
            if clip.offset_ms < 0 || clip.offset_ms < previous_offset || !(1..=31_000).contains(&clip.duration_ms)
                || end > ended_at.saturating_add(32) || clip.opus.len() > 256 * 1024
            {
                return Err(Error::Other("Invalid visit clip bounds".into()));
            }
            previous_offset = clip.offset_ms;
            let samples = Zeroizing::new(decode_ogg_opus_bounded(Cursor::new(&*clip.opus), 32 * 16_000)?);
            if (samples.len() as i64 / 16).abs_diff(clip.duration_ms) > 1 {
                return Err(Error::Other("Visit clip duration does not match the audio".into()));
            }
            let date = chrono::DateTime::from_timestamp_millis(start)
                .ok_or_else(|| Error::Other("Invalid visit timestamp".into()))?
                .with_timezone(&chrono::Local);
            let clip_id = Uuid::now_v7();
            let dir = store.data_dir().join("audio").join(date.format("%Y/%m/%d").to_string());
            let path = dir.join(format!("{clip_id}.ogg"));
            prepared.push((clip_id, start, end, dir, path, clip, peaks(&samples)));
        }
        let _gate = shared.persist_gate.lock();
        if let Some(clips) = store.received_visit(id)? {
            return Ok(PhoneReceipt { clips, already_received: true });
        }
        let mut written = Vec::with_capacity(prepared.len());
        let inserted = (|| {
            let mut events = Vec::with_capacity(prepared.len());
            for (clip_id, start, end, dir, path, mut clip, peaks) in prepared {
                std::fs::create_dir_all(&dir)?;
                let bytes = store.write_audio(&path, std::mem::take(&mut *clip.opus))?;
                written.push(path.clone());
                events.push((clip_id, NewEvent {
                    session_id: id,
                    source: Source::Mic,
                    started_at: start,
                    ended_at: end,
                    audio: Some(NewAudio {
                        path,
                        sample_rate: 16_000,
                        duration_ms: clip.duration_ms,
                        bytes: bytes as i64,
                        peaks,
                    }),
                }));
            }
            store.insert_phone_visit(id, started_at, ended_at, &events)
        })();
        let events = match inserted {
            Ok(events) => events,
            Err(error) => {
                for path in written {
                    let _ = shared.discard_audio(&path);
                }
                return Err(error);
            }
        };
        let clips = events.len();
        for event in events {
            shared.emit(EngineEvent::EventUpserted(event));
        }
        shared.refresh_backlog();
        let _ = shared.wake.try_send(());
        Ok(PhoneReceipt { clips, already_received: false })
    }
}
