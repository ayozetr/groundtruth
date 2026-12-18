//! EVO's data files are Protobuf messages. Their schemas are compiled into the SDK editor (and the
//! game) as standard serialised `FileDescriptorProto`s; this reads them from the user's own
//! install at run time, so Groundtruth never ships Kunos' schemas.

use anyhow::{Context, Result, ensure};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage, MessageDescriptor};
use prost_types::{FileDescriptorProto, FileDescriptorSet};
use std::collections::BTreeMap;
use std::path::Path;

/// The schemas found in a program.
pub struct Schemas {
    pub pool: DescriptorPool,
}

/// Every serialised `FileDescriptorProto` in `bytes`: each starts with its name field (tag 0x0A,
/// a one-byte length, `<name>.proto`), and runs as far as its fields stay valid.
pub fn find_descriptors(bytes: &[u8]) -> Vec<FileDescriptorProto> {
    let mut found: BTreeMap<String, FileDescriptorProto> = BTreeMap::new();
    let ext = b".proto";
    let mut i = 0;
    while let Some(off) = find(&bytes[i..], ext) {
        let end_name = i + off + ext.len();
        i = end_name;
        // Walk back over the name's characters to its length byte and the 0x0A tag.
        let mut start = end_name - ext.len();
        while start > 0 && is_name_char(bytes[start - 1]) && end_name - start < 128 {
            start -= 1;
        }
        // The length byte must match; names may have been preceded by name-like bytes.
        let mut found_here = None;
        for s in start..end_name - ext.len() {
            let len = end_name - s;
            if s >= 2 && bytes[s - 2] == 0x0A && bytes[s - 1] as usize == len {
                found_here = Some(s - 2);
                break;
            }
        }
        let Some(at) = found_here else { continue };
        let end = fields_end(bytes, at);
        if let Ok(fd) = FileDescriptorProto::decode(&bytes[at..end])
            && fd.name().ends_with(".proto")
            && (!fd.message_type.is_empty() || !fd.enum_type.is_empty())
        {
            found.entry(fd.name().to_string()).or_insert(fd);
        }
    }
    found.into_values().collect()
}

fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b'\\' | b'-')
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Where the run of plausible `FileDescriptorProto` fields starting at `at` ends.
fn fields_end(b: &[u8], at: usize) -> usize {
    let mut p = at;
    let limit = (at + (4 << 20)).min(b.len());
    loop {
        let start = p;
        let Some((tag, n)) = varint(&b[p..limit]) else {
            return start;
        };
        p += n;
        let (field, wire) = (tag >> 3, tag & 7);
        // FileDescriptorProto's fields are 1 to 14.
        if !(1..=14).contains(&field) {
            return start;
        }
        match wire {
            0 => match varint(&b[p..limit]) {
                Some((_, n)) => p += n,
                None => return start,
            },
            2 => match varint(&b[p..limit]) {
                Some((len, n)) if p + n + len as usize <= limit => p += n + len as usize,
                _ => return start,
            },
            _ => return start,
        }
    }
}

fn varint(b: &[u8]) -> Option<(u64, usize)> {
    let mut v = 0u64;
    for (k, &byte) in b.iter().take(10).enumerate() {
        v |= ((byte & 0x7F) as u64) << (7 * k);
        if byte & 0x80 == 0 {
            return Some((v, k + 1));
        }
    }
    None
}

impl Schemas {
    /// Schemas from a program on disk (the SDK editor or the game).
    pub fn from_program(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let files = find_descriptors(&bytes);
        ensure!(!files.is_empty(), "no schemas found in {}", path.display());
        Self::from_files(files)
    }

    pub fn from_files(files: Vec<FileDescriptorProto>) -> Result<Self> {
        let pool = DescriptorPool::from_file_descriptor_set(FileDescriptorSet { file: files })
            .context("putting the schemas together")?;
        Ok(Self { pool })
    }

    pub fn message(&self, name: &str) -> Result<MessageDescriptor> {
        self.pool
            .get_message_by_name(name)
            .with_context(|| format!("no message {name} in the schemas"))
    }

    pub fn decode(&self, name: &str, bytes: &[u8]) -> Result<DynamicMessage> {
        DynamicMessage::decode(self.message(name)?, bytes).with_context(|| format!("decoding a {name}"))
    }

    /// A message from its JSON form (field names as in the schema or in JSON's camelCase).
    pub fn encode(&self, name: &str, json: serde_json::Value) -> Result<Vec<u8>> {
        let msg =
            DynamicMessage::deserialize(self.message(name)?, json).with_context(|| format!("building a {name}"))?;
        Ok(msg.encode_to_vec())
    }

    /// A message as JSON, for study.
    pub fn to_json(&self, name: &str, bytes: &[u8]) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(self.decode(name, bytes)?)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost_types::{DescriptorProto, FieldDescriptorProto, field_descriptor_proto::Type};

    /// A schema embedded in arbitrary bytes, as a compiler would leave it, is found and usable.
    #[test]
    fn finds_an_embedded_schema() {
        let fd = FileDescriptorProto {
            name: Some("track.proto".into()),
            syntax: Some("proto3".into()),
            message_type: vec![DescriptorProto {
                name: Some("TrackData".into()),
                field: vec![FieldDescriptorProto {
                    name: Some("name".into()),
                    number: Some(1),
                    r#type: Some(Type::String as i32),
                    label: Some(1),
                    json_name: Some("name".into()),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut program = b"\x00\x13garbage track.proto\x00\xff".to_vec();
        program.extend(fd.encode_to_vec());
        program.extend(b"\x00\x00more code");
        let files = find_descriptors(&program);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0], fd);
        let s = Schemas::from_files(files).unwrap();
        let mut msg = DynamicMessage::new(s.message("TrackData").unwrap());
        msg.set_field_by_name("name", prost_reflect::Value::String("gt".into()));
        let json = s.to_json("TrackData", &msg.encode_to_vec()).unwrap();
        assert_eq!(json["name"], "gt");
    }

    /// The installed SDK editor, when GT_TEST_EVO_EDITOR points at it.
    #[test]
    fn reads_the_sdk_schemas() {
        let Some(path) = std::env::var_os("GT_TEST_EVO_EDITOR") else {
            return;
        };
        let s = Schemas::from_program(Path::new(&path)).unwrap();
        for m in ["TrackData", "SceneData", "AISplineData", "TableData", "MeshData"] {
            assert!(s.message(m).is_ok(), "{m}");
        }
    }
}
