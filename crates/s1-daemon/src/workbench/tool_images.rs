use std::borrow::Cow;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use s1_protocol::attachment::{
    MAX_TOOL_OUTPUT_IMAGE_BASE64_LENGTH, MAX_TOOL_OUTPUT_IMAGES, tool_output_image,
    tool_output_images,
};
use s1_protocol::event::ThreadEvent;
use s1_protocol::item::{Item, ItemBody};
use s1_protocol::ops::{ToolOutputImageParams, WorkspaceImageContent};
use s1_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};

use crate::store::Store;

pub fn retain_served_bytes(result: &mut Value) {
    project_result(result, true);
}

pub fn project_item(item: &mut Item) {
    if let ItemBody::Generic {
        result: Some(result),
        ..
    } = &mut item.body
    {
        project_result(result, false);
    }
}

pub fn project_event(event: &ThreadEvent) -> Cow<'_, ThreadEvent> {
    let ThreadEvent::Item { item } = event else {
        return Cow::Borrowed(event);
    };
    if !matches!(
        item.body,
        ItemBody::Generic {
            result: Some(_),
            ..
        }
    ) {
        return Cow::Borrowed(event);
    }
    let mut item = item.clone();
    project_item(&mut item);
    Cow::Owned(ThreadEvent::Item { item })
}

pub fn read(
    store: &Store,
    params: &ToolOutputImageParams,
) -> Result<WorkspaceImageContent, RpcError> {
    let unavailable = || RpcError::new(ErrorCode::NotFound).with("kind", "tool output image");
    let item = store
        .item(&params.thread_id, &params.item_id)?
        .ok_or_else(unavailable)?;
    let ItemBody::Generic {
        result: Some(result),
        ..
    } = item.body
    else {
        return Err(unavailable());
    };
    let (mime_type, data) = tool_output_images(&result)
        .nth(params.index as usize)
        .ok_or_else(unavailable)?;
    let data = data.filter(|data| servable(data)).ok_or_else(unavailable)?;
    let data_base64 = if STANDARD.decode(data).is_ok() {
        data.to_owned()
    } else {
        let bytes = STANDARD_NO_PAD
            .decode(data)
            .or_else(|_| URL_SAFE.decode(data))
            .or_else(|_| URL_SAFE_NO_PAD.decode(data))
            .map_err(|_| unavailable())?;
        STANDARD.encode(bytes)
    };
    Ok(WorkspaceImageContent {
        mime_type: mime_type.to_ascii_lowercase(),
        data_base64,
    })
}

fn servable(data: &str) -> bool {
    !data.is_empty()
        && data.len() <= MAX_TOOL_OUTPUT_IMAGE_BASE64_LENGTH
        && data
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_'))
}

fn project_result(result: &mut Value, retain_bytes: bool) {
    let mut count = 0;
    let project_block = |block: &mut Value, count: &mut usize| {
        if let Some((mime, data)) = tool_output_image(block) {
            *count += 1;
            if *count > MAX_TOOL_OUTPUT_IMAGES {
                return false;
            }
            let mime = mime.to_ascii_lowercase();
            *block = match data.filter(|data| retain_bytes && servable(data)) {
                Some(data) => json!({"type": "image", "mimeType": mime, "data": data}),
                None => json!({"type": "image", "mimeType": mime}),
            };
        } else {
            strip_image_data(block, false);
        }
        true
    };
    if let Some(blocks) = result.as_array_mut() {
        blocks.retain_mut(|block| project_block(block, &mut count));
    } else if let Some(object) = result.as_object_mut()
        && let Some(Value::Array(blocks)) = object.get_mut("content")
    {
        blocks.retain_mut(|block| project_block(block, &mut count));
        for (key, value) in object {
            if key != "content" {
                strip_image_data(value, key == "image");
            }
        }
    } else if result["error"].is_string()
        && let Some(inner) = result.get_mut("result")
    {
        project_result(inner, retain_bytes);
    } else {
        project_block(result, &mut count);
    }
}

fn strip_image_data(value: &mut Value, image: bool) {
    match value {
        Value::Array(values) => {
            for value in values {
                strip_image_data(value, false);
            }
        }
        Value::Object(object) => {
            let image = image || object.get("type").and_then(Value::as_str) == Some("image");
            let image_mime = ["mimeType", "mime_type", "media_type", "type"]
                .iter()
                .any(|key| {
                    object
                        .get(*key)
                        .and_then(Value::as_str)
                        .is_some_and(|mime| {
                            mime.get(..6)
                                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("image/"))
                        })
                });
            if image || image_mime {
                for key in ["data", "blob", "base64"] {
                    if object.get(key).is_some_and(Value::is_string) {
                        object.remove(key);
                    }
                }
            }
            if object.get("type").and_then(Value::as_str) == Some("inputImage")
                && object
                    .get("imageUrl")
                    .and_then(Value::as_str)
                    .and_then(|url| url.split_once(':'))
                    .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("data"))
            {
                object.remove("imageUrl");
            }
            for (key, value) in object {
                strip_image_data(value, key == "image" || (image && key == "source"));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::attachment::MAX_IMAGE_BYTES;
    use s1_protocol::ids::{ItemId, TurnId};
    use s1_protocol::item::{ActionCode, ItemStatus};

    #[test]
    fn tool_images_have_individual_limits_and_wire_markers() {
        let nine_mib = "A".repeat(12 * 1024 * 1024);
        let at_limit = "A".repeat((MAX_IMAGE_BYTES as usize).div_ceil(3) * 4);
        let too_large = format!("{at_limit}AAAA");
        let mut result = json!({
            "content": [
                {"type": "image", "mimeType": "image/png", "data": nine_mib},
                {"type": "image", "mimeType": "image/png", "data": too_large},
                {"type": "content", "content": {"type": "image", "mimeType": "image/webp", "data": nine_mib}},
                {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": at_limit}},
                {"type": "text", "text": "Kept with the images"},
            ],
            "structuredContent": {"image": {"type": "base64", "media_type": "image/png", "data": nine_mib}},
        });

        retain_served_bytes(&mut result);

        let images: Vec<_> = tool_output_images(&result).collect();
        assert_eq!(images.len(), 4);
        assert!(images[0] == ("image/png", Some(&nine_mib)));
        assert_eq!(images[1], ("image/png", None));
        assert!(images[2] == ("image/webp", Some(&nine_mib)));
        assert!(images[3] == ("image/jpeg", Some(&at_limit)));
        assert!(result["structuredContent"]["image"].get("data").is_none());

        let event = ThreadEvent::for_item(Item {
            item_id: ItemId::new(),
            turn_id: TurnId::new(),
            status: ItemStatus::Completed,
            body: ItemBody::Generic {
                action: ActionCode::Call,
                tool: "preview".into(),
                target: None,
                viewed_image_path: None,
                server: None,
                input: None,
                result: Some(result),
            },
            created_at: 1,
            updated_at: 1,
            ordinal: None,
            phase: None,
            omits_steps: false,
        });
        let wire = serde_json::to_string(project_event(&event).as_ref()).unwrap();
        assert!(wire.len() < 1024);
        assert!(!wire.contains("\"data\""));
        assert_eq!(wire.matches("\"type\":\"image\"").count(), 4);
        assert!(wire.contains("Kept with the images"));
    }

    #[test]
    fn projects_codex_data_urls_inside_error_results() {
        let mut result = json!({
            "error": "provider error",
            "result": {
                "content": [
                    {"type": "inputImage", "imageUrl": "data:image/png;base64,YQ=="},
                    {"type": "inputImage", "imageUrl": "data:image/svg+xml;base64,Yg=="},
                    {"type": "inputImage", "imageUrl": "https://example.test/image.png"},
                ]
            }
        });
        assert_eq!(
            tool_output_images(&result).next(),
            Some(("image/png", Some("YQ==")))
        );

        project_result(&mut result, false);

        assert_eq!(
            tool_output_images(&result).collect::<Vec<_>>(),
            [("image/png", None)]
        );
        assert_eq!(result["error"], "provider error");
        assert!(result["result"]["content"][1].get("imageUrl").is_none());
        assert_eq!(
            result["result"]["content"][2]["imageUrl"],
            "https://example.test/image.png"
        );
    }

    #[test]
    fn projects_only_the_first_eight_supported_images() {
        let image = json!({"type": "image", "mimeType": "image/png", "data": "YQ=="});
        let mut blocks = vec![image; MAX_TOOL_OUTPUT_IMAGES + 1];
        blocks.insert(
            0,
            json!({"type": "image", "mimeType": "image/svg+xml", "data": "Yg=="}),
        );
        let mut result = Value::Array(blocks);

        retain_served_bytes(&mut result);
        assert_eq!(tool_output_images(&result).count(), MAX_TOOL_OUTPUT_IMAGES);
        assert_eq!(result.as_array().unwrap().len(), MAX_TOOL_OUTPUT_IMAGES + 1);
        assert!(result[0].get("data").is_none());
    }
}
