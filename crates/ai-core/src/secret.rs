use crate::AiError;

const SERVICE: &str = "HeapAnalyzerAI-ai";

fn entry(id: &str) -> Result<keyring::Entry, AiError> {
    keyring::Entry::new(SERVICE, id).map_err(|e| AiError::Keychain(e.to_string()))
}

pub fn set_key(id: &str, key: &str) -> Result<(), AiError> {
    entry(id)?
        .set_password(key)
        .map_err(|e| AiError::Keychain(e.to_string()))
}

pub fn get_key(id: &str) -> Result<Option<String>, AiError> {
    match entry(id)?.get_password() {
        Ok(k) => Ok(Some(k)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(AiError::Keychain(e.to_string())),
    }
}

pub fn delete_key(id: &str) -> Result<(), AiError> {
    match entry(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(AiError::Keychain(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyring::credential::{Credential, CredentialApi, CredentialBuilderApi};
    use std::{
        any::Any,
        collections::HashMap,
        sync::{Arc, Mutex},
    };

    // keyring's own mock keeps state per Entry; this one shares it so separate Entry::new calls see each other.
    type Store = Arc<Mutex<HashMap<String, Vec<u8>>>>;
    struct Cred(Store, String);
    impl CredentialApi for Cred {
        fn set_secret(&self, s: &[u8]) -> keyring::Result<()> {
            self.0.lock().unwrap().insert(self.1.clone(), s.to_vec());
            Ok(())
        }
        fn get_secret(&self) -> keyring::Result<Vec<u8>> {
            self.0
                .lock()
                .unwrap()
                .get(&self.1)
                .cloned()
                .ok_or(keyring::Error::NoEntry)
        }
        fn delete_credential(&self) -> keyring::Result<()> {
            self.0
                .lock()
                .unwrap()
                .remove(&self.1)
                .map(|_| ())
                .ok_or(keyring::Error::NoEntry)
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    }
    struct Builder(Store);
    impl CredentialBuilderApi for Builder {
        fn build(
            &self,
            _t: Option<&str>,
            service: &str,
            user: &str,
        ) -> keyring::Result<Box<Credential>> {
            Ok(Box::new(Cred(self.0.clone(), format!("{service}/{user}"))))
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    /// Without the store's cargo feature keyring silently falls back to its in-memory mock: keys vanish on exit.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn keys_go_to_the_os_store() {
        let p = keyring::default::default_credential_builder().persistence();
        assert!(matches!(
            p,
            keyring::credential::CredentialPersistence::UntilDelete
        ));
    }

    #[test]
    fn key_round_trip() {
        keyring::set_default_credential_builder(Box::new(Builder(Store::default())));
        assert_eq!(get_key("c1").unwrap(), None);
        set_key("c1", "sk-fake").unwrap();
        assert_eq!(get_key("c1").unwrap().as_deref(), Some("sk-fake"));
        delete_key("c1").unwrap();
        assert_eq!(get_key("c1").unwrap(), None);
        delete_key("c1").unwrap();
    }
}
