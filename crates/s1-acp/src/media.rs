use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use s1_provider::SavedAttachment;
use s1_provider::audio::{MAX_WAV_BYTES, wav_bytes};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Media {
    image: bool,
    audio: bool,
}

impl Media {
    pub(crate) fn of(hello: &Value) -> Self {
        let offered = |kind: &str| {
            hello["agentCapabilities"]["promptCapabilities"][kind] == true
                || hello["capabilities"]["session"]["prompt"][kind].is_object()
        };
        Self {
            image: offered("image"),
            audio: offered("audio"),
        }
    }

    pub(crate) fn blocks(self, attachments: &[SavedAttachment]) -> Vec<Value> {
        let mut blocks = Vec::new();
        if self.image {
            let images = attachments.iter().filter_map(SavedAttachment::native_image);
            blocks.extend(
                images.map(|(mime, data)| json!({"type": "image", "data": data, "mimeType": mime})),
            );
        }
        let mut room = if self.audio { MAX_WAV_BYTES } else { 0 };
        for saved in attachments {
            let Some(bytes) = wav_bytes(saved, room) else {
                continue;
            };
            room -= bytes.len() as u64;
            if let Some(path) = saved.path.as_ref().filter(|_| attachments.len() > 1) {
                blocks.push(
                    json!({"type": "text", "text": format!("[Audio from {}]", path.display())}),
                );
            }
            blocks.push(json!({
                "type": "audio",
                "data": STANDARD.encode(&bytes),
                "mimeType": "audio/wav",
            }));
        }
        blocks
    }
}
