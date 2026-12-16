//! Materialize only the embedded image. Never search PATH or load an
//! unverified local replacement. Do not unload DLLs with live native hooks.
use super::FfiBackend;
#[cfg(windows)]
use std::io::Write;
use std::{fs, io, path::PathBuf};
const IMAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/runtime.bin"));

fn root() -> PathBuf {
    #[cfg(windows)]
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(dir);
    }
    #[cfg(unix)]
    if let Some(dir) = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|dir| PathBuf::from(dir).join(".cache")))
    {
        return dir;
    }
    std::env::temp_dir()
}

#[cfg(not(windows))]
fn open() -> io::Result<FfiBackend> {
    use std::os::unix::fs::PermissionsExt;
    let base = root();
    let _ = fs::create_dir_all(&base);
    let mut builder = tempfile::Builder::new();
    builder
        .prefix("tiktools-js-")
        .permissions(fs::Permissions::from_mode(0o700));
    let dir = builder.tempdir_in(&base).or_else(|_| builder.tempdir())?;
    let path = dir.path().join(libloading::library_filename("tiktools_js"));
    fs::write(&path, IMAGE)?;
    // SAFETY: a private directory contains exactly the verified bytes. Unix
    // permits removing the on-disk image while the process retains its mapping.
    unsafe { FfiBackend::load(&path) }.map_err(io::Error::other)
}

#[cfg(windows)]
fn open() -> io::Result<FfiBackend> {
    // Windows locks loaded images. Reuse one immutable copy per digest.
    let dir = root()
        .join("TikTools")
        .join("js-runtime")
        .join(env!("TIKTOOLS_JS_DIGEST"));
    fs::create_dir_all(&dir)?;
    let path = dir.join("tiktools_js.dll");
    let matches_image = || -> io::Result<bool> {
        let file = match fs::symlink_metadata(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(err),
        };
        if !file.is_file() {
            return Err(io::Error::other("unexpected JS DLL file type"));
        }
        Ok(file.len() == IMAGE.len() as u64 && fs::read(&path)? == IMAGE)
    };
    if !matches_image()? {
        let mut staging = tempfile::NamedTempFile::new_in(&dir)?;
        staging.write_all(IMAGE)?;
        // Replace stale bytes atomically. A concurrent process may already
        // have repaired and locked the correct DLL.
        if let Err(err) = staging.persist(&path) {
            if !matches_image()? {
                return Err(err.error);
            }
        }
        if !matches_image()? {
            return Err(io::Error::other("JS DLL differs from embedded image"));
        }
    }
    // SAFETY: the cached DLL matches the signed embedded bytes.
    unsafe { FfiBackend::load(&path) }.map_err(io::Error::other)
}

pub(super) fn load() -> Result<FfiBackend, String> {
    open().map_err(|err| err.to_string())
}
