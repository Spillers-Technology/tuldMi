use std::{
    ffi::{CStr, c_char, c_void},
    io::Cursor,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    ptr,
    slice,
};
use tuldmi_engine::{
    capture::{dual_visit::DualVisitStream, visit::VisitStream},
    encode::{decode_ogg_opus, encode_ogg_opus},
    transcribe::{TranscriptionProvider, whisper::WhisperProvider},
};
use tuldmi_phone_link::Visit;
use zeroize::Zeroizing;

type Clip = extern "C" fn(*mut c_void, i64, i64, *const u8, usize);
type DualClip = extern "C" fn(*mut c_void, i64, i64, *const u8, usize, *const u8, usize, *const u8, usize);
type Bytes = extern "C" fn(*mut c_void, *const u8, usize);
type Samples = extern "C" fn(*mut c_void, *const f32, usize);

unsafe fn string<'a>(p: *const c_char) -> Option<&'a str> {
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) })?.to_str().ok()
}

// The Swift caller keeps every pointer alive for the duration of the call.
unsafe fn input<'a, T>(p: *const T, count: usize, limit: usize) -> Option<&'a [T]> {
    if count == 0 {
        Some(&[])
    } else if !p.is_null() && count <= limit {
        Some(unsafe { slice::from_raw_parts(p, count) })
    } else {
        None
    }
}

fn check(f: impl FnOnce() -> Option<()>) -> bool {
    matches!(catch_unwind(AssertUnwindSafe(f)), Ok(Some(())))
}

fn open<T>(f: impl FnOnce() -> Option<T>) -> *mut T {
    catch_unwind(AssertUnwindSafe(f)).ok().flatten()
        .map(|value| Box::into_raw(Box::new(value)))
        .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tuldmi_capture_open(path: *const c_char) -> *mut VisitStream {
    open(|| VisitStream::open(Path::new(unsafe { string(path) }?)).ok())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tuldmi_capture_close(capture: *mut VisitStream) {
    if !capture.is_null() {
        drop(unsafe { Box::from_raw(capture) });
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tuldmi_capture_push(
    capture: *mut VisitStream, pcm: *const f32, count: usize, flush: bool,
    context: *mut c_void, clip: Clip,
) -> bool {
    check(|| {
        let capture = unsafe { capture.as_mut() }?;
        let input = unsafe { input(pcm, count, 64_000) }?;
        for segment in capture.push(input.to_vec(), flush) {
            let mut opus = Zeroizing::new(Vec::new());
            encode_ogg_opus(&mut *opus, &segment.samples).ok()?;
            clip(context, (segment.start_sample / 16) as i64, (segment.samples.len() / 16) as i64,
                opus.as_ptr(), opus.len());
        }
        Some(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tuldmi_dual_open(path: *const c_char) -> *mut DualVisitStream {
    open(|| DualVisitStream::open(Path::new(unsafe { string(path) }?)).ok())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tuldmi_dual_close(capture: *mut DualVisitStream) {
    if !capture.is_null() { drop(unsafe { Box::from_raw(capture) }); }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tuldmi_dual_push(
    capture: *mut DualVisitStream, first: *const f32, second: *const f32, count: usize,
    flush: bool, context: *mut c_void, output: DualClip,
) -> bool {
    check(|| {
        let capture = unsafe { capture.as_mut() }?;
        let first = unsafe { input(first, count, 64_000) }?;
        let second = unsafe { input(second, count, 64_000) }?;
        for clip in capture.push(first, second, flush) {
            if clip.rendered.samples.len() < 16 { continue; }
            let mut streams: [Zeroizing<Vec<u8>>; 3] = std::array::from_fn(|_| Zeroizing::new(Vec::new()));
            for (bytes, samples) in streams.iter_mut().zip([&clip.rendered.samples[..], &clip.first[..], &clip.second[..]]) {
                encode_ogg_opus(&mut **bytes, samples).ok()?;
            }
            let [mixed, a, b] = &streams;
            output(context, (clip.rendered.start_sample / 16) as i64, (clip.rendered.samples.len() / 16) as i64,
                mixed.as_ptr(), mixed.len(), a.as_ptr(), a.len(), b.as_ptr(), b.len());
        }
        Some(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tuldmi_speech_open(path: *const c_char) -> *mut WhisperProvider {
    open(|| WhisperProvider::load(Path::new(unsafe { string(path) }?), "whisper").ok())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tuldmi_speech_close(model: *mut WhisperProvider) {
    if !model.is_null() {
        drop(unsafe { Box::from_raw(model) });
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tuldmi_speech_transcribe(
    model: *mut WhisperProvider, opus: *const u8, count: usize,
    context: *mut c_void, output: Bytes,
) -> bool {
    check(|| {
        let model = unsafe { model.as_mut() }?;
        let opus = unsafe { input(opus, count, 256 * 1024) }?;
        let pcm = Zeroizing::new(decode_ogg_opus(Cursor::new(opus)).ok()?);
        let transcript = model.transcribe(&pcm, Some("en")).ok()?;
        let text = Zeroizing::new(transcript.segments.into_iter().map(|s| s.text).collect::<Vec<_>>().join(" "));
        output(context, text.as_ptr(), text.len());
        Some(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tuldmi_decode(
    opus: *const u8, count: usize, context: *mut c_void, output: Samples,
) -> bool {
    check(|| {
        let opus = unsafe { input(opus, count, 256 * 1024) }?;
        let pcm = Zeroizing::new(decode_ogg_opus(Cursor::new(opus)).ok()?);
        if pcm.is_empty() { return None; }
        output(context, pcm.as_ptr(), pcm.len());
        Some(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tuldmi_send_visit(
    code: *const c_char, body: *const u8, count: usize, context: *mut c_void, output: Bytes,
) -> bool {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String, String> {
        let code = unsafe { string(code) }.ok_or("Invalid pairing code.")?;
        let bytes = unsafe { input(body, count, 24 * 1024 * 1024) }.ok_or("The visit is too large.")?;
        let visit = Visit::decode(bytes)?;
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()
            .map_err(|_| "Couldn’t start secure transfer.")?;
        let receipt = runtime.block_on(tuldmi_phone_link::send(code, &visit))?;
        Ok(if receipt.already_received && receipt.clips == 0 {
            "The desktop received this visit previously. Its clips have since been deleted."
        } else if receipt.already_received {
            "This visit is already on your desktop."
        } else {
            "Visit sent to your desktop."
        }.into())
    }));
    let (ok, text) = match result {
        Ok(Ok(text)) => (true, text),
        Ok(Err(text)) => (false, text),
        Err(_) => (false, "Couldn’t send the visit.".into()),
    };
    output(context, text.as_ptr(), text.len());
    ok
}
