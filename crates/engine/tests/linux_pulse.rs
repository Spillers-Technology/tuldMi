#![cfg(target_os = "linux")]

use crossbeam_channel::bounded;
use std::io::{Seek, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tuldmi_engine::capture::{AudioCaptureProvider, CaptureMsg, cpal_provider::CpalProvider};
use tuldmi_engine::types::{DeviceKind, Source};

struct Playback(Child);

impl Drop for Playback {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "requires an isolated PulseAudio server with a null sink and its remapped microphone"]
fn captures_virtual_microphone_and_sink_monitor() {
    check_capture(false);
}

#[test]
#[ignore = "requires explicit consent, a private session and a speaker near a physical mic"]
fn captures_physical_speaker_and_microphone() {
    assert_eq!(std::env::var("TULDMI_PULSE_CONSENT").as_deref(), Ok("yes"));
    check_capture(true);
}

// Compare two successive tones with the other frequency in each 10 ms
// buffer. Require repeated matches so a single click cannot pass the test.
fn amplitude(data: &[f32], channels: usize, frequency: f32) -> f32 {
    let (mut a, mut b) = (0.0, 0.0);
    for (i, frame) in data.chunks_exact(channels).enumerate() {
        let (sin, cos) = (std::f32::consts::TAU * frequency * i as f32 / 48_000.0).sin_cos();
        a += frame[0] * sin;
        b += frame[0] * cos;
    }
    2.0 * a.hypot(b) / (data.len() / channels) as f32
}

fn check_capture(physical: bool) {
    let sink = std::env::var("TULDMI_PULSE_TEST_SINK").expect("virtual output name");
    let mic = std::env::var("TULDMI_PULSE_TEST_MIC").expect("virtual microphone name");
    let provider = CpalProvider::new();
    let devices = provider.list_devices().unwrap();
    let sink_id = format!("pulse:sink:{sink}");
    let mic_id = format!("pulse:source:{mic}");
    assert!(
        devices
            .iter()
            .any(|d| d.id == sink_id && d.kind == DeviceKind::Output)
    );
    assert!(
        devices
            .iter()
            .any(|d| d.id == mic_id && d.kind == DeviceKind::Input && d.is_default)
    );
    assert!(
        !devices
            .iter()
            .any(|d| d.id == format!("pulse:source:{sink}.monitor"))
    );

    let (tx, rx) = bounded(512);
    assert!(
        provider
            .open(Source::Mic, Some(&sink_id), tx.clone())
            .is_err()
    );
    assert!(
        provider
            .open(Source::System, Some(&mic_id), tx.clone())
            .is_err()
    );
    let mut system = provider
        .open(Source::System, Some(&sink_id), tx.clone())
        .unwrap();
    let mut microphone = provider.open(Source::Mic, None, tx).unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut opened = [false; 2];
    while !opened.iter().all(|ready| *ready) {
        match rx.recv_deadline(deadline).expect("both streams opened") {
            CaptureMsg::Opened {
                source,
                device_id,
                sample_rate,
                channels,
                ..
            } => {
                assert_eq!(sample_rate, 48_000);
                let (index, expected_id, expected_channels) = match source {
                    Source::Mic => (0, &mic_id, 1),
                    Source::System => (1, &sink_id, 2),
                };
                assert_eq!(&device_id, expected_id);
                assert_eq!(channels, expected_channels);
                opened[index] = true;
            }
            CaptureMsg::Failed { source, error } => panic!("{source:?} capture failed: {error}"),
            CaptureMsg::Audio { .. } => {}
        }
    }

    let mut input = tempfile::tempfile().unwrap();
    let samples: Vec<_> = (0..48_000)
        .flat_map(|i| {
            let hz = if i < 24_000 { 700.0 } else { 1000.0 };
            let gain = if physical { 0.06 } else { 0.4 };
            (gain * (i as f32 * std::f32::consts::TAU * hz / 48_000.0).sin()).to_le_bytes()
        })
        .collect();
    input.write_all(&samples).unwrap();
    input.rewind().unwrap();
    let _playback = Playback(
        Command::new("pacat")
            .args([
                "--playback",
                "--raw",
                "--format=float32le",
                "--rate=48000",
                "--channels=1",
            ])
            .arg(format!("--device={sink}"))
            .stdin(Stdio::from(input))
            .spawn()
            .unwrap(),
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut hits = [[0_u8; 2]; 2];
    while hits.iter().any(|pair| pair[1] < 10) {
        match rx.recv_deadline(deadline).unwrap_or_else(|_| panic!("matching frames {hits:?}")) {
            CaptureMsg::Audio { source, data, .. } => {
                let index = usize::from(source == Source::System);
                let pair = &mut hits[index];
                let first = amplitude(&data, index + 1, 700.0);
                let second = amplitude(&data, index + 1, 1000.0);
                let min = if physical && index == 0 { 0.0001 } else { 0.01 };
                if first > min && first > second * 5.0 {
                    pair[0] = pair[0].saturating_add(1);
                } else if pair[0] >= 10 && second > min && second > first * 5.0 {
                    pair[1] = pair[1].saturating_add(1);
                }
            }
            CaptureMsg::Failed { source, error } => panic!("{source:?} capture failed: {error}"),
            _ => {}
        }
    }
    eprintln!("matching 10 ms frames [700 Hz, 1000 Hz] on [mic, monitor]: {hits:?}");
    let started = Instant::now();
    microphone.stop();
    system.stop();
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
#[ignore = "changes the default output on a disposable PulseAudio server"]
fn follows_virtual_default_and_detects_unplugged_pin() {
    assert_eq!(std::env::var("TULDMI_PULSE_DISPOSABLE").as_deref(), Ok("yes"));
    let original = std::env::var("TULDMI_PULSE_TEST_SINK").unwrap();
    let provider = CpalProvider::new();
    let pactl = |args: &[&str]| {
        let output = Command::new("pactl").args(args).output().unwrap();
        assert!(output.status.success(), "pactl {args:?} failed");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    assert_eq!(pactl(&["get-default-sink"]), original);
    let module = pactl(&["load-module", "module-null-sink", "sink_name=simTransient"]);
    let wait_default = |name: &str| {
        let expected = format!("pulse:sink:{name}");
        let deadline = Instant::now() + Duration::from_secs(6);
        while provider.default_device_id(Source::System).as_deref() != Some(&expected) {
            assert!(Instant::now() < deadline, "default never changed to {name}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    std::thread::sleep(Duration::from_secs(1));
    pactl(&["set-default-sink", "simTransient"]);
    wait_default("simTransient");
    let pin = "pulse:sink:simTransient";
    let (tx, rx) = bounded(512);
    let mut pinned = provider.open(Source::System, Some(pin), tx.clone()).unwrap();
    assert!(matches!(rx.recv_timeout(Duration::from_secs(6)),
        Ok(CaptureMsg::Opened { device_id, .. }) if device_id == pin));
    pactl(&["set-default-sink", &original]);
    wait_default(&original);
    pactl(&["unload-module", &module]);
    let deadline = Instant::now() + Duration::from_secs(7);
    loop {
        match rx.recv_deadline(deadline).expect("unplug must end pinned capture") {
            CaptureMsg::Failed { source: Source::System, .. } => break,
            CaptureMsg::Audio { .. } => {}
            _ => panic!("unexpected rerouting"),
        }
    }
    pinned.stop();
    let mut missing = provider.open(Source::System, Some(pin), tx).unwrap();
    assert!(matches!(rx.recv_timeout(Duration::from_secs(6)),
        Ok(CaptureMsg::Failed { source: Source::System, .. })));
    missing.stop();
}
