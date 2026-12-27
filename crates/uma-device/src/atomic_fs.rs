//! OS-atomic file replacement helpers outside the pure `uma-core` domain crate.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn read_text_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))
}

pub fn write_file_atomic(path: &Path, body: &str) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("curren-studio.config.json");

    let (tmp, mut file) = loop {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = path.with_file_name(format!("{file_name}.tmp.{}.{seq}", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(f) => break (candidate, f),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(format!("create {}: {err}", candidate.display())),
        }
    };

    if let Err(err) = file.write_all(body.as_bytes()).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(format!("write {}: {err}", tmp.display()));
    }
    drop(file);

    replace_preserving_dest(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        format!("atomic replace {} failed: {err}", path.display())
    })
}

#[cfg(windows)]
fn replace_preserving_dest(src: &Path, dst: &Path) -> io::Result<()> {
    use std::iter::once;
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(
            lp_existing_file_name: *const u16,
            lp_new_file_name: *const u16,
            dw_flags: u32,
        ) -> i32;
    }

    let src_w: Vec<u16> = src.as_os_str().encode_wide().chain(once(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(once(0)).collect();
    // SAFETY: both buffers are valid NUL-terminated UTF-16 strings for this call.
    let ok = unsafe {
        MoveFileExW(
            src_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
fn replace_preserving_dest(src: &Path, dst: &Path) -> io::Result<()> {
    fs::rename(src, dst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrd};

    #[test]
    fn concurrent_atomic_writes_never_delete_or_corrupt_destination() {
        let dir = std::env::temp_dir().join(format!("uma_atomic_fs_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("config.json");
        write_file_atomic(&target, r#"{"seq":0}"#).unwrap();

        let shared_target = Arc::new(target.clone());
        let successes = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for tid in 0..4u32 {
            let p = Arc::clone(&shared_target);
            let ok_cnt = Arc::clone(&successes);
            handles.push(std::thread::spawn(move || {
                for step in 0..8u32 {
                    let payload = format!(r#"{{"tid":{tid},"step":{step}}}"#);
                    if write_file_atomic(&p, &payload).is_ok() {
                        ok_cnt.fetch_add(1, AtomicOrd::Relaxed);
                    }
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert!(successes.load(AtomicOrd::Relaxed) >= 1);
        let final_body = read_text_file(&target).unwrap();
        assert!(serde_json::from_str::<serde_json::Value>(&final_body).is_ok());

        let blocked_dir = dir.join("existing_dir");
        fs::create_dir_all(&blocked_dir).unwrap();
        fs::write(blocked_dir.join("keep.txt"), b"ok").unwrap();
        assert!(write_file_atomic(&blocked_dir, "bad").is_err());
        assert!(blocked_dir.join("keep.txt").is_file());
        assert_eq!(
            fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
                .count(),
            0
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
