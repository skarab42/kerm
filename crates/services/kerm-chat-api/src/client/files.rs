//! File upload REST endpoints on [`ChatClient`].

use std::time::Duration;

use reqwest::multipart::{Form, Part};
use uuid::Uuid;

use super::{ChatClient, retry::RetryMode};
use crate::{
    ApiError, Subdomain,
    models::{emoji::CustomEmoji, post::FileUploadResponse},
    validation::{validate_non_empty, validate_per_page},
};

/// Extended request timeout for file uploads and downloads.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);

/// Request timeout for proxied external image downloads (`GET /api/v4/image`).
const IMAGE_PROXY_TIMEOUT: Duration = Duration::from_secs(30);

/// Hard upper bound for full file downloads (100 `MiB`).
const MAX_DOWNLOAD_BYTES: usize = 100 * 1024 * 1024;

/// API path for the workspace external image proxy endpoint.
const IMAGE_PROXY_PATH: &str = "/api/v4/image";

impl ChatClient {
    /// Uploads a file to `channel_id` (`POST /api/v4/files`, `multipart/form-data`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `filename` is blank or `bytes` is empty,
    /// or [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn upload_file(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        filename: &str,
        bytes: Vec<u8>,
    ) -> Result<FileUploadResponse, ApiError> {
        validate_non_empty("filename", filename)?;
        if bytes.is_empty() {
            return Err(ApiError::InvalidInput {
                field: "bytes",
                reason: "file content must not be empty".to_owned(),
            });
        }

        let url = self.resolver.workspace_url(subdomain, "/api/v4/files")?;
        let part = Part::bytes(bytes).file_name(filename.to_owned());
        let form = Form::new()
            .text("channel_id", channel_id.to_string())
            .part("files", part);

        self.send_json(
            self.http
                .post(url)
                .timeout(TRANSFER_TIMEOUT)
                .multipart(form),
        )
        .await
    }

    /// Downloads raw file bytes (`GET /api/v4/files/:fileId`), bounded to 100 `MiB`.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `file_id` is invalid or the file exceeds 100 `MiB`,
    /// or [`ApiError`] on transport or HTTP status failure.
    pub async fn download_file(&self, sub: &Subdomain, file_id: &str) -> Result<Vec<u8>, ApiError> {
        let req = self.file_get_request(sub, file_id)?;
        self.send_bytes_bounded(req, MAX_DOWNLOAD_BYTES, false, RetryMode::Idempotent)
            .await
    }

    /// Streams at most `max_bytes` from `GET /api/v4/files/:fileId`, stopping early once reached.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `file_id` is invalid, or [`ApiError`] on transport
    /// or HTTP status failure.
    pub async fn download_file_prefix(
        &self,
        sub: &Subdomain,
        file_id: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, ApiError> {
        let req = self.file_get_request(sub, file_id)?;
        self.send_bytes_bounded(req, max_bytes, true, RetryMode::Idempotent)
            .await
    }

    fn file_get_request(
        &self,
        subdomain: &Subdomain,
        file_id: &str,
    ) -> Result<reqwest::RequestBuilder, ApiError> {
        let url = self.file_download_url(subdomain, file_id)?;
        Ok(self.http.get(url).timeout(TRANSFER_TIMEOUT))
    }

    fn file_download_url(
        &self,
        subdomain: &Subdomain,
        file_id: &str,
    ) -> Result<url::Url, ApiError> {
        validate_non_empty("file_id", file_id)?;
        if file_id.contains(['/', '\\', '?', '#', '.']) {
            return Err(ApiError::InvalidInput {
                field: "file_id",
                reason: "file_id contains invalid characters".to_owned(),
            });
        }
        let path = format!("/api/v4/files/{file_id}");
        self.resolver.workspace_url(subdomain, &path)
    }

    /// Lists workspace custom emojis (`GET /api/v4/emoji?page=<page>&per_page=<per_page>`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `per_page` is outside `1..=200`, or [`ApiError`]
    /// on transport, HTTP status, or JSON decoding failure.
    pub async fn list_custom_emojis(
        &self,
        subdomain: &Subdomain,
        page: u32,
        per_page: u16,
    ) -> Result<Vec<CustomEmoji>, ApiError> {
        let valid = validate_per_page(per_page)?;
        let mut url = self.resolver.workspace_url(subdomain, "/api/v4/emoji")?;
        url.query_pairs_mut()
            .append_pair("page", &page.to_string())
            .append_pair("per_page", &valid.to_string());
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Builds the workspace external image proxy URL (`GET /api/v4/image?url=<encoded>`).
    ///
    /// Rejects empty, control-character-bearing, malformed, or non-`http(s)` target URLs.
    /// If `target_url` already targets this workspace's `/api/v4/image` endpoint with a
    /// non-empty `url` query parameter, returns it as-is to prevent double-proxying.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `target_url` is not a valid `http://` or `https://`
    /// URL, or [`ApiError::InvalidUrl`] if workspace URL resolution fails.
    pub fn image_proxy_url(
        &self,
        subdomain: &Subdomain,
        target_url: &str,
    ) -> Result<url::Url, ApiError> {
        let trimmed = target_url.trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            return Err(ApiError::invalid_input(
                "target_url",
                "target_url must be a non-empty URL without control characters",
            ));
        }

        let parsed = url::Url::parse(trimmed).map_err(|_| {
            ApiError::invalid_input("target_url", "target_url is not a valid absolute URL")
        })?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(ApiError::invalid_input(
                "target_url",
                "target_url must use http:// or https:// with a host",
            ));
        }

        let mut proxy_url = self.resolver.workspace_url(subdomain, IMAGE_PROXY_PATH)?;
        if is_already_workspace_proxy_url(&parsed, &proxy_url) {
            return Ok(parsed);
        }

        proxy_url
            .query_pairs_mut()
            .append_pair("url", parsed.as_str());
        Ok(proxy_url)
    }

    /// Downloads an external image via the workspace image proxy (`GET /api/v4/image?url=...`),
    /// bounded to `max_bytes`.
    ///
    /// The `Authorization: Bearer` header is sent only to the workspace host, never to
    /// third-party origins.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `target_url` is invalid or the response exceeds
    /// `max_bytes`, or [`ApiError`] on transport or HTTP status failure.
    pub async fn download_proxied_image(
        &self,
        subdomain: &Subdomain,
        target_url: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, ApiError> {
        let url = self.image_proxy_url(subdomain, target_url)?;
        let req = self.http.get(url).timeout(IMAGE_PROXY_TIMEOUT);
        self.send_bytes_bounded(req, max_bytes, false, RetryMode::Idempotent)
            .await
    }
}

fn is_already_workspace_proxy_url(parsed: &url::Url, proxy_base: &url::Url) -> bool {
    parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.scheme() == proxy_base.scheme()
        && parsed.host_str() == proxy_base.host_str()
        && parsed.port_or_known_default() == proxy_base.port_or_known_default()
        && parsed.path() == IMAGE_PROXY_PATH
        && parsed
            .query_pairs()
            .any(|(key, value)| key == "url" && !value.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use crate::{ApiError, BearerToken, ChatClient, HostResolver, Subdomain, Url};

    #[test]
    fn image_proxy_url_encodes_target_and_guards_against_double_proxying()
    -> Result<(), Box<dyn std::error::Error>> {
        let token = BearerToken::parse("ik_test_proxy_token")?;
        let client = ChatClient::with_resolver(&token, HostResolver::production()?)?;
        let sub = Subdomain::parse("acme")?;

        let target = "https://cdn.example.com/img.png?w=640&h=480";
        let proxied = client.image_proxy_url(&sub, target)?;
        assert_eq!(proxied.scheme(), "https");
        assert_eq!(proxied.host_str(), Some("acme.kchat.infomaniak.com"));
        assert_eq!(proxied.path(), "/api/v4/image");
        let pairs: Vec<(String, String)> = proxied
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert_eq!(pairs, vec![("url".to_owned(), target.to_owned())]);

        // Passing an already-proxied URL for this workspace must not double-wrap it.
        let again = client.image_proxy_url(&sub, proxied.as_str())?;
        assert_eq!(again, proxied);

        // Userinfo-bearing workspace proxy URLs must NOT bypass wrapping verbatim.
        let with_userinfo = "https://user:pass@acme.kchat.infomaniak.com/api/v4/image?url=https%3A%2F%2Fcdn.example.com%2Fa.png";
        let wrapped_userinfo = client.image_proxy_url(&sub, with_userinfo)?;
        assert_eq!(wrapped_userinfo.username(), "");
        assert_eq!(wrapped_userinfo.password(), None);
        assert_eq!(
            wrapped_userinfo
                .query_pairs()
                .find(|(k, _)| k == "url")
                .map(|(_, v)| v.into_owned()),
            Some(with_userinfo.to_owned())
        );

        // Target URLs are normalized via `url::Url::as_str()` before query encoding.
        let normalized = client.image_proxy_url(&sub, "HTTPS://CDN.EXAMPLE.COM:443/img.png")?;
        assert_eq!(
            normalized
                .query_pairs()
                .find(|(k, _)| k == "url")
                .map(|(_, v)| v.into_owned()),
            Some("https://cdn.example.com/img.png".to_owned())
        );

        // An image proxy URL for a *different* workspace is treated as an external target.
        let other = "https://other.kchat.infomaniak.com/api/v4/image?url=https%3A%2F%2Fcdn.example.com%2Fa.png";
        let wrapped = client.image_proxy_url(&sub, other)?;
        assert_eq!(wrapped.host_str(), Some("acme.kchat.infomaniak.com"));
        assert_eq!(
            wrapped
                .query_pairs()
                .find(|(k, _)| k == "url")
                .map(|(_, v)| v.into_owned()),
            Some(other.to_owned())
        );
        Ok(())
    }

    #[test]
    fn image_proxy_url_rejects_invalid_schemes_blank_and_control_chars()
    -> Result<(), Box<dyn std::error::Error>> {
        let token = BearerToken::parse("ik_test_proxy_token")?;
        let base = Url::parse("http://127.0.0.1:8080")?;
        let client =
            ChatClient::with_resolver(&token, HostResolver::with_overrides(base.clone(), base))?;
        let sub = Subdomain::parse("acme")?;

        for bad in [
            "",
            "   ",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ftp://example.com/a.png",
            "data:image/png;base64,AAAA",
            "https://example.com/a.png\r\nX-Injected: 1",
            "https://example.com/\x00img.png",
            "not a url",
        ] {
            let err = client.image_proxy_url(&sub, bad).err();
            assert!(
                matches!(
                    err,
                    Some(ApiError::InvalidInput {
                        field: "target_url",
                        ..
                    })
                ),
                "expected InvalidInput for {bad:?}, got {err:?}"
            );
        }
        Ok(())
    }
}
