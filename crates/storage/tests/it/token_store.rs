use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use oeconomicae_storage::*;

/// A fresh directory under the system temp dir, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("oeconomicae-{name}-{}-{nanos}", std::process::id()));
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_file_store_saves_loads_and_clears() {
    let dir = TempDir::new("store");
    // The parent directories do not exist yet.
    let store = FileTokenStore::new(dir.0.join("state/oeconomicae/session.json"));
    assert_eq!(store.load(), Ok(None));
    assert_eq!(store.clear(), Ok(()));

    store.save("first").unwrap();
    store.save("second").unwrap();
    assert_eq!(store.load(), Ok(Some("second".to_string())));

    store.clear().unwrap();
    assert_eq!(store.load(), Ok(None));
}

#[cfg(unix)]
#[test]
fn only_the_user_can_read_the_saved_token() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new("perms");
    let path = dir.0.join("session.json");
    FileTokenStore::new(&path).save("secret").unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn an_oversized_or_unreadable_file_is_an_error_not_a_huge_read() {
    let dir = TempDir::new("hostile");
    std::fs::create_dir_all(&dir.0).unwrap();
    let path = dir.0.join("session.json");
    std::fs::write(&path, vec![b'x'; MAX_TOKEN_STORE_BYTES + 1]).unwrap();
    assert!(matches!(
        FileTokenStore::new(&path).load(),
        Err(StorageError::Io(_))
    ));
    std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
    assert!(matches!(
        FileTokenStore::new(&path).load(),
        Err(StorageError::Io(_))
    ));
}
