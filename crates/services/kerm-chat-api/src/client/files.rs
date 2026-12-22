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

/// Hard upper bound for full file downloads (100 `MiB`).
const MAX_DOWNLOAD_BYTES: usize = 100 * 1024 * 1024;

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
}
