use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

pub const CONTENT_TYPE: &str = "application/vnd.tuldmi.visit+json";
pub const MAX_BYTES: usize = 24 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Visit {
    pub version: u8,
    pub id: Uuid,
    pub started_at_ms: i64,
    pub ended_at_ms: i64,
    pub clips: Vec<Clip>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub offset_ms: i64,
    pub duration_ms: i64,
    #[serde(with = "base64_audio")]
    pub opus: Zeroizing<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript: Option<String>,
}

impl Visit {
    pub fn is_mixed(&self) -> bool {
        self.version == 2
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > MAX_BYTES {
            return Err("The visit is too large to transfer.");
        }
        let visit: Self =
            serde_json::from_slice(bytes).map_err(|_| "The visit format is invalid.")?;
        visit.validate()?;
        Ok(visit)
    }

    pub fn encode(&self) -> Result<Zeroizing<Vec<u8>>, &'static str> {
        self.validate()?;
        let mut body = Zeroizing::new(Vec::new());
        serde_json::to_writer(&mut *body, self).map_err(|_| "Couldn’t encode the visit.")?;
        if body.len() > MAX_BYTES {
            return Err("The visit is too large to transfer.");
        }
        Ok(body)
    }

    fn validate(&self) -> Result<(), &'static str> {
        if !matches!(self.version, 1 | 2) {
            return Err("Update tuldMi on the receiving desktop to import this visit.");
        }
        if self.id.get_version_num() != 4
            || self.started_at_ms <= 0 || self.ended_at_ms < self.started_at_ms
            || self.ended_at_ms - self.started_at_ms > 86_400_000
            || self.clips.is_empty() || self.clips.len() > 2048
        {
            return Err("The visit is missing valid timestamps or clips.");
        }
        let elapsed = self.ended_at_ms - self.started_at_ms;
        let mut previous = -1;
        let mut encoded_bytes = 0;
        for clip in &self.clips {
            if clip.offset_ms < 0 || clip.offset_ms < previous || clip.offset_ms > elapsed
                || !(1..=31_000).contains(&clip.duration_ms)
                || clip.offset_ms + clip.duration_ms > elapsed + 32
                || clip.opus.is_empty() || clip.opus.len() > 256 * 1024
                || clip.transcript.as_ref().is_some_and(|text| !self.is_mixed() || text.len() > 16_384)
            {
                return Err("The visit contains an invalid clip.");
            }
            previous = clip.offset_ms;
            encoded_bytes += clip.opus.len().div_ceil(3) * 4;
            encoded_bytes += clip.transcript.as_ref().map_or(0, String::len);
        }
        if encoded_bytes + self.clips.len() * 96 + 256 > MAX_BYTES {
            return Err("The visit is too large to transfer.");
        }
        Ok(())
    }
}

mod base64_audio {
    use super::*;
    use serde::{Deserializer, Serializer, de::{Error, Visitor}};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        let encoded = Zeroizing::new(STANDARD.encode(bytes));
        serializer.serialize_str(&encoded)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Zeroizing<Vec<u8>>, D::Error> {
        struct AudioVisitor;

        impl Visitor<'_> for AudioVisitor {
            type Value = Zeroizing<Vec<u8>>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a base64 Opus clip")
            }

            fn visit_str<E: Error>(self, encoded: &str) -> Result<Self::Value, E> {
                if encoded.len() > (256 * 1024_usize).div_ceil(3) * 4 {
                    return Err(E::custom("Opus clip exceeds the transfer limit"));
                }
                STANDARD.decode(encoded).map(Zeroizing::new).map_err(E::custom)
            }
        }

        deserializer.deserialize_str(AudioVisitor)
    }
}
