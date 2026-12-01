//! Seal desktop credentials with a per-profile AES-GCM key kept by the
//! desktop Secret Service. A locked or unavailable keyring never causes a
//! plaintext fallback. Opening a local board does not require a keyring.

use std::path::Path;
use std::sync::OnceLock;

use super::{Scheme, random_bytes, win::FixedKey};

pub(super) struct DesktopKey {
    profile: String,
    key: OnceLock<Option<FixedKey>>,
}

impl DesktopKey {
    pub(super) fn new(data: &Path) -> Self {
        Self {
            profile: crate::instance::lock_name(&data.canonicalize().unwrap_or_else(|_| data.to_owned())),
            key: OnceLock::new(),
        }
    }

    fn key(&self) -> Option<&FixedKey> {
        self.key.get_or_init(|| smol::block_on(self.load())).as_ref()
    }

    async fn load(&self) -> Option<FixedKey> {
        let keyring = oo7::Keyring::new().await.ok()?;
        keyring.unlock().await.ok()?;
        let attrs = [("application", crate::app::APP_ID), ("profile", self.profile.as_str())];
        let items = keyring.search_items(&attrs).await.ok()?;
        if let Some(item) = items.first() {
            item.unlock().await.ok()?;
            let secret = item.secret().await.ok()?;
            return Some(FixedKey(secret.as_bytes().try_into().ok()?));
        }
        let bytes = random_bytes::<32>()?;
        keyring
            .create_item("Nodus Safe Storage", &attrs, bytes.as_slice(), false)
            .await
            .ok()?;
        Some(FixedKey(bytes))
    }
}

impl Scheme for DesktopKey {
    fn available(&self) -> bool {
        self.key().is_some()
    }
    fn encrypt(&self, plaintext: &[u8]) -> Option<Vec<u8>> {
        self.key()?.encrypt(plaintext)
    }
    fn decrypt(&self, ciphertext: &[u8]) -> Option<Vec<u8>> {
        self.key()?.decrypt(ciphertext)
    }
}
