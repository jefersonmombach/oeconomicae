//! Where the app remembers its sign-in between runs: one small text value (the engine stores the
//! project URL and the refresh token). A file natively, `localStorage` in the browser. This is
//! the only thing the app keeps on the device; financial data stays on the server.

use std::fmt;

use crate::StorageError;

/// Largest value read back; anything bigger is not ours.
pub const MAX_TOKEN_STORE_BYTES: usize = 64 * 1024;

/// Keeps one value between runs of the app.
pub trait TokenStore: fmt::Debug + Send + Sync {
    /// The saved value, or `None` when nothing is saved.
    fn load(&self) -> Result<Option<String>, StorageError>;
    fn save(&self, value: &str) -> Result<(), StorageError>;
    /// Forgets the saved value; nothing saved is not an error.
    fn clear(&self) -> Result<(), StorageError>;
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::FileTokenStore;
#[cfg(target_arch = "wasm32")]
pub use web::BrowserTokenStore;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::fs::{self, File, OpenOptions};
    use std::io::{ErrorKind, Read, Write};
    use std::path::PathBuf;

    use super::{MAX_TOKEN_STORE_BYTES, TokenStore};
    use crate::StorageError;

    /// A file only the current user can read (mode 0600 on Unix), replaced atomically on save.
    #[derive(Debug, Clone)]
    pub struct FileTokenStore {
        path: PathBuf,
    }

    impl FileTokenStore {
        pub fn new(path: impl Into<PathBuf>) -> Self {
            Self { path: path.into() }
        }
    }

    fn io_error(err: std::io::Error) -> StorageError {
        StorageError::Io(err.to_string())
    }

    impl TokenStore for FileTokenStore {
        fn load(&self) -> Result<Option<String>, StorageError> {
            let file = match File::open(&self.path) {
                Ok(file) => file,
                Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
                Err(err) => return Err(io_error(err)),
            };
            let mut bytes = Vec::new();
            let limit = u64::try_from(MAX_TOKEN_STORE_BYTES)
                .unwrap_or(u64::MAX)
                .saturating_add(1);
            file.take(limit).read_to_end(&mut bytes).map_err(io_error)?;
            if bytes.len() > MAX_TOKEN_STORE_BYTES {
                return Err(StorageError::Io(
                    "arquivo de sessão grande demais".to_string(),
                ));
            }
            String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| StorageError::Io("arquivo de sessão ilegível".to_string()))
        }

        fn save(&self, value: &str) -> Result<(), StorageError> {
            if let Some(dir) = self.path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
                fs::create_dir_all(dir).map_err(io_error)?;
            }
            let mut temp = self.path.clone().into_os_string();
            temp.push(".tmp");
            let temp = PathBuf::from(temp);
            let mut options = OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temp).map_err(io_error)?;
            file.write_all(value.as_bytes()).map_err(io_error)?;
            file.sync_all().map_err(io_error)?;
            drop(file);
            fs::rename(&temp, &self.path).map_err(io_error)
        }

        fn clear(&self) -> Result<(), StorageError> {
            match fs::remove_file(&self.path) {
                Err(err) if err.kind() != ErrorKind::NotFound => Err(io_error(err)),
                _ => Ok(()),
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::{MAX_TOKEN_STORE_BYTES, TokenStore};
    use crate::StorageError;

    /// One `localStorage` key of this site.
    #[derive(Debug, Clone)]
    pub struct BrowserTokenStore {
        key: String,
    }

    impl BrowserTokenStore {
        pub fn new(key: impl Into<String>) -> Self {
            Self { key: key.into() }
        }
    }

    fn storage() -> Result<web_sys::Storage, StorageError> {
        web_sys::window()
            .and_then(|window| window.local_storage().ok().flatten())
            .ok_or_else(|| StorageError::Io("armazenamento do navegador indisponível".to_string()))
    }

    fn js_error(value: wasm_bindgen::JsValue) -> StorageError {
        StorageError::Io(value.as_string().unwrap_or_else(|| format!("{value:?}")))
    }

    impl TokenStore for BrowserTokenStore {
        fn load(&self) -> Result<Option<String>, StorageError> {
            let value = storage()?.get_item(&self.key).map_err(js_error)?;
            match value {
                Some(value) if value.len() > MAX_TOKEN_STORE_BYTES => {
                    Err(StorageError::Io("sessão salva grande demais".to_string()))
                }
                value => Ok(value),
            }
        }

        fn save(&self, value: &str) -> Result<(), StorageError> {
            storage()?.set_item(&self.key, value).map_err(js_error)
        }

        fn clear(&self) -> Result<(), StorageError> {
            storage()?.remove_item(&self.key).map_err(js_error)
        }
    }
}
