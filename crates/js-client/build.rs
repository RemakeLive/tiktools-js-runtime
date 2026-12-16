//! Materialize a reviewed, signed release at build time. An offline cache
//! stores only content-addressed blobs. Every read is checked before use.
use minisign_verify::{PublicKey, Signature};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn verified(path: &Path, digest: &str) -> Option<Vec<u8>> {
    if fs::metadata(path).ok()?.len() > 64 * 1024 * 1024 {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    (Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
        == digest)
        .then_some(bytes)
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var_os("CARGO_FEATURE_EMBEDDED").is_none() {
        return;
    }
    for name in ["runtime.pub", "runtimes.lock", "runtimes.lock.minisig"] {
        println!("cargo:rerun-if-changed={name}");
    }
    for name in ["TIKTOOLS_JS_CACHE_DIR", "CARGO_NET_OFFLINE"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let lock = fs::read_to_string("runtimes.lock")
        .unwrap()
        .replace("\r\n", "\n");
    let key = PublicKey::from_base64(fs::read_to_string("runtime.pub").unwrap().trim()).unwrap();
    let sig = Signature::from_file(Path::new("runtimes.lock.minisig")).unwrap();
    key.verify(lock.as_bytes(), &sig, false)
        .expect("invalid runtime lock signature");
    let mut lines = lock.lines();
    let tag = lines.next().unwrap();
    let target = env::var("TARGET").unwrap();
    let [_, asset, digest] = lines
        .filter_map(|line| {
            <[&str; 3]>::try_from(line.split_ascii_whitespace().collect::<Vec<_>>()).ok()
        })
        .find(|row| row[0] == target)
        .unwrap_or_else(|| panic!("No signed TikTools JS binary for {target}"));
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let cache = env::var_os("TIKTOOLS_JS_CACHE_DIR")
        .map(PathBuf::from)
        .or_else(|| env::var_os("CARGO_HOME").map(|p| PathBuf::from(p).join("tiktools-js")))
        .unwrap_or_else(|| out.clone());
    println!("cargo:rustc-env=TIKTOOLS_JS_DIGEST={digest}");
    let path = cache.join(digest);
    let bytes = verified(&path, digest).unwrap_or_else(|| {
        assert!(
            env::var("CARGO_NET_OFFLINE").as_deref() != Ok("true"),
            "Missing verified JS cache entry {}",
            path.display()
        );
        let url = format!(
            "https://github.com/RemakeLive/tiktools-js-runtime/releases/download/{tag}/{asset}"
        );
        let tmp = out.join("download");
        let status = Command::new("curl")
            .args([
                "-q",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "-fsSL",
                "--retry",
                "3",
                "--max-time",
                "90",
                "--max-filesize",
                "67108864",
                "-o",
            ])
            .arg(&tmp)
            .arg(url)
            .status()
            .expect("curl is required to fetch the JS runtime");
        assert!(status.success(), "Unable to fetch {asset}");
        let data = verified(&tmp, digest).expect("JS runtime SHA-256 mismatch");
        fs::create_dir_all(&cache).expect("create runtime cache");
        let staging = cache.join(format!("{digest}.{}.tmp", std::process::id()));
        if let Ok(mut file) = fs::File::create_new(&staging) {
            use std::io::Write;
            file.write_all(&data).unwrap();
            drop(file);
            if fs::rename(&staging, &path).is_err() {
                let _ = fs::remove_file(&staging);
            }
        }
        fs::remove_file(tmp).unwrap();
        data
    });
    fs::write(out.join("runtime.bin"), bytes).unwrap();
}
