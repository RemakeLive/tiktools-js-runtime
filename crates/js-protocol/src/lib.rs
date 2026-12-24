//! Transport independent, versioned JS commands. No VM values cross the boundary.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
pub const ABI: u32 = 1;
pub const MAX_FRAME: usize = 40 * 1024 * 1024;

// UTF-8 paths keep the original v1 string representation. The byte object is
// emitted only for input the original representation could not serialize.
const PATH_BYTES_KEY: &str = "$pathBytes";

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn decode_hex(text: &str) -> Result<Vec<u8>, String> {
    fn nibble(byte: u8) -> Result<u8, String> {
        match byte {
            b'0'..=b'9' => Ok(byte - b'0'),
            b'a'..=b'f' => Ok(byte - b'a' + 10),
            b'A'..=b'F' => Ok(byte - b'A' + 10),
            _ => Err("path byte encoding is not hexadecimal".into()),
        }
    }
    let bytes = text.as_bytes();
    if bytes.len() % 2 != 0 {
        return Err("path byte encoding has an odd length".into());
    }
    bytes
        .chunks_exact(2)
        .map(|pair| nibble(pair[0]).and_then(|high| nibble(pair[1]).map(|low| high << 4 | low)))
        .collect()
}

#[cfg(unix)]
fn path_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(unix)]
fn path_from_bytes(bytes: Vec<u8>) -> Result<PathBuf, String> {
    use std::os::unix::ffi::OsStrExt;
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&bytes)))
}

#[cfg(not(unix))]
fn path_from_bytes(_bytes: Vec<u8>) -> Result<PathBuf, String> {
    Err("non-UTF-8 paths are not supported by this platform encoding".into())
}

struct PathRef<'a>(&'a Path);

impl Serialize for PathRef<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        if let Some(text) = self.0.to_str() {
            return serializer.serialize_str(text);
        }
        #[cfg(unix)]
        {
            use serde::ser::SerializeMap;
            let bytes = encode_hex(&path_bytes(self.0));
            let mut object = serializer.serialize_map(Some(1))?;
            object.serialize_entry(PATH_BYTES_KEY, &bytes)?;
            object.end()
        }
        #[cfg(not(unix))]
        {
            Err(serde::ser::Error::custom(
                "non-UTF-8 paths are not supported by this platform encoding",
            ))
        }
    }
}

struct PathOwned(PathBuf);

impl<'de> Deserialize<'de> for PathOwned {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_any(PathVisitor)
    }
}

struct PathVisitor;

impl<'de> serde::de::Visitor<'de> for PathVisitor {
    type Value = PathOwned;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a UTF-8 path string or encoded path bytes")
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        Ok(PathOwned(PathBuf::from(value)))
    }

    fn visit_map<A>(self, mut object: A) -> Result<Self::Value, A::Error>
    where
        A: serde::de::MapAccess<'de>,
    {
        let mut bytes = None;
        while let Some(key) = object.next_key::<String>()? {
            if key != PATH_BYTES_KEY {
                return Err(serde::de::Error::unknown_field(&key, &[PATH_BYTES_KEY]));
            }
            if bytes.is_some() {
                return Err(serde::de::Error::duplicate_field(PATH_BYTES_KEY));
            }
            let encoded = object.next_value::<String>()?;
            bytes = Some(decode_hex(&encoded).map_err(serde::de::Error::custom)?);
        }
        let bytes = bytes.ok_or_else(|| serde::de::Error::missing_field(PATH_BYTES_KEY))?;
        path_from_bytes(bytes)
            .map(PathOwned)
            .map_err(serde::de::Error::custom)
    }
}

mod path_json {
    use super::{PathOwned, PathRef};
    use serde::{Deserialize, Serialize};
    use std::path::{Path, PathBuf};

    pub(super) fn serialize<S>(path: &Path, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        PathRef(path).serialize(serializer)
    }

    pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<PathBuf, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Ok(PathOwned::deserialize(deserializer)?.0)
    }
}

mod paths_json {
    use super::{PathOwned, PathRef};
    use serde::Deserialize;
    use std::{collections::HashMap, path::PathBuf};

    pub(super) fn serialize<S>(
        paths: &HashMap<String, PathBuf>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;
        let mut object = serializer.serialize_map(Some(paths.len()))?;
        for (name, path) in paths {
            object.serialize_entry(name, &PathRef(path))?;
        }
        object.end()
    }

    pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<HashMap<String, PathBuf>, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let encoded = HashMap::<String, PathOwned>::deserialize(deserializer)?;
        Ok(encoded
            .into_iter()
            .map(|(name, path)| (name, path.0))
            .collect())
    }
}

#[derive(Serialize, Deserialize)]
pub struct Plugin {
    pub name: String,
    pub version: String,
    #[serde(with = "path_json")]
    pub directory: PathBuf,
    pub entry: String,
    #[serde(with = "paths_json")]
    pub aliases: HashMap<String, PathBuf>,
    pub events: bool,
}
#[derive(Serialize, Deserialize)]
pub enum Request {
    Validate {
        source: String,
    },
    Evaluate {
        source: String,
        event: Value,
        inputs: Value,
    },
    Scoped {
        source: String,
        event: Value,
    },
    Create(Plugin),
    Call {
        request: Value,
        context: Value,
    },
    Pump,
    Destroy,
}
#[derive(Serialize, Deserialize)]
pub enum Notification {
    Cancelled,
    Wake,
    Emit(Value),
    EmitMany(Value),
    Log(String),
    Console { level: String, text: String },
}
pub type Reply = Result<Value, String>;
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopedScriptLimits {
    pub source_bytes: usize,
    pub result_bytes: usize,
    pub max_depth: usize,
    pub max_nodes: usize,
    pub max_intents: usize,
    pub max_log_entries: usize,
    pub max_log_bytes: usize,
    pub max_log_entry_bytes: usize,
    pub memory_bytes: usize,
    pub stack_bytes: usize,
    pub wall_clock_ms: u64,
    pub max_interrupts: u32,
    pub max_pending_jobs: usize,
    pub max_concurrent_evaluations: usize,
}

/// The private approval policy serializes these same limits into its exact
/// binding. Changing an evaluator limit therefore requires fresh approval.
pub const SCOPED_SCRIPT_LIMITS: ScopedScriptLimits = ScopedScriptLimits {
    source_bytes: 128 * 1024,
    result_bytes: 256 * 1024,
    max_depth: 32,
    max_nodes: 8192,
    max_intents: 64,
    max_log_entries: 40,
    max_log_bytes: 64 * 1024,
    max_log_entry_bytes: 4096,
    memory_bytes: 64 * 1024 * 1024,
    stack_bytes: 512 * 1024,
    wall_clock_ms: 5000,
    max_interrupts: 2_000,
    max_pending_jobs: 2000,
    max_concurrent_evaluations: 4,
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn plugin(directory: PathBuf, aliases: HashMap<String, PathBuf>) -> Plugin {
        Plugin {
            name: "demo".into(),
            version: "1.0.0".into(),
            directory,
            entry: "index.js".into(),
            aliases,
            events: false,
        }
    }

    fn created(value: Value) -> Plugin {
        match serde_json::from_value::<Request>(value).unwrap() {
            Request::Create(plugin) => plugin,
            _ => panic!("expected a create request"),
        }
    }

    #[test]
    fn utf8_paths_keep_the_legacy_string_representation() {
        let aliases = HashMap::from([("native".to_string(), PathBuf::from("/tmp/native"))]);
        let value = serde_json::to_value(Request::Create(plugin(
            PathBuf::from("/tmp/plugin"),
            aliases,
        )))
        .unwrap();
        assert_eq!(value["Create"]["directory"], json!("/tmp/plugin"));
        assert_eq!(value["Create"]["aliases"]["native"], json!("/tmp/native"));
        let decoded = created(value);
        assert_eq!(decoded.directory, PathBuf::from("/tmp/plugin"));
        assert_eq!(decoded.aliases["native"], PathBuf::from("/tmp/native"));
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_unix_paths_roundtrip_without_loss() {
        use std::os::unix::ffi::OsStrExt;
        let directory = PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/plugin-\xff"));
        let alias = PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/native-\xfe"));
        let aliases = HashMap::from([("native".to_string(), alias.clone())]);
        let value =
            serde_json::to_value(Request::Create(plugin(directory.clone(), aliases))).unwrap();
        assert_eq!(
            value["Create"]["directory"],
            json!({PATH_BYTES_KEY: "2f746d702f706c7567696e2dff"})
        );
        assert_eq!(
            value["Create"]["aliases"]["native"],
            json!({PATH_BYTES_KEY: "2f746d702f6e61746976652dfe"})
        );
        let decoded = created(value);
        assert_eq!(
            decoded.directory.as_os_str().as_bytes(),
            b"/tmp/plugin-\xff"
        );
        assert_eq!(
            decoded.aliases["native"].as_os_str().as_bytes(),
            b"/tmp/native-\xfe"
        );
    }

    #[test]
    fn malformed_encoded_paths_are_rejected() {
        for encoded in [
            json!({PATH_BYTES_KEY: "abc"}),
            json!({PATH_BYTES_KEY: "zz"}),
            json!({PATH_BYTES_KEY: 1}),
            json!({"other": "00"}),
        ] {
            let value = json!({
                "Create": {
                    "name": "demo",
                    "version": "1.0.0",
                    "directory": encoded,
                    "entry": "index.js",
                    "aliases": {},
                    "events": false,
                }
            });
            assert!(serde_json::from_value::<Request>(value).is_err());
        }
    }
}
