//! Client configuration REST endpoint on [`ChatClient`].

use super::ChatClient;
use crate::{ApiError, Subdomain, models::config::ClientConfig};

impl ChatClient {
    /// Fetches public workspace client configuration (`GET /api/v4/config/client?format=old`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn get_client_config(&self, subdomain: &Subdomain) -> Result<ClientConfig, ApiError> {
        let mut url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/config/client")?;
        url.query_pairs_mut().append_pair("format", "old");
        self.send_idempotent_json(self.http.get(url)).await
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
        thread,
    };

    use crate::{BearerToken, ChatClient, HostResolver, RetryPolicy, Subdomain, Url};

    #[tokio::test]
    async fn get_client_config_requests_old_format_and_parses_max_post_size()
    -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let captured_path = Arc::new(Mutex::new(String::new()));
        let captured_bg = Arc::clone(&captured_path);

        let body = r#"{"MaxPostSize":"16383","SiteName":"kChat"}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 2048];
                if let Ok(n) = stream.read(&mut buf) {
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if let Some(path) = req
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        && let Ok(mut guard) = captured_bg.lock()
                    {
                        *guard = path.to_owned();
                    }
                    if stream.write_all(resp.as_bytes()).is_ok() {
                        drop(stream.flush());
                    }
                }
            }
        });

        let url = Url::parse(&format!("http://{addr}"))?;
        let token = BearerToken::parse("ik_config_test_token")?;
        let client =
            ChatClient::with_resolver(&token, HostResolver::with_overrides(url.clone(), url))?
                .with_retry_policy(RetryPolicy::disabled());
        let sub = Subdomain::parse("acme")?;

        let cfg = client.get_client_config(&sub).await?;
        assert_eq!(cfg.max_post_size, Some(16_383));
        let path = captured_path.lock().map_err(|_| "mutex poisoned")?.clone();
        assert_eq!(path, "/api/v4/config/client?format=old");
        Ok(())
    }
}
