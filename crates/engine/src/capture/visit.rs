//! Adapter for push-based mono 16 kHz sources such as Android AudioRecord.
//! Create a new stream for each resume. Offsets are relative to that stream.

use crate::{
    Result,
    segmenter::{FRAME_SAMPLES, Segmenter, SpeechSegment},
    vad::{SpeechDetector, silero::SileroDetector},
};
use std::path::Path;

pub struct VisitStream {
    detector: SileroDetector,
    segmenter: Segmenter,
    buffer: Vec<f32>,
}

impl VisitStream {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self {
            detector: SileroDetector::load(path)?,
            segmenter: Segmenter::new(Default::default()),
            buffer: Vec::new(),
        })
    }

    /// Supply arbitrary-sized reads and set flush for the last read on stop or pause.
    pub fn push(&mut self, input: Vec<f32>, flush: bool) -> Vec<SpeechSegment> {
        self.buffer.extend(input);
        // Batch native VAD calls. Flush only pads the final partial frame.
        let batch = 8 * FRAME_SAMPLES;
        let n = if flush {
            self.buffer
                .resize(self.buffer.len().next_multiple_of(FRAME_SAMPLES), 0.);
            self.buffer.len()
        } else {
            self.buffer.len() / batch * batch
        };
        let mut out = Vec::new();
        let frames = &self.buffer[..n];
        let probs = self.detector.push(frames);
        for (frame, p) in frames.as_chunks::<FRAME_SAMPLES>().0.iter().zip(probs) {
            out.extend(self.segmenter.push_frame(frame, p));
        }
        self.buffer.drain(..n);
        if flush {
            out.extend(self.segmenter.flush());
        }
        out
    }
}
