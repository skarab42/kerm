//! File upload REST endpoints on [`KchatClient`].

use std::time::Duration;

use reqwest::multipart::{Form, Part};
use uuid::Uuid;

use super::KchatClient;
use crate::{
    ApiError, Subdomain, models::post::FileUploadResponse, validation::validate_non_empty,
};

/// Extended request timeout for file uploads and downloads.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);

impl KchatClient {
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

    /// Downloads raw file bytes (`GET /api/v4/files/:fileId`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `file_id` is empty or contains path separators,
    /// or [`ApiError`] on transport or HTTP status failure.
    pub async fn download_file(
        &self,
        subdomain: &Subdomain,
        file_id: &str,
    ) -> Result<Vec<u8>, ApiError> {
        validate_non_empty("file_id", file_id)?;
        if file_id.contains(['/', '\\', '?', '#', '.']) {
            return Err(ApiError::InvalidInput {
                field: "file_id",
                reason: "file_id contains invalid characters".to_owned(),
            });
        }
        let path = format!("/api/v4/files/{file_id}");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_bytes(self.http.get(url).timeout(TRANSFER_TIMEOUT))
            .await
    }
}
