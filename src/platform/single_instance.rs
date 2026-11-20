use std::fs::{File, OpenOptions};
use std::io::Write;

use fs2::FileExt;

use crate::domain::errors::{err_detail, AppResult};

/// Holds the exclusive single-instance lock for the lifetime of the app.
#[derive(Debug)]
pub struct InstanceLock {
    file: File,
}

impl InstanceLock {
    pub fn acquire(path: &std::path::Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                err_detail(
                    "error.create_data_dir",
                    format!("could not create {}: {e}", parent.display()),
                )
            })?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)
            .map_err(|e| {
                err_detail(
                    "error.single_instance",
                    format!("could not open lock file {}: {e}", path.display()),
                )
            })?;

        match file.try_lock_exclusive() {
            Ok(()) => {
                let _ = file.set_len(0);
                let _ = writeln!(file, "pid={}", std::process::id());
                Ok(Self { file })
            }
            Err(_) => Err(err_detail(
                "error.single_instance",
                format!("another instance holds {}", path.display()),
            )),
        }
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// Used by tests to verify that a second acquisition fails.
pub fn probe_lock(path: &std::path::Path) -> bool {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(file) = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(path)
    else {
        return false;
    };
    match file.try_lock_exclusive() {
        Ok(()) => {
            let _ = file.unlock();
            true
        }
        Err(_) => false,
    }
}
