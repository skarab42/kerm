use kerm_chat_api::models::post::{FileInfo, Post};
use uuid::Uuid;

use super::{
    OpenableItem, PermalinkTarget, PreviewItem, extract_embed_thumbnail, extract_openable_items,
    extract_permalink_targets, extract_post_url, extract_preview_items, is_image_file,
    is_text_file, post_files, post_has_openable, post_has_previewable,
};

fn webhook_post(id: u128, attachments: &serde_json::Value) -> Result<Post, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(id),
        "channel_id": Uuid::from_u128(20),
        "user_id": Uuid::from_u128(30),
        "message": "",
        "create_at": 1_700_000_000_000_u64,
        "props": { "attachments": attachments }
    }))
}

#[test]
fn empty_post_yields_no_files_previews_or_openables() -> Result<(), serde_json::Error> {
    let post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(100),
        "channel_id": Uuid::from_u128(2),
        "user_id": Uuid::from_u128(3),
        "message": "just plain text",
        "create_at": 1_700_000_000_000_u64
    }))?;
    assert_eq!(post_files(&post), []);
    assert_eq!(extract_preview_items(&post), Vec::new());
    assert_eq!(extract_openable_items(&post), Vec::new());
    assert!(!post_has_previewable(&post));
    assert!(!post_has_openable(&post));
    assert_eq!(extract_post_url(&post), None);
    assert_eq!(extract_embed_thumbnail(&post), None);
    Ok(())
}

#[test]
fn extract_embed_thumbnail_leaves_missing_title_as_none() -> Result<(), serde_json::Error> {
    let post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(1),
        "channel_id": Uuid::from_u128(2),
        "user_id": Uuid::from_u128(3),
        "message": "https://example.com",
        "create_at": 1_700_000_000_000_u64,
        "metadata": {
            "embeds": [{
                "type": "opengraph",
                "url": "https://example.com",
                "data": { "images": [{ "url": "https://example.com/thumb.png" }] }
            }]
        }
    }))?;
    assert_eq!(
        extract_embed_thumbnail(&post),
        Some((
            None,
            "https://example.com/thumb.png".to_owned(),
            Some("https://example.com".to_owned()),
        ))
    );
    Ok(())
}

#[test]
fn extract_post_url_falls_back_to_webhook_links_fields_and_images() -> Result<(), serde_json::Error>
{
    let with_title_link = webhook_post(
        10,
        &serde_json::json!([{
            "title": "Alert",
            "title_link": "https://grafana.example.com/alert/1",
            "author_link": "https://alerts.example.com"
        }]),
    )?;
    assert_eq!(
        extract_post_url(&with_title_link).as_deref(),
        Some("https://grafana.example.com/alert/1")
    );
    assert!(post_has_openable(&with_title_link));

    let with_field_url = webhook_post(
        11,
        &serde_json::json!([{
            "title_link": "javascript:alert(1)",
            "fields": [{ "title": "Runbook", "value": "See https://docs.example.com/runbook." }]
        }]),
    )?;
    assert_eq!(
        extract_post_url(&with_field_url).as_deref(),
        Some("https://docs.example.com/runbook")
    );

    let image_only = webhook_post(
        12,
        &serde_json::json!([{ "image_url": "https://grafana.example.com/panel.png" }]),
    )?;
    assert_eq!(
        extract_post_url(&image_only).as_deref(),
        Some("https://grafana.example.com/panel.png")
    );
    Ok(())
}

#[test]
fn webhook_attachment_image_supports_preview_and_rejects_non_http() -> Result<(), serde_json::Error>
{
    let grafana = webhook_post(
        13,
        &serde_json::json!([{
            "title": "CPU Panel",
            "title_link": "https://grafana.example.com/d/cpu",
            "image_url": "https://grafana.example.com/render/cpu.png"
        }]),
    )?;
    assert!(post_has_previewable(&grafana));
    assert_eq!(
        extract_embed_thumbnail(&grafana),
        Some((
            Some("CPU Panel".to_owned()),
            "https://grafana.example.com/render/cpu.png".to_owned(),
            Some("https://grafana.example.com/d/cpu".to_owned()),
        ))
    );

    let evil = webhook_post(
        14,
        &serde_json::json!([{
            "image_url": "javascript:alert(1)",
            "thumb_url": "file:///etc/passwd"
        }]),
    )?;
    assert!(!post_has_previewable(&evil));
    assert_eq!(extract_embed_thumbnail(&evil), None);
    assert_eq!(extract_post_url(&evil), None);
    Ok(())
}

fn mixed_preview_post() -> Result<Post, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(101), "channel_id": Uuid::from_u128(2),
        "user_id": Uuid::from_u128(3), "message": "files and thumbs", "create_at": 1_700_000_000_000_u64,
        "metadata": {
            "files": [
                { "id": "f-pdf", "name": "report.pdf", "mime_type": "application/pdf", "size": 5000 },
                { "id": "f-png", "name": "screenshot.png", "mime_type": "image/png", "size": 2048 },
                { "id": "f-md", "name": "notes.md", "mime_type": "text/markdown", "size": 256 }
            ],
            "embeds": [
                { "type": "opengraph", "url": "https://example.com/a",
                  "data": { "title": "First", "images": [{ "url": "https://cdn.example.com/shared.png" }] } },
                { "type": "opengraph", "url": "https://example.com/b",
                  "data": { "title": "Duplicate", "images": [{ "url": "https://cdn.example.com/shared.png" }] } }
            ]
        },
        "props": {
            "attachments": [
                { "title": "Dup webhook", "image_url": "https://cdn.example.com/shared.png" },
                { "title": "Grafana", "title_link": "https://grafana.example.com/d/1",
                  "thumb_url": "https://cdn.example.com/grafana.png" }
            ]
        }
    }))
}

#[test]
fn extract_preview_items_skips_non_previewable_files_and_deduplicates_external_images()
-> Result<(), serde_json::Error> {
    let post = mixed_preview_post()?;
    assert_eq!(post_files(&post).len(), 3);
    assert!(post_has_previewable(&post));

    let items = extract_preview_items(&post);
    assert_eq!(items.len(), 4);
    assert!(matches!(&items[0], PreviewItem::Attachment(f) if f.id == "f-png"));
    assert!(matches!(&items[1], PreviewItem::Attachment(f) if f.id == "f-md"));
    assert_eq!(
        items[2],
        PreviewItem::ExternalImage {
            title: Some("First".to_owned()),
            image_url: "https://cdn.example.com/shared.png".to_owned(),
            page_url: Some("https://example.com/a".to_owned()),
        }
    );
    assert_eq!(
        items[3],
        PreviewItem::ExternalImage {
            title: Some("Grafana".to_owned()),
            image_url: "https://cdn.example.com/grafana.png".to_owned(),
            page_url: Some("https://grafana.example.com/d/1".to_owned()),
        }
    );
    Ok(())
}

#[test]
fn extract_preview_items_includes_markdown_images_deduplicated_against_embeds()
-> Result<(), serde_json::Error> {
    let post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(103),
        "channel_id": Uuid::from_u128(2),
        "user_id": Uuid::from_u128(3),
        "message": "![OG Dup](https://cdn.example.com/og.png) ![Chart](https://cdn.example.com/chart.png)",
        "create_at": 1_700_000_000_000_u64,
        "metadata": {
            "embeds": [{
                "type": "opengraph",
                "url": "https://example.com/post",
                "data": { "title": "OG Title", "images": [{ "url": "https://cdn.example.com/og.png" }] }
            }]
        }
    }))?;

    let items = extract_preview_items(&post);
    assert_eq!(
        items,
        vec![
            PreviewItem::ExternalImage {
                title: Some("OG Title".to_owned()),
                image_url: "https://cdn.example.com/og.png".to_owned(),
                page_url: Some("https://example.com/post".to_owned()),
            },
            PreviewItem::ExternalImage {
                title: Some("Chart".to_owned()),
                image_url: "https://cdn.example.com/chart.png".to_owned(),
                page_url: Some("https://cdn.example.com/chart.png".to_owned()),
            },
        ]
    );
    Ok(())
}

fn mixed_openable_post() -> Result<Post, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(102), "channel_id": Uuid::from_u128(2),
        "user_id": Uuid::from_u128(3), "create_at": 1_700_000_000_000_u64,
        "message": "Check https://example.com/embed and [wiki](https://en.wikipedia.org/wiki/Rust_(programming_language)) and <https://example.com/auto>!",
        "metadata": {
            "files": [
                { "id": "f-pdf", "name": "report.pdf", "mime_type": "application/pdf", "size": 5000 },
                { "id": "f-png", "name": "screenshot.png", "mime_type": "image/png", "size": 2048 }
            ],
            "embeds": [{ "type": "opengraph", "url": "https://example.com/embed", "data": { "title": "Embed Title" } }]
        },
        "props": {
            "attachments": [{
                "title": "Build #42", "title_link": "https://ci.example.com/42",
                "author_link": "https://ci.example.com/bot",
                "text": "Duplicate https://example.com/auto and logs https://ci.example.com/logs",
                "fields": [{ "title": "Docs", "value": "See https://docs.example.com/ci." }],
                "image_url": "https://ci.example.com/badge.png"
            }]
        }
    }))
}

#[test]
fn extract_openable_items_collects_files_embeds_markdown_and_webhooks_with_dedup()
-> Result<(), serde_json::Error> {
    let post = mixed_openable_post()?;
    let items = extract_openable_items(&post);
    assert_eq!(items.len(), 10);
    assert!(matches!(&items[0], OpenableItem::File(f) if f.id == "f-pdf"));
    assert!(matches!(&items[1], OpenableItem::File(f) if f.id == "f-png"));
    let links: Vec<(Option<&str>, &str)> = items[2..]
        .iter()
        .filter_map(|item| match item {
            OpenableItem::Link { label, url } => Some((label.as_deref(), url.as_str())),
            OpenableItem::File(_) => None,
        })
        .collect();
    assert_eq!(
        links,
        vec![
            (Some("Embed Title"), "https://example.com/embed"),
            (
                None,
                "https://en.wikipedia.org/wiki/Rust_(programming_language)"
            ),
            (None, "https://example.com/auto"),
            (Some("Build #42"), "https://ci.example.com/42"),
            (None, "https://ci.example.com/bot"),
            (None, "https://ci.example.com/logs"),
            (None, "https://docs.example.com/ci"),
            (None, "https://ci.example.com/badge.png"),
        ]
    );
    Ok(())
}

fn permalink_embed_entry(target_id: Uuid, msg: &str) -> serde_json::Value {
    serde_json::json!({
        "type": "permalink",
        "data": {
            "post_id": target_id,
            "team_name": "acme",
            "channel_id": Uuid::from_u128(20),
            "channel_display_name": "general",
            "channel_type": "O",
            "post": {
                "id": target_id,
                "channel_id": Uuid::from_u128(20),
                "user_id": Uuid::from_u128(30),
                "message": msg,
                "create_at": 1_700_000_000_000_u64
            }
        }
    })
}

#[test]
fn extract_permalink_targets_preserves_order_when_server_embeds_only_last()
-> Result<(), serde_json::Error> {
    let first_id = Uuid::from_u128(501);
    let second_id = Uuid::from_u128(502);
    let extra_embed_id = Uuid::from_u128(503);
    let url_first = format!("https://acme.kchat.infomaniak.com/acme/pl/{first_id}");
    let url_second = format!("https://ACME.kchat.infomaniak.com/acme/pl/{second_id}/?foo=1#top");

    let post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(500),
        "channel_id": Uuid::from_u128(20),
        "user_id": Uuid::from_u128(30),
        "message": format!("First {url_first} then {url_second} and dup {url_first}"),
        "create_at": 1_700_000_000_000_u64,
        "metadata": {
            "embeds": [
                permalink_embed_entry(second_id, "Second target"),
                permalink_embed_entry(extra_embed_id, "Extra server embed")
            ]
        }
    }))?;

    let targets = extract_permalink_targets(&post, "acme");
    assert_eq!(targets.len(), 3);
    assert_eq!(
        targets[0],
        PermalinkTarget::PostId {
            post_id: first_id,
            url: url_first,
        }
    );
    assert!(matches!(
        &targets[1],
        PermalinkTarget::Embed(embed) if embed.post_id == second_id && embed.post.message == "Second target"
    ));
    assert!(matches!(
        &targets[2],
        PermalinkTarget::Embed(embed) if embed.post_id == extra_embed_id
    ));
    Ok(())
}

#[test]
fn extract_permalink_targets_ignores_cross_workspace_and_invalid_paths()
-> Result<(), serde_json::Error> {
    let valid_id = Uuid::from_u128(601);
    let other_id = Uuid::from_u128(602);
    let post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(600),
        "channel_id": Uuid::from_u128(20),
        "user_id": Uuid::from_u128(30),
        "message": format!(
            "Other https://other.kchat.infomaniak.com/other/pl/{other_id} \
             bad https://acme.kchat.infomaniak.com/acme/pl/not-a-uuid \
             extra https://acme.kchat.infomaniak.com/acme/pl/{valid_id}/extra \
             http http://acme.kchat.infomaniak.com/acme/pl/{other_id} \
             ok https://acme.kchat.infomaniak.com/acme/pl/{valid_id}"
        ),
        "create_at": 1_700_000_000_000_u64
    }))?;

    let targets = extract_permalink_targets(&post, "acme");
    assert_eq!(
        targets,
        vec![PermalinkTarget::PostId {
            post_id: valid_id,
            url: format!("https://acme.kchat.infomaniak.com/acme/pl/{valid_id}"),
        }]
    );
    Ok(())
}

fn make_file(name: &str, mime_type: Option<&str>) -> FileInfo {
    FileInfo {
        id: "f-1".to_owned(),
        name: name.to_owned(),
        extension: None,
        size: Some(128),
        mime_type: mime_type.map(str::to_owned),
        has_preview_image: false,
        width: None,
        height: None,
        duration: None,
        transcript: None,
        post_id: None,
        channel_id: None,
        user_id: None,
        create_at: 0,
    }
}

#[test]
fn is_text_file_recognizes_code_config_svg_extensionless_and_rejects_binaries() {
    for (name, mime) in [
        ("main.rs", Some("application/octet-stream")),
        ("app.tsx", None),
        ("index.mjs", None),
        ("settings.jsonc", None),
        ("Cargo.toml", Some("application/toml")),
        ("deploy.sh", Some("application/x-sh")),
        ("schema.sql", None),
        ("style.scss", None),
        ("flake.nix", None),
        ("changes.diff", None),
        ("logo.svg", None),
        ("vector.bin", Some("image/svg+xml")),
        ("config.bin", Some("application/x-yaml; charset=utf-8")),
        ("script.bin", Some("application/javascript")),
        ("notes.bin", Some("text/plain; charset=utf-8")),
        ("Dockerfile", None),
        ("Makefile", Some("application/octet-stream")),
        (".env", None),
    ] {
        assert!(
            is_text_file(&make_file(name, mime)),
            "expected {name} ({mime:?}) to be recognized as text"
        );
    }

    for (name, mime) in [
        ("photo.png", Some("image/png")),
        ("report.pdf", Some("application/pdf")),
        ("archive.bin", Some("application/octet-stream")),
        ("README", Some("application/octet-stream")),
    ] {
        assert!(
            !is_text_file(&make_file(name, mime)),
            "expected {name} ({mime:?}) not to be recognized as text"
        );
    }
}

#[test]
fn is_image_file_recognizes_png_jpeg_gif_and_webp() {
    for (name, mime) in [
        ("photo.png", Some("image/png")),
        ("photo.JPG", None),
        ("anim.gif", Some("image/gif")),
        ("sticker.webp", None),
        ("sticker.bin", Some("image/webp")),
        ("sticker.bin", Some("image/webp; charset=binary")),
        ("banner.WEBP", Some("application/octet-stream")),
    ] {
        assert!(
            is_image_file(&make_file(name, mime)),
            "expected {name} ({mime:?}) to be recognized as image"
        );
    }

    for (name, mime) in [
        ("logo.svg", Some("image/svg+xml")),
        ("report.pdf", Some("application/pdf")),
        ("notes.txt", Some("text/plain")),
    ] {
        assert!(
            !is_image_file(&make_file(name, mime)),
            "expected {name} ({mime:?}) not to be recognized as raster image"
        );
    }
}
