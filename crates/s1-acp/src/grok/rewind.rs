use std::io;

use s1_protocol::model::{Timestamp, now_ms, parse_timestamp};
use s1_provider::json::{str_of, text_of};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite};

use crate::peer::Peer;

pub(crate) fn cursor() -> String {
    now_ms().to_string()
}

pub(crate) async fn drop_after<W, R>(
    peer: &mut Peer<W, R>,
    session: &Value,
    cursor: &str,
) -> io::Result<()>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let kept = cursor.parse().map_err(io::Error::other)?;
    let listed = peer
        .call("_x.ai/rewind/points", json!({"sessionId": session}))
        .await?;
    let Some(target) = first_after(&listed, kept)? else {
        return Ok(());
    };
    let rewound = peer
        .call(
            "_x.ai/rewind/execute",
            json!({
                "sessionId": session,
                "targetPromptIndex": target,
                "mode": "conversation_only",
                "force": true,
            }),
        )
        .await?;
    if rewound["success"] == true {
        return Ok(());
    }
    let detail = text_of(&rewound, "error").unwrap_or("Grok could not rewind the conversation");
    Err(io::Error::other(detail))
}

fn first_after(listed: &Value, kept: Timestamp) -> io::Result<Option<u64>> {
    let unreadable = || io::Error::other("Grok returned unreadable rewind points");
    let points = listed["rewind_points"].as_array().ok_or_else(unreadable)?;
    for point in points {
        let at = str_of(point, "created_at")
            .and_then(parse_timestamp)
            .ok_or_else(unreadable)?;
        if at > kept {
            return point["prompt_index"]
                .as_u64()
                .ok_or_else(unreadable)
                .map(Some);
        }
    }
    Ok(None)
}
