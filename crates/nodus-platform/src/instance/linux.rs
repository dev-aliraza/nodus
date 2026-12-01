//! Serialize desktop writers to the data directory. A second launch wakes
//! the first window. The server uses the same file lock for its store.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::{DirBuilderExt as _, FileTypeExt as _, OpenOptionsExt as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::Instance;

pub(super) fn acquire(data: &Path) -> io::Result<Instance> {
    DirBuilder::new().mode(0o700).recursive(true).create(data)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(data.join("serve.lock"))?;
    // Keep even a long XDG_CONFIG_HOME within sockaddr_un's path length.
    let directory = File::open(data)?;
    let socket = PathBuf::from(format!("/proc/self/fd/{}/desktop.sock", directory.as_raw_fd()));
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            for _ in 0..10 {
                if UnixStream::connect(&socket).is_ok() {
                    return Ok(Instance::Second);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            return Err(io::Error::other(format!(
                "Another Nodus process is using {}",
                data.display()
            )));
        }
        Err(std::fs::TryLockError::Error(err)) => return Err(err),
    }
    match socket.symlink_metadata() {
        Ok(meta) if meta.file_type().is_socket() => std::fs::remove_file(&socket)?,
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Ok(_) => return Err(io::Error::other("desktop.sock already exists and is not a socket")),
        Err(err) => return Err(err),
    }
    let listener = UnixListener::bind(socket)?;
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("nodus-instance".into())
        .spawn(move || {
            let _lock = lock;
            for stream in listener.incoming() {
                match stream {
                    Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                    Ok(_) if tx.send(()).is_ok() => {}
                    _ => break,
                }
            }
        })?;
    Ok(Instance::First(Some(rx)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_launch_shows_the_existing_window_even_under_a_long_path() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("d".repeat(120));
        let Instance::First(Some(mut launches)) = acquire(&data).unwrap() else {
            panic!("first launch")
        };
        assert!(matches!(acquire(&data), Ok(Instance::Second)));
        assert_eq!(launches.blocking_recv(), Some(()));
    }
}
