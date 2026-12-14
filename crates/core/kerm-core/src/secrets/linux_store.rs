//! Linux Secret Service credential store built on `secret-service` 6.0 (`zbus` 6, pure Rust).

use std::{any::Any, collections::HashMap, sync::Arc};

use keyring_core::{
    Credential, CredentialPersistence, Entry, Error as KeyringError, Result as KeyringResult,
    api::{CredentialApi, CredentialStoreApi},
};
use secret_service::{EncryptionType, Error as SsError, SecretService};

/// Linux D-Bus Secret Service credential store implementing `keyring-core`.
#[derive(Debug)]
pub(super) struct LinuxSecretServiceStore;

impl LinuxSecretServiceStore {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self)
    }
}

impl CredentialStoreApi for LinuxSecretServiceStore {
    fn vendor(&self) -> String {
        "kerm-linux-secret-service".to_owned()
    }

    fn id(&self) -> String {
        "secret-service-6".to_owned()
    }

    fn build(
        &self,
        service: &str,
        user: &str,
        _modifiers: Option<&HashMap<&str, &str>>,
    ) -> KeyringResult<Entry> {
        let cred: Arc<Credential> = Arc::new(LinuxSecretCredential {
            service: service.to_owned(),
            user: user.to_owned(),
        });
        Ok(Entry::new_with_credential(cred))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn persistence(&self) -> CredentialPersistence {
        CredentialPersistence::UntilDelete
    }
}

#[derive(Debug)]
struct LinuxSecretCredential {
    service: String,
    user: String,
}

impl CredentialApi for LinuxSecretCredential {
    fn set_secret(&self, secret: &[u8]) -> KeyringResult<()> {
        let (service, user, bytes) = (self.service.clone(), self.user.clone(), secret.to_vec());
        run_async(async move { store_secret(&service, &user, &bytes).await })
    }

    fn get_secret(&self) -> KeyringResult<Vec<u8>> {
        let (service, user) = (self.service.clone(), self.user.clone());
        run_async(async move { load_secret(&service, &user).await })
    }

    fn delete_credential(&self) -> KeyringResult<()> {
        let (service, user) = (self.service.clone(), self.user.clone());
        run_async(async move { delete_secret(&service, &user).await })
    }

    fn get_credential(&self) -> KeyringResult<Option<Arc<Credential>>> {
        self.get_secret().map(|_| None)
    }

    fn get_specifiers(&self) -> Option<(String, String)> {
        Some((self.service.clone(), self.user.clone()))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

async fn store_secret(service: &str, user: &str, bytes: &[u8]) -> KeyringResult<()> {
    let ss = connect_secret_service().await?;
    let collection = open_default_collection(&ss).await?;
    let label = format!("keyring:{user}@{service}");
    let attrs = item_attrs(service, user);
    let _item = collection
        .create_item(&label, attrs, bytes, true, "text/plain")
        .await
        .map_err(map_ss_error)?;
    Ok(())
}

async fn load_secret(service: &str, user: &str) -> KeyringResult<Vec<u8>> {
    let ss = connect_secret_service().await?;
    let collection = open_default_collection(&ss).await?;
    let items = collection
        .search_items(item_attrs(service, user))
        .await
        .map_err(map_ss_error)?;
    let item = items.into_iter().next().ok_or(KeyringError::NoEntry)?;
    if item.is_locked().await.map_err(map_ss_error)? {
        item.unlock().await.map_err(map_ss_error)?;
    }
    item.get_secret().await.map_err(map_ss_error)
}

async fn delete_secret(service: &str, user: &str) -> KeyringResult<()> {
    let ss = connect_secret_service().await?;
    let collection = open_default_collection(&ss).await?;
    let items = collection
        .search_items(item_attrs(service, user))
        .await
        .map_err(map_ss_error)?;
    if items.is_empty() {
        return Err(KeyringError::NoEntry);
    }
    for item in items {
        item.delete().await.map_err(map_ss_error)?;
    }
    Ok(())
}

fn item_attrs<'a>(service: &'a str, user: &'a str) -> HashMap<&'a str, &'a str> {
    HashMap::from([("service", service), ("username", user)])
}

async fn connect_secret_service() -> KeyringResult<SecretService<'static>> {
    SecretService::connect(EncryptionType::Dh)
        .await
        .map_err(map_ss_error)
}

async fn open_default_collection<'a>(
    ss: &'a SecretService<'_>,
) -> KeyringResult<secret_service::Collection<'a>> {
    let collection = ss.get_default_collection().await.map_err(|err| match err {
        SsError::NoResult => KeyringError::NoDefaultStore,
        other => map_ss_error(other),
    })?;
    if collection.is_locked().await.map_err(map_ss_error)? {
        collection.unlock().await.map_err(map_ss_error)?;
    }
    Ok(collection)
}

/// Runs an async Secret Service future safely from both sync contexts and inside a Tokio runtime.
fn run_async<F, T>(fut: F) -> KeyringResult<T>
where
    F: Future<Output = KeyringResult<T>> + Send + 'static,
    T: Send + 'static,
{
    if tokio::runtime::Handle::try_current().is_ok() {
        return std::thread::spawn(move || run_on_current_thread_rt(fut))
            .join()
            .map_err(|_| {
                KeyringError::PlatformFailure(Box::new(std::io::Error::other(
                    "secret-service worker thread panicked",
                )))
            })?;
    }
    run_on_current_thread_rt(fut)
}

fn run_on_current_thread_rt<F, T>(fut: F) -> KeyringResult<T>
where
    F: Future<Output = KeyringResult<T>>,
{
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| KeyringError::PlatformFailure(Box::new(err)))?;
    rt.block_on(fut)
}

fn map_ss_error(err: SsError) -> KeyringError {
    match err {
        SsError::NoResult => KeyringError::NoEntry,
        SsError::Locked | SsError::Prompt | SsError::PromptDisconnected | SsError::Unavailable => {
            KeyringError::NoStorageAccess(Box::new(err))
        }
        other => KeyringError::PlatformFailure(Box::new(other)),
    }
}
