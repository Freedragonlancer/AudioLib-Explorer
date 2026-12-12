// crates/audiolib-ipc/src/macos.rs
//! User-private, data-directory-scoped local control for macOS.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt},
    path::PathBuf,
    time::Duration,
};
use tokio::{
    net::{UnixListener, UnixStream},
    sync::Semaphore,
};

fn socket_path(create: bool) -> Result<PathBuf> {
    // SAFETY: geteuid reads the caller's effective uid and takes no pointers.
    let uid = unsafe { libc::geteuid() };
    let dir = PathBuf::from(format!("/tmp/audiolib-{uid}"));
    if create
        && let Err(e) = fs::DirBuilder::new().mode(0o700).create(&dir)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    let meta = dir.symlink_metadata()?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(Error::Validation("Unsafe control socket directory".into()));
    }
    let hash = format!("{:x}", Sha256::digest(pipe_name()));
    Ok(dir.join(format!("{}.sock", &hash[..40])))
}

fn check_peer(stream: &UnixStream) -> Result<()> {
    // SAFETY: geteuid has no preconditions.
    if stream.peer_cred()?.uid() != unsafe { libc::geteuid() } {
        return Err(Error::Validation("Control socket owner mismatch".into()));
    }
    Ok(())
}

/// Start a bounded local listener; only recover an abandoned socket for this profile.
pub fn start_server(handler: Handler) -> Result<ServerGuard> {
    let path = socket_path(true)?;
    if let Ok(meta) = path.symlink_metadata() {
        if !meta.file_type().is_socket()
            || !matches!(std::os::unix::net::UnixStream::connect(&path), Err(e) if e.kind()==std::io::ErrorKind::ConnectionRefused)
        {
            return Err(Error::Validation("Control socket already in use".into()));
        }
        fs::remove_file(&path)?;
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let listener = {
        let _guard = rt.enter();
        UnixListener::bind(&path)?
    };
    let inode = path.symlink_metadata()?.ino();
    let shutdown = Arc::new(AtomicBool::new(false));
    let signal = shutdown.clone();
    std::thread::Builder::new()
        .name("audiolib-local-control".into())
        .spawn(move || {
            rt.block_on(async move {
                let slots = Arc::new(Semaphore::new(8));
                while !signal.load(Ordering::Acquire) {
                    let Ok(accepted) =
                        tokio::time::timeout(Duration::from_millis(200), listener.accept()).await
                    else {
                        continue;
                    };
                    let Ok((mut stream, _)) = accepted else { break };
                    if check_peer(&stream).is_err() {
                        continue;
                    }
                    let Ok(permit) = slots.clone().try_acquire_owned() else {
                        continue;
                    };
                    let handler = handler.clone();
                    tokio::spawn(async move {
                        let _ = tokio::time::timeout(Duration::from_secs(5), async {
                            let input = read_message(&mut stream).await?;
                            let (reply, _permit) = spawn_handler(handler, input, permit)
                                .await
                                .map_err(|_| Error::Validation("IPC handler failed".into()))?;
                            write_message(&mut stream, &reply).await
                        })
                        .await;
                    });
                }
            });
            if path
                .symlink_metadata()
                .is_ok_and(|m| m.ino() == inode && m.file_type().is_socket())
            {
                let _ = fs::remove_file(path);
            }
        })?;
    Ok(ServerGuard { shutdown })
}

/// Exchange a single length-prefixed JSON request with the current user's desktop.
pub fn request(value: Value) -> Result<Value> {
    let path = socket_path(false)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            tokio::time::timeout(Duration::from_secs(5), async {
                let mut stream = UnixStream::connect(path).await?;
                check_peer(&stream)?;
                write_message(&mut stream, &value).await?;
                read_message(&mut stream).await
            })
            .await
            .map_err(|_| Error::Validation("Desktop request timed out".into()))?
        })
}
