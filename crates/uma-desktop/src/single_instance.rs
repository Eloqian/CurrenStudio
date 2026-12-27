use std::{fs, io, path::Path};

/// The OS releases the lock even if the UI or the browser shell terminates abruptly.
pub(super) fn acquire(dir: &Path) -> io::Result<Option<fs::File>> {
    fs::create_dir_all(dir)?;
    let file = fs::OpenOptions::new().create(true).truncate(false).read(true).write(true)
        .open(dir.join("desktop.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_instance_waits_until_owner_exits() {
        let dir = std::env::temp_dir().join(format!("curren-desktop-lock-{}", std::process::id()));
        let first = acquire(&dir).unwrap().unwrap();
        assert!(acquire(&dir).unwrap().is_none());
        drop(first);
        drop(acquire(&dir).unwrap().unwrap());
        fs::remove_file(dir.join("desktop.lock")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
