#![cfg(feature = "whisper")]

use std::{io::Cursor, path::Path};
use tuldmi_engine::{
    capture::visit::VisitStream,
    encode::{decode_ogg_opus, encode_ogg_opus},
    transcribe::{TranscriptionProvider, whisper::WhisperProvider},
};

fn capture() -> Vec<Vec<f32>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut stream =
        VisitStream::open(&root.join("../../src-tauri/resources/ggml-silero-v6.2.0.bin")).unwrap();
    assert!(stream.push(vec![0.; 32_000], false).is_empty());
    let samples = hound::WavReader::open(root.join("tests/fixtures/speech.wav"))
        .unwrap()
        .into_samples::<i16>()
        .map(|s| f32::from(s.unwrap()) / 32768.)
        .collect::<Vec<_>>();
    let mut clips = Vec::new();
    for block in samples.chunks(1597) {
        clips.extend(stream.push(block.to_vec(), false));
    }
    clips.extend(stream.push(Vec::new(), true));
    assert!(!clips.is_empty());
    assert!(clips[0].start_sample >= 16_000);
    assert!(
        clips
            .windows(2)
            .all(|w| w[0].start_sample < w[1].start_sample)
    );
    clips
        .into_iter()
        .map(|clip| {
            let mut encoded = Vec::new();
            encode_ogg_opus(&mut encoded, &clip.samples).unwrap();
            let decoded = decode_ogg_opus(Cursor::new(encoded)).unwrap();
            assert_eq!(decoded.len(), clip.samples.len());
            decoded
        })
        .collect()
}

#[test]
fn visit_keeps_speech_through_unaligned_reads_and_flush() {
    capture();
}

#[test]
#[ignore = "requires verified TULDMI_TEST_MODEL"]
fn offline_visit_recognizes_synthetic_details() {
    let path = std::env::var("TULDMI_TEST_MODEL").unwrap();
    let mut provider = WhisperProvider::load(Path::new(&path), "whisper-tiny.en").unwrap();
    let mut text = String::new();
    for audio in capture() {
        for line in provider.transcribe(&audio, Some("en")).unwrap().segments {
            text.push_str(&line.text.to_lowercase());
        }
    }
    assert!(text.contains("budget") && text.contains("thursday"));
}
