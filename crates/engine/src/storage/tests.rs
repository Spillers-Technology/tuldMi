//! Additional checks for requirements beyond the integration contract.

use super::*;

fn setup() -> Result<(tempfile::TempDir, Store)> {
    let directory = tempfile::tempdir()?;
    let store = Store::open(directory.path())?;
    Ok((directory, store))
}

fn audio(path: PathBuf) -> NewAudio {
    NewAudio {
        path,
        sample_rate: 16_000,
        duration_ms: 100,
        bytes: 4,
        peaks: vec![1, 2],
    }
}

fn insert(
    store: &Store,
    session: &Session,
    at: i64,
    asset: Option<NewAudio>,
) -> Result<SpeechEvent> {
    store.insert_event(&NewEvent {
        session_id: session.id,
        source: Source::Mic,
        started_at: at,
        ended_at: at + 100,
        audio: asset,
    })
}

#[test]
fn connection_settings_paths_and_seed_ids_survive_reopen() -> Result<()> {
    let (directory, store) = setup()?;
    let speaker = store.default_speaker(Source::Mic)?;
    let session = store.start_session(0)?;
    let event = insert(
        &store,
        &session,
        1,
        Some(audio(directory.path().join("audio/nested/a.ogg"))),
    )?;
    assert_eq!(event.id.get_version_num(), 7);
    assert_eq!(speaker.id.get_version_num(), 7);
    {
        let connection = store.connection.lock();
        for (pragma, expected) in [
            // FULL: a committed event row must not roll back after power loss while its
            // audio file survives (review R1 finding 7).
            ("synchronous", 2),
            ("foreign_keys", 1),
            ("busy_timeout", 5000),
        ] {
            assert_eq!(
                connection.pragma_query_value(None, pragma, |row| row.get::<_, i64>(0))?,
                expected
            );
        }
        assert_eq!(
            connection.pragma_query_value(None, "journal_mode", |row| row.get::<_, String>(0))?,
            "wal"
        );
        let (id, path): (String, String) =
            connection.query_row("SELECT id, rel_path FROM audio_assets", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        assert_eq!(
            id,
            Uuid::parse_str(&id)
                .map_err(|e| Error::Other(e.to_string()))?
                .to_string()
        );
        assert_eq!(path, "audio/nested/a.ogg");
    }
    drop(store);
    let reopened = Store::open(directory.path())?;
    assert_eq!(reopened.default_speaker(Source::Mic)?, speaker);
    assert_eq!(reopened.get_event(event.id)?, Some(event));
    Ok(())
}

#[test]
fn outside_paths_and_failed_event_insert_leave_no_rows() -> Result<()> {
    let (directory, store) = setup()?;
    let outside = tempfile::tempdir()?;
    let session = store.start_session(0)?;
    for path in [
        outside.path().join("outside.ogg"),
        PathBuf::from("audio/relative.ogg"),
        directory.path().join("../outside.ogg"),
    ] {
        assert!(insert(&store, &session, 1, Some(audio(path))).is_err());
    }
    let invalid_session = Session {
        id: Uuid::now_v7(),
        started_at: 0,
        ended_at: None,
    };
    assert!(
        insert(
            &store,
            &invalid_session,
            1,
            Some(audio(directory.path().join("audio/a.ogg")))
        )
        .is_err()
    );
    assert_eq!(store.counts()?, (0, 0));
    assert_eq!(store.audio_usage()?, (0, 0));
    assert_eq!(store.backlog()?, 0);
    Ok(())
}

#[test]
fn transcript_failure_rolls_back_segments_fts_and_status() -> Result<()> {
    let (_directory, store) = setup()?;
    let session = store.start_session(0)?;
    let event = insert(&store, &session, 10, None)?;
    let segment = NewSegment {
        start_ms: 7,
        end_ms: 20,
        text: "original words".into(),
        confidence: None,
        speaker_id: None,
    };
    let original = store.save_transcript(event.id, &[segment], Some("en"), "model")?;
    store.connection.lock().execute_batch(
        "CREATE TEMP TRIGGER reject_segment BEFORE INSERT ON transcript_segments
         WHEN new.text = 'reject' BEGIN SELECT RAISE(ABORT, 'injected failure'); END;",
    )?;
    let segments = [
        NewSegment {
            start_ms: 0,
            end_ms: 10,
            text: "replacement".into(),
            confidence: None,
            speaker_id: None,
        },
        NewSegment {
            start_ms: 10,
            end_ms: 20,
            text: "reject".into(),
            confidence: None,
            speaker_id: None,
        },
    ];
    assert!(
        store
            .save_transcript(event.id, &segments, None, "other")
            .is_err()
    );
    assert_eq!(store.get_event(event.id)?, Some(original));
    assert_eq!(
        store
            .search(&SearchQuery {
                text: "original".into(),
                ..Default::default()
            })?
            .len(),
        1
    );
    assert!(
        store
            .search(&SearchQuery {
                text: "replacement".into(),
                ..Default::default()
            })?
            .is_empty()
    );
    Ok(())
}

#[test]
fn settings_merge_and_invalid_values_fall_back() -> Result<()> {
    let (_directory, store) = setup()?;
    for (json, expected) in [
        (
            r#"{"micEnabled":false,"futureKey":42}"#,
            Settings {
                mic_enabled: false,
                ..Settings::default()
            },
        ),
        ("broken", Settings::default()),
        (r#"{"retention":"futurePolicy"}"#, Settings::default()),
    ] {
        store.connection.lock().execute(
            "INSERT INTO settings (key, value) VALUES ('settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [json],
        )?;
        assert_eq!(store.load_settings()?, expected);
    }
    Ok(())
}

#[test]
fn nested_orphans_and_expired_paths_are_found_without_unlinking() -> Result<()> {
    let (directory, store) = setup()?;
    assert!(store.orphan_audio_files()?.is_empty());
    std::fs::create_dir_all(directory.path().join("audio/nested/deeper"))?;
    let live = directory.path().join("audio/nested/live.ogg");
    let expired = directory.path().join("audio/nested/deeper/expired.ogg");
    let orphan = directory.path().join("audio/stray.ogg");
    for path in [&live, &expired, &orphan] {
        std::fs::write(path, b"OggS")?;
    }
    let session = store.start_session(0)?;
    insert(&store, &session, 1, Some(audio(live)))?;
    let event = insert(&store, &session, 2, Some(audio(expired.clone())))?;
    assert_eq!(store.expire_event_audio(event.id)?, Some(expired.clone()));
    assert_eq!(store.expire_event_audio(event.id)?, None);
    let mut expected = vec![expired, orphan];
    expected.sort();
    assert_eq!(store.orphan_audio_files()?, expected);
    assert!(expected.iter().all(|path| path.exists()));
    assert!(!store.retry_event(event.id)?);
    Ok(())
}

#[test]
fn search_sanitizes_tokens_and_obeys_event_dates_offsets_and_limits() -> Result<()> {
    let (_directory, store) = setup()?;
    let session = store.start_session(0)?;
    let mut last = None;
    for at in 0..205 {
        let event = insert(&store, &session, at, None)?;
        store.save_transcript(
            event.id,
            &[
                NewSegment {
                    start_ms: 70,
                    end_ms: 80,
                    text: "budget Thursday".into(),
                    confidence: None,
                    speaker_id: None,
                },
                NewSegment {
                    start_ms: 20,
                    end_ms: 30,
                    text: "other".into(),
                    confidence: None,
                    speaker_id: None,
                },
            ],
            None,
            "m",
        )?;
        last = Some(event.id);
    }
    let query = SearchQuery {
        text: "-budget (Thurs*)".into(),
        ..Default::default()
    };
    assert_eq!(store.search(&query)?.len(), DEFAULT_SEARCH_LIMIT as usize);
    let all = store.search(&SearchQuery {
        limit: Some(1000),
        ..query.clone()
    })?;
    assert_eq!(all.len(), 200);
    assert_eq!(Some(all[0].event_id), last);
    assert_eq!(all[0].at, 274);
    assert!(all[0].snippet.contains(HIGHLIGHT_START));
    let filtered = store.search(&SearchQuery {
        from: Some(204),
        to: Some(204),
        ..query.clone()
    })?;
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].at, 274);
    assert!(
        store
            .search(&SearchQuery {
                limit: Some(0),
                ..query
            })?
            .is_empty()
    );
    let page = store.list_events(None, 200)?;
    assert_eq!(page.len(), 200);
    assert!(
        page.iter()
            .all(|e| e.segments.len() == 2 && e.segments[0].start_ms == 20)
    );
    for text in ["'''", "\"*():^", "a\0b", "NEAR(a b)", "col:val"] {
        store.search(&SearchQuery {
            text: text.into(),
            ..Default::default()
        })?;
    }
    let filtered_only = store.search(&SearchQuery {
        from: Some(204),
        ..Default::default()
    })?;
    assert_eq!(filtered_only.len(), 2);
    Ok(())
}

#[test]
fn deletion_cascades_fts_and_preserves_settings_models_and_speakers() -> Result<()> {
    let (directory, store) = setup()?;
    let speaker = store.default_speaker(Source::Mic)?;
    let session = store.start_session(10)?;
    let event = insert(
        &store,
        &session,
        20,
        Some(audio(directory.path().join("audio/a.ogg"))),
    )?;
    store.save_transcript(
        event.id,
        &[NewSegment {
            start_ms: 0,
            end_ms: 10,
            text: "words".into(),
            confidence: None,
            speaker_id: None,
        }],
        None,
        "m",
    )?;
    let settings = Settings {
        mic_enabled: false,
        ..Settings::default()
    };
    store.save_settings(&settings)?;
    let model = InstalledModel {
        model_id: "m".into(),
        path: directory.path().join("models/m.bin"),
        bytes: 42,
        sha256: "abc".into(),
    };
    store.record_model(&model)?;
    assert_eq!(store.delete_all_history()?.len(), 1);
    assert_eq!(store.counts()?, (0, 0));
    assert_eq!(store.backlog()?, 0);
    assert_eq!(store.audio_usage()?, (0, 0));
    assert!(
        store
            .search(&SearchQuery {
                text: "words".into(),
                ..Default::default()
            })?
            .is_empty()
    );
    assert_eq!(store.load_settings()?, settings);
    assert_eq!(store.installed_models()?, vec![model]);
    assert_eq!(store.default_speaker(Source::Mic)?, speaker);
    assert_eq!(store.close_dangling_sessions()?, 0);
    Ok(())
}

#[test]
fn claiming_a_job_rolls_back_when_the_event_update_fails() -> Result<()> {
    let (_directory, store) = setup()?;
    let session = store.start_session(0)?;
    let event = insert(&store, &session, 1, None)?;
    store.connection.lock().execute_batch(
        "CREATE TEMP TRIGGER reject_claim BEFORE UPDATE ON audio_events
         WHEN new.status = 'transcribing' BEGIN SELECT RAISE(ABORT, 'injected failure'); END;",
    )?;
    assert!(store.next_job().is_err());
    assert_eq!(store.backlog()?, 1);
    assert_eq!(
        store.get_event(event.id)?.map(|e| e.status),
        Some(EventStatus::Queued)
    );
    store
        .connection
        .lock()
        .execute_batch("DROP TRIGGER reject_claim")?;
    let job = store
        .next_job()?
        .ok_or_else(|| Error::Other("missing queued job".into()))?;
    assert_eq!(job.attempts, 1);
    assert_eq!(job.audio_path, None);
    assert_eq!(store.recover_interrupted_jobs()?, 1);
    let job = store
        .next_job()?
        .ok_or_else(|| Error::Other("missing recovered job".into()))?;
    assert_eq!(job.attempts, 2);
    Ok(())
}

#[test]
fn dangling_sessions_use_the_last_event_end_or_the_session_start() -> Result<()> {
    let (_directory, store) = setup()?;
    let empty = store.start_session(100)?;
    let occupied = store.start_session(200)?;
    let ended = store.start_session(300)?;
    insert(&store, &occupied, 500, None)?;
    insert(&store, &occupied, 1000, None)?;
    store.end_session(ended.id, 350)?;
    assert_eq!(store.close_dangling_sessions()?, 2);
    for (session, expected) in [(empty, 100), (occupied, 1100), (ended, 350)] {
        let actual: i64 = store.connection.lock().query_row(
            "SELECT ended_at FROM sessions WHERE id = ?1",
            [session.id.to_string()],
            |row| row.get(0),
        )?;
        assert_eq!(actual, expected);
    }
    assert_eq!(store.close_dangling_sessions()?, 0);
    Ok(())
}

#[test]
fn read_only_store_reads_filters_and_never_writes() -> Result<()> {
    let (directory, store) = setup()?;
    let session = store.start_session(0)?;
    let me = insert(&store, &session, 1_000, None)?;
    let remote = store.insert_event(&NewEvent {
        session_id: session.id,
        source: Source::System,
        started_at: 2_000,
        ended_at: 2_100,
        audio: None,
    })?;
    store.save_transcript(me.id, &[NewSegment { start_ms: 0, end_ms: 100, text: "send the deck".into(), confidence: None , speaker_id: None}], Some("en"), "tiny")?;
    store.save_transcript(remote.id, &[NewSegment { start_ms: 0, end_ms: 100, text: "the deck is late".into(), confidence: None , speaker_id: None}], Some("en"), "tiny")?;

    let reader = Store::open_read_only(directory.path())?;
    let all = |sources: Vec<Source>, from: Option<i64>| EventFilter { from, to: None, sources, newest_first: true, limit: 10 };
    let ids = |events: Vec<SpeechEvent>| events.into_iter().map(|e| e.id).collect::<Vec<_>>();
    assert_eq!(ids(reader.events_matching(&all(vec![], None))?), vec![remote.id, me.id]);
    assert_eq!(ids(reader.events_matching(&all(vec![Source::Mic], None))?), vec![me.id]);
    assert_eq!(ids(reader.events_matching(&all(vec![], Some(1_500)))?), vec![remote.id]);
    let oldest_first = EventFilter { newest_first: false, ..all(vec![], None) };
    assert_eq!(ids(reader.events_matching(&oldest_first)?), vec![me.id, remote.id]);
    assert_eq!(reader.event_summary(None, &[Source::Mic])?, (1, Some(1_000)));
    assert_eq!(reader.event_summary(Some(5_000), &[])?, (0, None));
    // Search works read-only (its tokenizer lives in TEMP tables) and honours the source filter.
    let hits = reader.search(&SearchQuery { text: "deck".into(), sources: vec![Source::Mic], from: None, to: None, limit: None })?;
    assert_eq!(hits.iter().map(|h| h.event_id).collect::<Vec<_>>(), vec![me.id]);
    // Newest-first search, and an id lookup that respects the filter.
    let by_time = reader.search_by_time(&SearchQuery { text: "deck".into(), sources: vec![], from: None, to: None, limit: None })?;
    assert_eq!(by_time.iter().map(|h| h.event_id).collect::<Vec<_>>(), vec![remote.id, me.id]);
    assert!(by_time.iter().all(|h| h.rank == 0.0));
    assert!(reader.get_event_matching(remote.id, None, &[Source::Mic])?.is_none());
    assert!(reader.get_event_matching(me.id, Some(1_001), &[])?.is_none());
    assert_eq!(reader.get_event_matching(me.id, Some(1_000), &[Source::Mic])?.map(|e| e.id), Some(me.id));
    // The app's later writes are visible.
    insert(&store, &session, 3_000, None)?;
    assert_eq!(reader.event_summary(None, &[])?.0, 3);
    // Nothing can be written through it.
    assert!(reader.save_settings(&Settings::default()).is_err());
    assert!(reader.start_session(4_000).is_err());
    Ok(())
}

#[test]
fn read_only_store_needs_an_existing_current_history() -> Result<()> {
    let empty = tempfile::tempdir()?;
    assert!(Store::open_read_only(empty.path()).is_err());
    assert!(!empty.path().join("tuldmi.db").exists(), "must not create a database");
    let (directory, store) = setup()?;
    store.connection.lock().pragma_update(None, "user_version", LATEST_SCHEMA + 1)?;
    assert!(Store::open_read_only(directory.path()).is_err());
    store.connection.lock().pragma_update(None, "user_version", LATEST_SCHEMA - 1)?;
    assert!(Store::open_read_only(directory.path()).is_err());
    Ok(())
}

#[test]
fn settings_without_mcp_load_with_access_off() -> Result<()> {
    let (_directory, store) = setup()?;
    store.connection.lock().execute(
        "INSERT INTO settings (key, value) VALUES ('settings', '{\"onboardingComplete\": true}')",
        [],
    )?;
    let settings = store.load_settings()?;
    assert!(settings.onboarding_complete);
    assert_eq!(settings.mcp, McpSettings::default());
    assert!(!settings.mcp.enabled && !settings.mcp.include_remote && !settings.mcp.allow_audio);
    Ok(())
}

#[test]
fn time_ordered_search_ignores_excluded_transcripts() -> Result<()> {
    // bm25 ranks with statistics from every row, so hidden rows can reorder visible ones
    // (MCP review). Ordered by time, the visible result is the same whatever is hidden.
    let visible = |hidden: &str| -> Result<Vec<i64>> {
        let (_directory, store) = setup()?;
        let session = store.start_session(0)?;
        let a = insert(&store, &session, 1_000, None)?;
        let b = insert(&store, &session, 2_000, None)?;
        store.save_transcript(a.id, &[NewSegment { start_ms: 0, end_ms: 1, text: "alpha alpha beta".into(), confidence: None , speaker_id: None}], None, "m")?;
        store.save_transcript(b.id, &[NewSegment { start_ms: 0, end_ms: 1, text: "alpha beta beta".into(), confidence: None , speaker_id: None}], None, "m")?;
        for at in [3_000, 4_000, 5_000] {
            let event = store.insert_event(&NewEvent { session_id: session.id, source: Source::System, started_at: at, ended_at: at + 1, audio: None })?;
            store.save_transcript(event.id, &[NewSegment { start_ms: 0, end_ms: 1, text: hidden.into(), confidence: None , speaker_id: None}], None, "m")?;
        }
        let query = SearchQuery { text: "alpha beta".into(), sources: vec![Source::Mic], from: None, to: None, limit: Some(1) };
        // Compare by time: ids differ between the two databases.
        Ok(store.search_by_time(&query)?.into_iter().map(|h| h.at).collect())
    };
    assert_eq!(visible("alpha alpha alpha alpha beta")?, vec![2_000], "the newest visible match");
    assert_eq!(visible("alpha alpha alpha alpha beta")?, visible("beta beta beta beta alpha")?);
    Ok(())
}

// ---- remote speakers (docs/design/speakers.md) ------------------------------------------------

fn noon() -> i64 {
    crate::speakers::tracker::local_day_start(chrono::Local::now().timestamp_millis()) + 12 * 3_600_000
}

fn event_at(store: &Store, session: &Session, source: Source, start: i64, end: i64) -> Result<SpeechEvent> {
    store.insert_event(&NewEvent { session_id: session.id, source, started_at: start, ended_at: end, audio: None })
}

fn segment(text: &str, speaker: Option<Uuid>) -> NewSegment {
    NewSegment { start_ms: 0, end_ms: 50, text: text.into(), confidence: None, speaker_id: speaker }
}

#[test]
fn conversation_bounds_follow_long_events_that_bridge_gaps() -> Result<()> {
    let (_dir, store) = setup()?;
    let session = store.start_session(0)?;
    let t0 = noon();
    // A spans five minutes; B sits inside it; C starts just after A ends. One conversation.
    event_at(&store, &session, Source::System, t0, t0 + 300_000)?;
    event_at(&store, &session, Source::Mic, t0 + 1_000, t0 + 2_000)?;
    event_at(&store, &session, Source::System, t0 + 300_001, t0 + 310_000)?;
    assert_eq!(store.conversation_bounds(t0 + 300_001)?, (t0, t0 + 300_001));
    // From inside, the whole conversation counts, later events included (a retry of B).
    assert_eq!(store.conversation_bounds(t0 + 1_000)?, (t0, t0 + 300_001));
    // Exactly the gap after the latest end starts a new conversation (the timeline's rule).
    let gap = crate::speakers::tracker::CONVERSATION_GAP_MS;
    event_at(&store, &session, Source::System, t0 + 310_000 + gap, t0 + 320_000 + gap)?;
    assert_eq!(store.conversation_bounds(t0 + 310_000 + gap)?, (t0 + 310_000 + gap, t0 + 310_000 + gap));
    assert_eq!(store.conversation_bounds(t0 + 300_001)?, (t0, t0 + 300_001), "the next conversation isn't included");
    Ok(())
}

#[test]
fn speaker_numbers_stay_within_their_conversation_and_are_never_reused() -> Result<()> {
    let (_dir, store) = setup()?;
    let session = store.start_session(0)?;
    let t0 = noon();
    let morning = event_at(&store, &session, Source::System, t0 - 3_600_000, t0 - 3_590_000)?;
    let afternoon = event_at(&store, &session, Source::System, t0, t0 + 10_000)?;
    let two = store.create_person_speaker("Speaker 2", 2, t0 - 3_600_000)?;
    let four = store.create_person_speaker("Speaker 4", 4, t0)?;
    store.save_transcript_with_speakers(afternoon.id, &[segment("a", Some(four.id))], None, "m", SpeakersState::Done)?;
    store.save_transcript_with_speakers(morning.id, &[segment("b", Some(two.id))], None, "m", SpeakersState::Done)?;
    // The morning conversation only counts its own speakers, not the afternoon's.
    assert_eq!(store.max_speaker_ordinal(t0 - 3_600_000, t0 - 3_590_000)?, 2);
    // A renamed speaker keeps its number; "Speaker 1" being gone doesn't make 2 reusable.
    store.rename_speaker(two.id, "Dana")?;
    assert_eq!(store.max_speaker_ordinal(t0 - 3_600_000, t0 - 3_590_000)?, 2);
    assert_eq!(store.max_speaker_ordinal(t0, t0 + 10_000)?, 4);
    // Deleting the event that showed Speaker 4 doesn't free the number.
    store.delete_event(afternoon.id)?;
    assert_eq!(store.max_speaker_ordinal(t0, t0 + 10_000)?, 4);
    Ok(())
}

#[test]
fn a_backfill_save_leaves_events_separated_meanwhile_alone() -> Result<()> {
    let (_dir, store) = setup()?;
    let session = store.start_session(0)?;
    let t0 = noon();
    let open = event_at(&store, &session, Source::System, t0, t0 + 1_000)?;
    let taken = event_at(&store, &session, Source::System, t0 + 2_000, t0 + 3_000)?;
    let (_, open_ids) = store.save_transcript_with_speakers(open.id, &[segment("x", None)], None, "m", SpeakersState::Done)
?;
    // `open` stays unseparated for the test: reset its state the way the backfill finds it.
    store.connection.lock().execute("UPDATE audio_events SET speakers_state = NULL WHERE id = ?1", [open.id.to_string()])?;
    let live = store.create_person_speaker("Speaker 1", 1, t0 + 2_000)?;
    let (_, taken_ids) = store.save_transcript_with_speakers(taken.id, &[segment("y", Some(live.id))], None, "m", SpeakersState::Done)?;

    let new = Uuid::now_v7();
    let unused = Uuid::now_v7();
    let touched = store.save_backfill(
        &[(new, "Speaker 1".into(), 1, t0), (unused, "Speaker 2".into(), 2, t0)],
        &[(open_ids[0], new), (taken_ids[0], new)],
        &[(open.id, SpeakersState::Done), (taken.id, SpeakersState::Done)],
    )?;
    assert_eq!(touched, vec![open.id]);
    let open = store.get_event(open.id)?.unwrap();
    assert_eq!(open.segments[0].speaker.as_ref().map(|s| s.id), Some(new));
    // The live-separated event keeps its own speaker.
    let taken = store.get_event(taken.id)?.unwrap();
    assert_eq!(taken.segments[0].speaker.as_ref().map(|s| s.id), Some(live.id));
    // A speaker nothing shows isn't kept.
    let kept: i64 = store.connection.lock().query_row("SELECT COUNT(*) FROM speakers WHERE id = ?1", [unused.to_string()], |r| r.get(0))?;
    assert_eq!(kept, 0);
    Ok(())
}

#[test]
fn orphaned_speakers_lose_their_name_but_keep_their_number() -> Result<()> {
    let (_dir, store) = setup()?;
    let session = store.start_session(0)?;
    let t0 = noon();
    let a = event_at(&store, &session, Source::System, t0, t0 + 1_000)?;
    let b = event_at(&store, &session, Source::System, t0 + 2_000, t0 + 3_000)?;
    // Backfilled in A+B: Speaker 2 first shown in A, still shown in B.
    let two = store.create_person_speaker("Speaker 2", 2, t0)?;
    store.rename_speaker(two.id, "Dana")?;
    store.save_transcript_with_speakers(a.id, &[segment("a", Some(two.id))], None, "m", SpeakersState::Done)?;
    store.save_transcript_with_speakers(b.id, &[segment("b", Some(two.id))], None, "m", SpeakersState::Done)?;
    store.delete_event(a.id)?;
    // A is gone, so the conversation now starts at B, after Speaker 2's first-shown time: it
    // still counts through B's segment.
    assert_eq!(store.conversation_bounds(t0 + 2_000)?, (t0 + 2_000, t0 + 2_000));
    assert_eq!(store.max_speaker_ordinal(t0 + 2_000, t0 + 2_000)?, 2);
    // Once nothing shows Dana, the typed name goes; the number stays reserved.
    store.delete_event(b.id)?;
    assert_eq!(store.forget_orphan_speaker_names(i64::MAX)?, 1);
    let label: String = store.connection.lock().query_row("SELECT label FROM speakers WHERE id = ?1", [two.id.to_string()], |r| r.get(0))?;
    assert_eq!(label, "Speaker 2");
    assert_eq!(store.max_speaker_ordinal(t0, t0 + 3_000)?, 2);
    Ok(())
}

// ---- music rejection ----------------------------------------------------------------------

#[test]
fn music_is_kept_like_quiet_audio_and_can_be_transcribed_anyway() -> Result<()> {
    let (directory, store) = setup()?;
    let session = store.start_session(0)?;
    let path = directory.path().join("audio").join("song.ogg");
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&path, b"OggS")?;
    let event = insert(&store, &session, 1_000, Some(audio(path.clone())))?;
    let job = store.next_job()?.unwrap();
    assert!(!job.transcribe_anyway);
    let saved = store.save_music(event.id, "m")?;
    assert_eq!(saved.status, EventStatus::Empty);
    assert_eq!(saved.error.as_deref(), Some(MUSIC_NOTE));
    assert!(saved.segments.is_empty());
    // Delete-after-transcription: music, never transcribed, gets the quiet grace period.
    assert!(store.expire_audio_events_before(i64::MAX, 0)?.is_empty());
    assert!(store.get_event(event.id)?.unwrap().audio.is_some());
    // "Transcribe anyway": requeued, and the next job skips the music check.
    assert!(store.transcribe_anyway(event.id)?);
    let again = store.get_event(event.id)?.unwrap();
    assert_eq!((again.status, again.error), (EventStatus::Queued, None));
    let job = store.next_job()?.unwrap();
    assert!(job.transcribe_anyway);
    // Only music can be transcribed anyway.
    assert!(!store.transcribe_anyway(event.id)?, "it's transcribing now, not music");
    Ok(())
}

#[test]
fn a_deleted_conversation_start_never_frees_its_speaker_numbers() -> Result<()> {
    let (_dir, store) = setup()?;
    let session = store.start_session(0)?;
    let t0 = noon();
    // Speaker 1, then Speaker 2, then Speaker 1 again; the prefix with every Speaker 2 is deleted.
    let a = event_at(&store, &session, Source::System, t0, t0 + 1_000)?;
    let b = event_at(&store, &session, Source::System, t0 + 2_000, t0 + 3_000)?;
    let c = event_at(&store, &session, Source::System, t0 + 4_000, t0 + 5_000)?;
    let one = store.create_person_speaker("Speaker 1", 1, t0)?;
    let two = store.create_person_speaker("Speaker 2", 2, t0 + 2_000)?;
    store.save_transcript_with_speakers(a.id, &[segment("a", Some(one.id))], None, "m", SpeakersState::Done)?;
    store.save_transcript_with_speakers(b.id, &[segment("b", Some(two.id))], None, "m", SpeakersState::Done)?;
    store.save_transcript_with_speakers(c.id, &[segment("c", Some(one.id))], None, "m", SpeakersState::Done)?;
    store.delete_event(a.id)?;
    store.delete_event(b.id)?;
    let (first, last) = store.conversation_bounds(t0 + 4_000)?;
    assert_eq!(first, t0 + 4_000);
    assert_eq!(store.conversation_max_ordinal(first, last)?, 2, "Speaker 2 stays reserved");
    // An earlier conversation that still exists keeps its own numbers out.
    let morning = event_at(&store, &session, Source::System, t0 - 3_600_000, t0 - 3_590_000)?;
    let five = store.create_person_speaker("Speaker 5", 5, t0 - 3_600_000)?;
    store.save_transcript_with_speakers(morning.id, &[segment("m", Some(five.id))], None, "m", SpeakersState::Done)?;
    assert_eq!(store.conversation_max_ordinal(first, last)?, 2);
    Ok(())
}

#[test]
fn music_judged_late_still_gets_its_grace() -> Result<()> {
    let (directory, store) = setup()?;
    let session = store.start_session(0)?;
    let path = directory.path().join("audio").join("old-song.ogg");
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&path, b"OggS")?;
    // Recorded long ago (waited in a backlog), judged music just now.
    let event = insert(&store, &session, 1_000, Some(audio(path)))?;
    store.next_job()?;
    store.save_music(event.id, "m")?;
    // Delete-after-transcription: quiet cutoff is "a day ago", everything else expires.
    let day_ago = now_ms() - QUIET_AUDIO_GRACE_MS;
    assert!(store.expire_audio_events_before(i64::MAX, day_ago)?.is_empty(), "judged moments ago: kept");
    // Age-based retention still goes by the recording.
    assert_eq!(store.expire_audio_events_before(2_000, 2_000)?.len(), 1);
    Ok(())
}

#[test]
fn encrypted_history_and_audio_fail_closed() -> Result<()> {
    let (dir, store) = setup()?;
    let root = dir.path();
    let session = store.start_session(0)?;
    let path = root.join("audio/one.ogg");
    std::fs::create_dir(path.parent().unwrap())?;
    let mut clip = Vec::new();
    crate::encode::encode_ogg_opus(&mut clip, &[0.25; 1600])?;
    store.write_audio(&path, clip.clone())?;
    let event = insert(&store, &session, 1000, Some(audio(path.clone())))?;
    let text = "privatecanaryphrase8675309";
    store.save_transcript(event.id, &[NewSegment { start_ms: 0, end_ms: 100,
        text: text.into(), confidence: None, speaker_id: None }], Some("en"), "tiny")?;
    let reader = Store::open_read_only(root)?;
    assert_eq!(reader.playback_audio(event.id)?, clip);
    assert!(reader.write_audio(&path.with_file_name("new.ogg"), clip.clone()).is_err());
    assert_eq!(store.decode_audio(&path)?.len(), 1600);
    assert!(!std::fs::read(root.join("tuldmi.db"))?.starts_with(b"SQLite format 3"));
    for name in ["tuldmi.db", "tuldmi.db-wal", "tuldmi.db-shm", "tuldmi.key"] {
        let bytes = std::fs::read(root.join(name))?;
        assert!(!bytes.windows(text.len()).any(|w| w == text.as_bytes()));
    }
    let mut sealed = std::fs::read(&path)?;
    assert!(!sealed.windows(8).any(|w| w == b"OpusHead"));
    let other = path.with_file_name("two.ogg");
    std::fs::copy(&path, &other)?;
    assert!(store.decode_audio(&other).is_err());
    *sealed.last_mut().unwrap() ^= 1;
    std::fs::write(&path, sealed)?;
    assert!(reader.playback_audio(event.id).is_err());
    std::fs::write(&path, clip)?;
    assert!(reader.playback_audio(event.id).is_err());
    drop(reader);
    drop(store);

    let key = root.join("tuldmi.key");
    let original = std::fs::read(&key)?;
    std::fs::remove_file(&key)?;
    assert!(Store::open(root).is_err());
    assert!(Store::open_read_only(root).is_err());
    assert!(!key.exists() && !root.join("tuldmi.key.pending").exists());
    std::fs::write(&key, device::provision()?)?;
    assert!(Store::open(root).is_err());
    std::fs::write(&key, original)?;
    let reopened = Store::open(root)?;
    assert_eq!(reopened.get_event(event.id)?.unwrap().segments[0].text, text);
    drop(reopened);
    std::fs::rename(root.join("tuldmi.db"), root.join("original.db"))?;
    assert!(Store::open(root).is_err());
    assert!(!root.join("tuldmi.db").exists());
    Ok(())
}

#[test]
fn migrate_plaintext_wal_search_and_resume_partial_audio() -> Result<()> {
    let source = tempfile::tempdir()?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut ogg = Vec::new();
    crate::encode::encode_ogg_opus(&mut ogg, &[0.25; 16_000])?;
    let old = Connection::open(source.path().join("tuldmi.db"))?;
    old.execute_batch(include_str!("migrations/0001_initial.sql"))?;
    old.execute_batch("PRAGMA user_version=1; PRAGMA journal_mode=WAL;
        INSERT INTO sessions VALUES('s',0,1000);
        INSERT INTO speakers(id,label,kind,created_at) VALUES('p','Me','self',0);")?;
    old.execute(
        "INSERT INTO audio_assets(id,rel_path,sample_rate,duration_ms,bytes,peaks,created_at)
         VALUES('aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa','audio/clip.ogg',16000,1000,?1,x'1234',0)",
        [ogg.len() as i64],
    )?;
    old.execute_batch("
        INSERT INTO audio_events(id,session_id,source,started_at,ended_at,status,asset_id,created_at)
            VALUES('bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb','s','mic',0,1000,'done','aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa',0);
        INSERT INTO transcript_segments(id,event_id,start_ms,end_ms,text)
            VALUES('cccccccc-cccc-4ccc-8ccc-cccccccccccc','bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb',0,1000,'legacycanaryphrase');")?;
    // Simulate a process that died before SQLite could checkpoint its WAL.
    for name in ["tuldmi.db", "tuldmi.db-wal"] {
        std::fs::copy(source.path().join(name), root.join(name))?;
    }
    drop(old);
    std::fs::create_dir(root.join("audio"))?;
    let clip = root.join("audio/clip.ogg");
    let partial = root.join("audio/old.ogg.part");
    std::fs::write(&clip, &ogg)?;
    assert!(Store::open_read_only(root).is_err());
    assert!(!root.join("tuldmi.key").exists());
    // Simulate interruption after one atomic clip replacement.
    let handle = device::provision()?;
    std::fs::write(root.join("tuldmi.key.pending"), &handle)?;
    let key = device::load(&handle)?;
    let audio = vault::AudioKey::new(&key[32..])?;
    audio.write(root, &partial, b"OggS abandoned".to_vec())?;
    let before = std::fs::read(&partial)?;
    let mut broken = before.clone();
    *broken.last_mut().unwrap() ^= 1;
    std::fs::write(&partial, broken)?;
    assert!(Store::open(root).is_err());
    assert!(std::fs::read(root.join("tuldmi.db"))?.starts_with(b"SQLite format 3"));
    assert_eq!(std::fs::read(root.join("tuldmi.key.pending"))?, handle);
    std::fs::write(&partial, &before)?;
    let store = Store::open(root)?;
    assert_eq!(store.schema_version()?, LATEST_SCHEMA);
    assert!(!root.join("tuldmi.key.pending").exists());
    assert_eq!(std::fs::read(partial)?, before);
    assert!(!std::fs::read(clip)?.starts_with(b"OggS"));
    let id = Uuid::parse_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").unwrap();
    assert_eq!(store.playback_audio(id)?, ogg);
    let hits = store.search(&SearchQuery { text: "legacycanaryphrase".into(),
        sources: vec![], from: None, to: None, limit: None })?;
    assert_eq!(hits.len(), 1);
    drop(store);
    let bytes = std::fs::read(root.join("tuldmi.db"))?;
    assert!(!bytes.windows(b"legacycanaryphrase".len()).any(|w| w == b"legacycanaryphrase"));
    assert_eq!(Store::open(root)?.playback_audio(id)?, ogg);
    Ok(())
}

#[test]
fn interrupted_filename_finalization_is_recovered() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let session = store.start_session(100)?;
    let old = dir.path().join("audio/old.ogg");
    std::fs::create_dir_all(dir.path().join("audio"))?;
    std::fs::write(&old, b"OggS")?;
    let event = store.insert_event(&NewEvent {
        session_id: session.id,
        source: Source::Mic,
        started_at: 100,
        ended_at: 200,
        audio: Some(NewAudio {
            path: old.clone(),
            sample_rate: 16000,
            duration_ms: 100,
            bytes: 4,
            peaks: vec![],
        }),
    })?;
    let final_path = old.with_file_name(format!("{}.ogg", event.id));
    std::fs::rename(&old, &final_path)?;
    repair_legacy_names(&store.connection.lock(), dir.path())?;
    assert!(
        store
            .get_event(event.id)?
            .and_then(|e| e.audio)
            .is_some_and(|a| std::path::Path::new(&a.path) == final_path)
    );
    assert!(store.orphan_audio_files()?.is_empty());
    Ok(())
}

#[test]
fn interrupted_legacy_first_launch_only_upgrades_an_empty_schema() -> Result<()> {
    for state in ["empty", "unknown table", "surviving clip"] {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let path = root.join("tuldmi.db");
        let legacy = Connection::open(&path)?;
        legacy.pragma_update(None, "journal_mode", "WAL")?;
        if state == "unknown table" {
            legacy.execute_batch("CREATE TABLE unknown_data(value TEXT)")?;
        }
        if state == "surviving clip" {
            std::fs::create_dir(root.join("audio"))?;
            std::fs::write(root.join("audio/old.ogg"), b"OggS")?;
        }
        drop(legacy);
        assert!(std::fs::read(&path)?.starts_with(b"SQLite format 3"));
        if state == "empty" {
            assert_eq!(Store::open(root)?.schema_version()?, LATEST_SCHEMA);
            assert!(!std::fs::read(&path)?.starts_with(b"SQLite format 3"));
            assert_eq!(Store::open_read_only(root)?.schema_version()?, LATEST_SCHEMA);
        } else {
            assert!(Store::open(root).is_err());
            assert!(std::fs::read(&path)?.starts_with(b"SQLite format 3"));
            assert!(!root.join("tuldmi.key").exists());
        }
    }
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod native_acceptance {
    use super::*;
    use std::fs;

    // Use a fresh real OS key and remove only its random test item. DPAPI stores
    // the protected blob in the temporary profile and has no item to clean up.
    struct TestKey {
        handle: Vec<u8>,
        #[cfg(not(windows))]
        entry: keyring::Entry,
    }

    impl TestKey {
        fn provision(root: &Path) -> Result<Self> {
            let handle = device::provision()?;
            #[cfg(not(windows))]
            let entry = {
                let account = Uuid::from_slice(&handle).expect("test key account ID");
                keyring::Entry::new("com.spillerstech.tuldmi.history.v1", &account.to_string())
                    .map_err(|_| device::unavailable())?
            };
            let key = Self {
                handle,
                #[cfg(not(windows))]
                entry,
            };
            fs::write(root.join("tuldmi.key.pending"), &key.handle)?;
            Ok(key)
        }
    }

    #[cfg(not(windows))]
    impl Drop for TestKey {
        fn drop(&mut self) {
            let _ = self.entry.delete_credential();
        }
    }

    fn clip(sample: f32) -> Result<Vec<u8>> {
        let mut ogg = Vec::new();
        crate::encode::encode_ogg_opus(&mut ogg, &[sample; 1600])?;
        Ok(ogg)
    }

    fn assert_search(store: &Store, text: &str, id: Uuid) -> Result<()> {
        let hits = store.search(&SearchQuery {
            text: text.into(),
            sources: vec![],
            from: None,
            to: None,
            limit: None,
        })?;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].event_id, id);
        Ok(())
    }

    #[test]
    fn pending_key_cannot_initialize_missing_or_empty_database_with_surviving_audio() -> Result<()> {
        use std::fmt::Write;

        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let key = TestKey::provision(root)?;
        let db_path = root.join("tuldmi.db");
        let pending_path = root.join("tuldmi.key.pending");
        let clip_path = root.join("audio/kept.ogg");
        fs::create_dir(root.join("audio"))?;
        let material = device::load(&key.handle)?;
        vault::AudioKey::new(&material[32..])?.write(root, &clip_path, clip(0.25)?)?;
        let sealed = fs::read(&clip_path)?;

        let blank = root.join("blank.db");
        let mut sql_key = zeroize::Zeroizing::new(String::from("x'"));
        for byte in &material[..32] {
            write!(&mut *sql_key, "{byte:02x}").unwrap();
        }
        sql_key.push('\'');
        let connection = Connection::open(&blank)?;
        connection.pragma_update(None, "key", sql_key.as_str())?;
        connection.execute_batch("PRAGMA user_version=1; PRAGMA user_version=0;")?;
        drop(connection);
        let blank = fs::read(blank)?;
        assert!(!blank.is_empty() && !blank.starts_with(b"SQLite format 3\0"));

        for before in [None, Some(Vec::new()), Some(blank)] {
            if let Some(bytes) = &before {
                fs::write(&db_path, bytes)?;
            }
            assert!(Store::open(root).is_err(), "preserve clips without an initialized database");
            assert!(Store::open_read_only(root).is_err());
            assert_eq!(fs::read(&clip_path)?, sealed);
            assert_eq!(fs::read(&pending_path)?, key.handle);
            assert!(!root.join("tuldmi.key").exists());
            if let Some(bytes) = before {
                assert_eq!(fs::read(&db_path)?, bytes);
            } else {
                assert!(!db_path.exists());
            }
        }
        Ok(())
    }

    #[test]
    fn pending_key_only_initializes_empty_database_without_recovery_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let key = TestKey::provision(root)?;
        let db_path = root.join("tuldmi.db");
        fs::File::create(&db_path)?;

        for name in ["tuldmi.db-wal", "tuldmi.db-journal"] {
            let path = root.join(name);
            let bytes = b"fixture journal data";
            fs::write(&path, bytes)?;
            assert!(Store::open(root).is_err());
            assert_eq!(fs::read(&path)?, bytes);
            assert_eq!(db_path.metadata()?.len(), 0);
            assert_eq!(fs::read(root.join("tuldmi.key.pending"))?, key.handle);
            assert!(!root.join("tuldmi.key").exists());
            fs::remove_file(path)?;
        }

        let store = Store::open(root)?;
        assert_eq!(store.schema_version()?, LATEST_SCHEMA);
        assert_eq!(fs::read(root.join("tuldmi.key"))?, key.handle);
        assert!(!root.join("tuldmi.key.pending").exists());
        Ok(())
    }

    #[test]
    fn interrupted_migration_refuses_damaged_live_clip_then_recovers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let db_path = root.join("tuldmi.db");
        let pending_path = root.join("tuldmi.key.pending");
        let legacy = Connection::open(&db_path)?;
        legacy.execute_batch(include_str!("migrations/0001_initial.sql"))?;
        legacy.pragma_update(None, "user_version", 1)?;
        let session = Uuid::new_v4().to_string();
        legacy.execute("INSERT INTO sessions VALUES (?1, 0, 1000)", [&session])?;

        let done = Uuid::new_v4();
        let done_path = root.join("audio/already-converted.ogg");
        let queued = Uuid::new_v4();
        let queued_path = root.join("audio/not-yet-converted.ogg");
        let done_ogg = clip(0.25)?;
        let queued_ogg = clip(-0.25)?;
        for (id, at, relative, status, job, length) in [
            (done, 0, "audio/already-converted.ogg", "done", "done", done_ogg.len()),
            (queued, 100, "audio/not-yet-converted.ogg", "queued", "queued", queued_ogg.len()),
        ] {
            let asset = Uuid::new_v4().to_string();
            let id = id.to_string();
            legacy.execute(
                "INSERT INTO audio_assets(id, rel_path, sample_rate, duration_ms, bytes, peaks, created_at)
                 VALUES (?1, ?2, 16000, 100, ?3, x'0102', ?4)",
                params![asset, relative, length as i64, at],
            )?;
            legacy.execute(
                "INSERT INTO audio_events(id, session_id, source, started_at, ended_at, status, asset_id, created_at)
                 VALUES (?1, ?2, 'mic', ?3, ?3 + 100, ?4, ?5, ?3)",
                params![id, session, at, status, asset],
            )?;
            legacy.execute(
                "INSERT INTO transcription_jobs(event_id, state, enqueued_at, updated_at)
                 VALUES (?1, ?2, ?3, ?3)",
                params![id, job, at],
            )?;
        }
        let marker = "migrationacceptancecanary";
        legacy.execute(
            "INSERT INTO transcript_segments(id, event_id, start_ms, end_ms, text)
             VALUES (?1, ?2, 0, 100, ?3)",
            params![Uuid::new_v4().to_string(), done.to_string(), marker],
        )?;
        drop(legacy);

        let key = TestKey::provision(root)?;
        let material = device::load(&key.handle)?;
        let audio_key = vault::AudioKey::new(&material[32..])?;
        fs::create_dir(root.join("audio"))?;
        audio_key.write(root, &done_path, done_ogg.clone())?;
        fs::write(&queued_path, &queued_ogg)?;
        let intact = fs::read(&done_path)?;
        let mut damaged_header = intact.clone();
        damaged_header[0] ^= 1;
        let mut damaged_tag = intact.clone();
        *damaged_tag.last_mut().unwrap() ^= 1;
        let mut damaged_ogg = done_ogg.clone();
        *damaged_ogg.last_mut().unwrap() ^= 1;
        fs::remove_file(&done_path)?;
        audio_key.write(root, &done_path, damaged_ogg.clone())?;
        let sealed_damaged_ogg = fs::read(&done_path)?;

        for damaged in [
            damaged_header,
            damaged_tag,
            intact[..intact.len() - 1].to_vec(),
            done_ogg[..done_ogg.len() - 1].to_vec(),
            Vec::new(),
            damaged_ogg,
            sealed_damaged_ogg,
        ] {
            fs::write(&done_path, &damaged)?;
            assert!(Store::open(root).is_err(), "live clip authentication must block migration");
            assert!(Store::open_read_only(root).is_err());
            assert!(fs::read(&db_path)?.starts_with(b"SQLite format 3\0"));
            assert!(!root.join("tuldmi.key").exists());
            assert_eq!(fs::read(&pending_path)?, key.handle);
            assert_eq!(fs::read(&done_path)?, damaged);
        }

        fs::remove_file(&done_path)?;
        assert!(Store::open(root).is_err(), "a missing live clip must block migration");
        assert!(fs::read(&db_path)?.starts_with(b"SQLite format 3\0"));
        assert_eq!(fs::read(&pending_path)?, key.handle);

        fs::write(&done_path, &intact)?;
        let store = Store::open(root)?;
        assert_eq!(store.schema_version()?, LATEST_SCHEMA);
        assert!(!fs::read(&db_path)?.starts_with(b"SQLite format 3\0"));
        assert!(!pending_path.exists());
        assert_eq!(fs::read(root.join("tuldmi.key"))?, key.handle);
        assert_eq!(fs::read(&done_path)?, intact, "keep the already sealed clip");
        assert_eq!(store.playback_audio(done)?, done_ogg);
        assert_eq!(store.playback_audio(queued)?, queued_ogg);
        assert_search(&store, marker, done)?;
        for (id, path) in [(done, &done_path), (queued, &queued_path)] {
            let asset = store.get_event(id)?.unwrap().audio.unwrap();
            assert_eq!(asset.bytes as u64, path.metadata()?.len(), "count sealing overhead once");
        }
        let (count, queue) = store.queue_status()?;
        assert_eq!(count, 1);
        assert_eq!(queue.oldest_event_id, Some(queued));
        drop(store);

        // Resume after replacing the database, but before promoting the key.
        let key_path = root.join("tuldmi.key");
        fs::rename(&key_path, &pending_path)?;
        fs::write(&done_path, &intact[..intact.len() - 1])?;
        assert!(Store::open(root).is_err());
        assert!(!key_path.exists());
        assert_eq!(fs::read(&pending_path)?, key.handle);
        fs::write(&done_path, &intact)?;

        let orphan = root.join("audio/abandoned.ogg.part");
        fs::write(&orphan, b"OggS incomplete")?;
        let reopened = Store::open(root)?;
        assert_eq!(reopened.playback_audio(done)?, done_ogg);
        assert_eq!(audio_key.read(root, &orphan)?, b"OggS incomplete");
        assert!(!fs::read(orphan)?.starts_with(b"OggS"));
        assert!(!pending_path.exists());
        Ok(())
    }

    #[test]
    fn unavailable_native_key_preserves_encrypted_history() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let key = TestKey::provision(root)?;
        let key_path = root.join("tuldmi.key");
        let db_path = root.join("tuldmi.db");
        let store = Store::open(root)?;
        let session = store.start_session(0)?;
        fs::create_dir(root.join("audio"))?;
        let queued_path = root.join("audio/queued.ogg");
        let expired_path = root.join("audio/expired.ogg");
        let ogg = clip(0.25)?;
        let mut queued_audio = audio(queued_path.clone());
        queued_audio.bytes = store.write_audio(&queued_path, ogg.clone())? as i64;
        let queued = insert(&store, &session, 100, Some(queued_audio))?;
        let mut expired_audio = audio(expired_path.clone());
        expired_audio.bytes = store.write_audio(&expired_path, clip(-0.25)?)? as i64;
        let expired = insert(&store, &session, 0, Some(expired_audio))?;
        let marker = "expiredtranscriptacceptancecanary";
        store.save_transcript(expired.id, &[NewSegment {
            start_ms: 0,
            end_ms: 100,
            text: marker.into(),
            confidence: None,
            speaker_id: None,
        }], Some("en"), "test")?;
        assert_eq!(store.expire_event_audio(expired.id)?, Some(expired_path.clone()));
        fs::remove_file(&expired_path)?;
        drop(store);
        let database_before = fs::read(&db_path)?;
        let recording_before = fs::read(&queued_path)?;

        #[cfg(not(windows))]
        let original_secret = {
            let secret = device::load(&key.handle)?;
            key.entry.delete_credential().map_err(|_| device::unavailable())?;
            secret
        };
        // Exercise native Windows unprotect failure with a disposable malformed
        // blob. Testing a different Windows account requires a separate login.
        #[cfg(windows)]
        fs::write(&key_path, vec![0; key.handle.len()])?;

        let unavailable_handle = fs::read(&key_path)?;
        assert!(device::load(&unavailable_handle).is_err());
        for result in [Store::open(root), Store::open_read_only(root)] {
            match result {
                Ok(_) => panic!("history opened without its original OS key"),
                Err(error) => assert!(error.to_string().contains("Cannot unlock local history")),
            }
        }
        assert_eq!(fs::read(&key_path)?, unavailable_handle);
        assert!(!root.join("tuldmi.key.pending").exists());
        assert_eq!(fs::read(&db_path)?, database_before);
        assert_eq!(fs::read(&queued_path)?, recording_before);
        assert!(!expired_path.exists());

        #[cfg(not(windows))]
        key.entry.set_secret(&original_secret).map_err(|_| device::unavailable())?;
        #[cfg(windows)]
        fs::write(&key_path, &key.handle)?;

        let reader = Store::open_read_only(root)?;
        assert_search(&reader, marker, expired.id)?;
        let expired = reader.get_event(expired.id)?.unwrap();
        assert_eq!(expired.status, EventStatus::Done);
        assert!(expired.audio_expired && expired.audio.is_none());
        assert!(reader.playback_audio(expired.id).is_err());
        assert_eq!(reader.get_event(queued.id)?.unwrap().status, EventStatus::Queued);
        assert_eq!(reader.playback_audio(queued.id)?, ogg);
        drop(reader);
        let store = Store::open(root)?;
        assert_eq!(store.next_job()?.unwrap().event_id, queued.id);
        assert!(store.next_job()?.is_none());
        Ok(())
    }
}

#[test]
fn deletion_during_token_refresh_cancels_final_upload_authorization() -> Result<()> {
    use crate::transcribe::remote::RemoteAuth;
    use crate::types::{RemoteAuthentication, RemoteTranscription};
    use std::sync::Arc;

    let config = RemoteTranscription {
        endpoint: "https://fixture.invalid/v1/audio/transcriptions".into(),
        issuer: "https://auth.invalid/".into(),
        client_id: "test".into(),
        model: "base.en".into(),
        library_device: Some("Laptop".into()),
        authentication: RemoteAuthentication::Authentik,
    };
    for case in ["clip", "audio", "all"] {
        let (directory, store) = setup()?;
        let store = Arc::new(store);
        let session = store.start_session(0)?;
        let event = insert(&store, &session, 1, Some(audio(directory.path().join("audio/x.ogg"))))?;
        let job = store.next_job()?.unwrap();
        let mut auth = RemoteAuth::for_queue(&store);
        auth.select_config(Some(&config));
        let revision = auth.revision();
        auth.authorize_dispatch(&config, revision, Some(&job))?;
        match case {
            "clip" => { store.delete_event(event.id)?; }
            "audio" => { store.expire_event_audio(event.id)?; }
            _ => { store.delete_all_history()?; }
        }
        assert!(auth.authorize_dispatch(&config, revision, Some(&job)).is_err());
    }
    Ok(())
}

#[test]
fn phone_visit_jobs_are_never_dispatched_to_remote_transcription() -> Result<()> {
    let (dir, store) = setup()?;
    let id = Uuid::new_v4();
    let clip = Uuid::now_v7();
    store.insert_phone_visit(id, 1, 101, false, &[(clip, NewEvent {
        session_id: id,
        source: Source::Mic,
        started_at: 1,
        ended_at: 101,
        audio: Some(audio(dir.path().join("audio/phone.ogg"))),
    }, None)])?;
    assert!(store.next_job_for_backend(true)?.is_none());
    let desktop = store.start_session(121)?;
    let event = insert(&store, &desktop, 121, Some(audio(dir.path().join("audio/desktop.ogg"))))?;
    let remote = store.next_job_for_backend(true)?.unwrap();
    assert_eq!(remote.event_id, event.id);
    assert!(store.upload_allowed(&remote)?);
    let local = store.next_job_for_backend(false)?.unwrap();
    assert_eq!(local.event_id, clip);
    assert!(!store.upload_allowed(&local)?);
    Ok(())
}
