//! JNI is called from the capture thread and the independent durable-queue worker.
//! Each owns its model. Neither waits for the other or writes unencrypted audio.
use jni::{
    JNIEnv,
    objects::{JByteArray, JObject, JShortArray, JString},
    sys::{jboolean, jbyteArray, jshortArray, jstring},
};
use std::{cell::RefCell, io::Cursor, panic::AssertUnwindSafe, path::Path};
use tuldmi_engine::{
    capture::{dual_visit::DualVisitStream, visit::VisitStream},
    encode::{decode_ogg_opus, encode_ogg_opus},
    transcribe::{TranscriptionProvider, whisper::WhisperProvider},
};
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

thread_local! {
    static CAPTURE: RefCell<Option<VisitStream>> = const { RefCell::new(None) };
    static DUAL: RefCell<Option<DualVisitStream>> = const { RefCell::new(None) };
    static WHISPER: RefCell<Option<(String, WhisperProvider)>> = const { RefCell::new(None) };
}

fn pcm16(s: f32) -> i16 {
    (s * 32768.0).round() as i16
}

fn guarded<T: Default>(env: &mut JNIEnv, f: impl FnOnce(&mut JNIEnv) -> Result<T>) -> T {
    match std::panic::catch_unwind(AssertUnwindSafe(|| f(env))) {
        Ok(Ok(value)) => value,
        _ => {
            let _ = env.throw_new(
                "java/lang/IllegalStateException",
                "Local speech processing failed",
            );
            T::default()
        }
    }
}

fn samples(env: &JNIEnv, array: JShortArray) -> Result<Vec<f32>> {
    let mut buf = vec![0; env.get_array_length(&array)? as usize];
    env.get_short_array_region(array, 0, &mut buf)?;
    Ok(buf.into_iter().map(|s| f32::from(s) / 32768.0).collect())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_us_spillerstech_tuldmi_NativeSpeech_begin(
    mut env: JNIEnv,
    _: JObject,
    path: JString,
) {
    guarded(&mut env, |env| {
        let path: String = env.get_string(&path)?.into();
        CAPTURE.set(Some(VisitStream::open(Path::new(&path))?));
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_us_spillerstech_tuldmi_NativeSpeech_beginDual(
    mut env: JNIEnv, _: JObject, path: JString,
) {
    guarded(&mut env, |env| {
        let path: String = env.get_string(&path)?.into();
        DUAL.set(Some(DualVisitStream::open(Path::new(&path))?));
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_us_spillerstech_tuldmi_NativeSpeech_segmentDual(
    mut env: JNIEnv, _: JObject, left: JShortArray, right: JShortArray, flush: jboolean,
) -> jbyteArray {
    guarded(&mut env, |env| {
        let first = Zeroizing::new(samples(env, left)?);
        let second = Zeroizing::new(samples(env, right)?);
        if first.len() != second.len() { return Err("unaligned input lanes".into()); }
        let clips = DUAL.with_borrow_mut(|capture| {
            let result = capture.as_mut()?.push(&first, &second, flush != 0);
            if flush != 0 { *capture = None; }
            Some(result)
        }).ok_or("dual capture inactive")?;
        let mut bytes = Zeroizing::new(Vec::new());
        for clip in clips {
            if clip.rendered.samples.len() < 16 { continue; }
            bytes.extend_from_slice(&(clip.rendered.start_sample / 16).to_le_bytes());
            bytes.extend_from_slice(&(clip.rendered.samples.len() as u32 / 16).to_le_bytes());
            for samples in [&clip.rendered.samples[..], &clip.first[..], &clip.second[..]] {
                let mut opus = Zeroizing::new(Vec::new());
                encode_ogg_opus(&mut *opus, samples)?;
                bytes.extend_from_slice(&(u32::try_from(opus.len())?).to_le_bytes());
                bytes.extend_from_slice(&opus);
            }
        }
        Ok(env.byte_array_from_slice(&bytes)?.into_raw())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_us_spillerstech_tuldmi_NativeSpeech_segment(
    mut env: JNIEnv,
    _: JObject,
    input: JShortArray,
    flush: jboolean,
) -> jbyteArray {
    guarded(&mut env, |env| {
        let pcm = samples(env, input)?;
        let clips = CAPTURE
            .with_borrow_mut(|capture| {
                let out = capture.as_mut()?.push(pcm, flush != 0);
                if flush != 0 {
                    *capture = None;
                }
                Some(out)
            })
            .ok_or("capture inactive")?;
        // [offset in milliseconds: u64, sample count: u32, PCM16...], little endian.
        let mut bytes = Vec::new();
        for clip in clips {
            bytes.extend_from_slice(&(clip.start_sample / 16).to_le_bytes());
            bytes.extend_from_slice(&u32::try_from(clip.samples.len())?.to_le_bytes());
            for sample in clip.samples {
                bytes.extend_from_slice(&pcm16(sample).to_le_bytes());
            }
        }
        Ok(env.byte_array_from_slice(&bytes)?.into_raw())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_us_spillerstech_tuldmi_NativeSpeech_encode(
    mut env: JNIEnv,
    _: JObject,
    input: JShortArray,
) -> jbyteArray {
    guarded(&mut env, |env| {
        let mut bytes = Vec::new();
        encode_ogg_opus(&mut bytes, &samples(env, input)?)?;
        Ok(env.byte_array_from_slice(&bytes)?.into_raw())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_us_spillerstech_tuldmi_NativeSpeech_decode(
    mut env: JNIEnv,
    _: JObject,
    input: JByteArray,
) -> jshortArray {
    guarded(&mut env, |env| {
        let bytes = env.convert_byte_array(input)?;
        let pcm: Vec<i16> = decode_ogg_opus(Cursor::new(bytes))?
            .into_iter()
            .map(pcm16)
            .collect();
        let result = env.new_short_array(pcm.len().try_into()?)?;
        env.set_short_array_region(&result, 0, &pcm)?;
        Ok(result.into_raw())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_us_spillerstech_tuldmi_NativeSpeech_transcribe(
    mut env: JNIEnv,
    _: JObject,
    path: JString,
    input: JShortArray,
) -> jstring {
    guarded(&mut env, |env| {
        let path: String = env.get_string(&path)?.into();
        let pcm = samples(env, input)?;
        let transcript = WHISPER.with_borrow_mut(|cached| -> Result<_> {
            if !cached.as_ref().is_some_and(|(loaded, _)| *loaded == path) {
                *cached = None;
                let model = WhisperProvider::load(Path::new(&path), "whisper")?;
                *cached = Some((path, model));
            }
            let (_, provider) = cached.as_mut().ok_or("missing model")?;
            Ok(provider.transcribe(&pcm, Some("en"))?)
        })?;
        let text = transcript
            .segments
            .into_iter()
            .map(|s| s.text)
            .collect::<Vec<_>>()
            .join(" ");
        Ok(env.new_string(text)?.into_raw())
    })
}
