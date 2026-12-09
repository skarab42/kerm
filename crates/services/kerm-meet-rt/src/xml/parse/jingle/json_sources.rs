//! Parser for Jitsi `http://jitsi.org/json-encoded-sources` `<json-message>` elements inside Jingle IQs.

use serde_json::Value;

use crate::jingle::{JingleContent, JingleSource, JingleTransport};

/// Parses a `<json-message>` payload (`{"sources":{"<ep>":[[video...],[groups...],[audio...]]}}`)
/// and merges any decoded audio/video sources into `contents`.
pub(super) fn apply_json_sources(raw_json: &str, contents: &mut Vec<JingleContent>) {
    let root = match serde_json::from_str::<Value>(raw_json.trim()) {
        Ok(Value::Object(root)) => root,
        Ok(_) => return,
        Err(err) => {
            tracing::warn!(error = %err, "malformed Jitsi <json-message> sources JSON");
            return;
        }
    };
    let Some(Value::Object(sources)) = root.get("sources") else {
        return;
    };

    let mut video_sources = Vec::new();
    let mut audio_sources = Vec::new();

    for (endpoint_id, entry) in sources {
        let Some(arr) = entry.as_array() else {
            continue;
        };
        if let Some(v_list) = arr.first().and_then(Value::as_array) {
            collect_media_sources(endpoint_id, v_list, &mut video_sources);
        }
        if let Some(a_list) = arr.get(2).and_then(Value::as_array) {
            collect_media_sources(endpoint_id, a_list, &mut audio_sources);
        }
    }

    append_sources(contents, "video", video_sources);
    append_sources(contents, "audio", audio_sources);
}

fn collect_media_sources(endpoint_id: &str, list: &[Value], out: &mut Vec<JingleSource>) {
    for item in list {
        let Some(ssrc) = item
            .get("s")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
        else {
            continue;
        };
        let msid = item.get("m").and_then(Value::as_str).map(str::to_owned);
        out.push(JingleSource {
            ssrc,
            cname: None,
            msid,
            endpoint_id: Some(endpoint_id.to_owned()),
        });
    }
}

fn append_sources(contents: &mut Vec<JingleContent>, media: &str, sources: Vec<JingleSource>) {
    if sources.is_empty() {
        return;
    }
    if let Some(content) = contents
        .iter_mut()
        .find(|c| c.media == media || c.name == media)
    {
        content.sources.extend(sources);
        return;
    }
    contents.push(JingleContent {
        name: media.to_owned(),
        creator: "initiator".to_owned(),
        senders: "both".to_owned(),
        media: media.to_owned(),
        rtcp_mux: true,
        payload_types: Vec::new(),
        header_exts: Vec::new(),
        sources,
        transport: JingleTransport::default(),
    });
}
