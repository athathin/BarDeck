//! What was copied, locked for this user of Windows: a list of copied things soon holds something private.
use crate::app::file;
use crate::snooze::Later;
use bardeck_core::stash::Stash;
use bardeck_core::store;
use bardeck_platform::util;
use std::io::{Error, Result};
use std::path::PathBuf;

fn locked() -> PathBuf {
    file("stash.dat")
}
/// The list as plain text, which is how it was kept before.
fn plain() -> PathBuf {
    file("stash.json")
}

pub fn load() -> Stash {
    let path = locked();
    if !path.exists() {
        let old: Stash = store::load(&plain());
        // Do not wait for the next thing to be copied.
        if plain().exists() {
            let _ = save(&old);
        }
        return old;
    }
    open(&path).unwrap_or_default()
}
/// Notifications that come back later are as private as what was copied.
pub fn later() -> Vec<Later> {
    open(&file("later.dat")).unwrap_or_default()
}
/// What is in a locked file. One that cannot be read is kept as `.bad`: the next save would replace it.
fn open<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Option<T> {
    // Somebody else may be reading it for a moment.
    for wait in [0, 50, 150, 400, 900] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        match std::fs::read(path) {
            Ok(b) => {
                if let Some(t) = util::unlock(&b).ok().and_then(|t| serde_json::from_slice(&t).ok()) {
                    return Some(t);
                }
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => {}
        }
    }
    let _ = std::fs::rename(path, path.with_extension("bad"));
    None
}
pub fn save_later(l: &[Later]) -> Result<()> {
    let path = file("later.dat");
    if l.is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(());
    }
    store::write_atomic(&path, &util::lock(&serde_json::to_vec(l)?).map_err(|e| Error::other(e.message()))?)
}
pub fn save(s: &Stash) -> Result<()> {
    let b = util::lock(&serde_json::to_vec(s)?).map_err(|e| Error::other(e.message()))?;
    store::write_atomic(&locked(), &b)?;
    let _ = std::fs::remove_file(plain());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn what_waits_for_later_is_not_lost() {
        let path = std::env::temp_dir().join(format!("bardeck-later-{}.dat", std::process::id()));
        let bad = path.with_extension("bad");
        // Somebody else has it open for a moment.
        std::fs::write(&path, util::lock(b"[7]").unwrap()).unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let free = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(held);
        });
        assert_eq!(open::<Vec<i32>>(&path), Some(vec![7]));
        free.join().unwrap();
        // What makes no sense is kept.
        std::fs::write(&path, b"half").unwrap();
        assert_eq!(open::<Vec<i32>>(&path), None);
        assert_eq!(std::fs::read(&bad).unwrap(), b"half");
        let _ = (std::fs::remove_file(&path), std::fs::remove_file(&bad));
        assert_eq!(open::<Vec<i32>>(&path), None);
    }
}
