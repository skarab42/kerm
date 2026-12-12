//! Canonical `rustls` `CryptoProvider` policy for the `kerm` workspace.

/// Returns the workspace-standard `rustls` `CryptoProvider` (`ring`).
#[must_use]
pub fn default_crypto_provider() -> rustls::crypto::CryptoProvider {
    #[expect(
        deprecated,
        reason = "ring provider avoids aws-lc-rs C/NASM build requirements on Windows MSVC"
    )]
    rustls::crypto::ring::default_provider()
}

/// Idempotently installs the workspace-standard `rustls` `CryptoProvider` as the process default.
pub fn ensure_rustls_provider() {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "install_default returns Err if a default provider is already installed"
    )]
    let _ = default_crypto_provider().install_default();
}

#[cfg(test)]
mod tests {
    use super::ensure_rustls_provider;

    #[test]
    fn installs_default_rustls_crypto_provider_idempotently() {
        ensure_rustls_provider();
        ensure_rustls_provider();
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    }
}
