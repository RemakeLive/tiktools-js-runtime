//! Canonical plugin-root containment, extension probing and file URL handling.
use super::{fs, HostShared, Path, PathBuf, EXTENSIONS};

pub(super) fn contained(shared: &HostShared, path: &Path, spec: &str) -> Result<PathBuf, String> {
    let canonical = fs::canonicalize(path)
        .map_err(|_| format!("Cannot find module `{spec}` ({})", path.display()))?;
    if !canonical.starts_with(&shared.root) {
        return Err(format!("module `{spec}` escapes the plugin directory"));
    }
    Ok(canonical)
}

/// Resolves a path to a file: exact file, extension probing, then a
/// directory (`package.json` main, then `index`).
pub(super) fn resolve_path(base: &Path) -> Result<PathBuf, String> {
    if base.is_file() {
        return Ok(base.to_owned());
    }
    for ext in EXTENSIONS {
        let mut probe = base.as_os_str().to_owned();
        probe.push(format!(".{ext}"));
        let probe = PathBuf::from(probe);
        if probe.is_file() {
            return Ok(probe);
        }
    }
    if base.is_dir() {
        return resolve_directory(base);
    }
    Err(format!("Cannot find module `{}`", base.display()))
}

pub(super) fn resolve_directory(dir: &Path) -> Result<PathBuf, String> {
    if let Some(package) = read_package_json(&dir.join("package.json")) {
        if let Some(main) = package.get("main").and_then(serde_json::Value::as_str) {
            // `main` pointing at its own directory would recurse forever.
            let target = dir.join(main);
            if target != dir {
                if let Ok(found) = resolve_path(&target) {
                    return Ok(found);
                }
            }
        }
    }
    for ext in EXTENSIONS {
        let index = dir.join(format!("index.{ext}"));
        if index.is_file() {
            return Ok(index);
        }
    }
    Err(format!("Cannot find module `{}`", dir.display()))
}

pub(super) fn read_package_json(path: &Path) -> Option<serde_json::Value> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[cfg(unix)]
fn path_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().as_bytes().to_vec()
}

#[cfg(unix)]
fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(&bytes))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
}

/// Lossy display form of a path handed to guest code, interned so handing
/// the same string back to the host recovers the original bytes. Ordinary
/// UTF-8 paths are unaffected because their display form is already exact.
pub(super) fn intern_lossy(shared: &HostShared, path: &Path) -> String {
    let lossy = path.to_string_lossy().into_owned();
    shared
        .lossy_paths
        .borrow_mut()
        .insert(lossy.clone(), path.to_owned());
    lossy
}

/// Original byte-exact path behind an interned lossy string, when the value
/// is one the host previously handed out.
pub(super) fn lookup_lossy(shared: &HostShared, value: &str) -> Option<PathBuf> {
    shared.lossy_paths.borrow().get(value).cloned()
}

pub(crate) fn file_url(path: &Path) -> String {
    let mut url = String::from("file://");
    for byte in path_bytes(path) {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => {
                url.push(byte as char);
            }
            other => url.push_str(&format!("%{other:02X}")),
        }
    }
    url
}

pub(super) fn path_from_url_or_path(value: &str) -> PathBuf {
    let Some(rest) = value.strip_prefix("file://") else {
        return PathBuf::from(value);
    };
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 3 <= bytes.len() {
            let decoded = std::str::from_utf8(&bytes[index + 1..index + 3])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok());
            if let Some(byte) = decoded {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    path_from_bytes(out)
}

pub(super) fn base_dir_of(shared: &HostShared, base: &str) -> PathBuf {
    let path = path_from_url_or_path(base);
    if path.is_absolute() {
        path.parent()
            .map_or_else(|| shared.root.clone(), Path::to_owned)
    } else {
        shared.root.clone()
    }
}
