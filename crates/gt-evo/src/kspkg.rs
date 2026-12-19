//! EVO's `.kspkg` package: file payloads one after another, then a fixed 64 MiB file table at the
//! end. Payloads (except `.texturemips`) and the table are XOR-ed with a repeating 8-byte key. The
//! layout was described by ac2evo-converter (MIT) and checked against the SDK's own `sdk.kspkg`.

use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

const KEY: u64 = 0x9F97_21A9_7D11_35C1;
const TABLE_SIZE: u64 = 64 * 1024 * 1024;
const ENTRY: usize = 256;
const MAX_ENTRIES: usize = TABLE_SIZE as usize / ENTRY;
const ALIGN: u64 = 1024 * 1024;
pub const MAX_PATH: usize = 227;

/// XORs `data` in place with the key, starting at the key's first byte.
pub fn xor(data: &mut [u8]) {
    let key = KEY.to_le_bytes();
    for (i, b) in data.iter_mut().enumerate() {
        *b ^= key[i % 8];
    }
}

/// The path hash the table is sorted by: FNV-1a 64 of the lower-cased path, with backslashes, as
/// UTF-16LE (what MSVC's `std::hash<std::wstring>` gives).
pub fn path_hash(path: &str) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for unit in normalize(path).to_lowercase().encode_utf16() {
        for b in unit.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
    }
    h
}

/// Backslashes, no leading or trailing one, none doubled.
pub fn normalize(path: &str) -> String {
    path.replace('/', "\\")
        .split('\\')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\\")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub is_dir: bool,
    pub encrypted: bool,
    pub hash: u64,
    pub size: u64,
    pub offset: u64,
}

/// A package opened for reading.
pub struct Reader {
    file: File,
    len: u64,
    entries: Vec<Entry>,
}

impl Reader {
    pub fn open(path: &Path) -> Result<Self> {
        let len = std::fs::metadata(path)
            .with_context(|| format!("opening {}", path.display()))?
            .len();
        Self::open_at(path, len)
    }

    /// The package as it was when it ended at `len`: its table is the 64 MiB before that. (A
    /// package patched by [`patch`] keeps its old table there.)
    pub fn open_at(path: &Path, len: u64) -> Result<Self> {
        let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        ensure!(
            len >= TABLE_SIZE && len <= file.metadata()?.len(),
            "{} is too small to be a package",
            path.display()
        );
        file.seek(SeekFrom::Start(len - TABLE_SIZE))?;
        // Read the table a block at a time and stop at the first empty slot.
        let mut entries = Vec::new();
        let mut block = vec![0u8; ENTRY * 4096];
        let mut done = false;
        let mut read = 0u64;
        while !done && read < TABLE_SIZE {
            let n = (TABLE_SIZE - read).min(block.len() as u64) as usize;
            file.read_exact(&mut block[..n])?;
            // The key repeats every 8 bytes and blocks start on a multiple of 8.
            xor(&mut block[..n]);
            for slot in block[..n].chunks_exact(ENTRY) {
                if slot[0] == 0 {
                    done = true;
                    break;
                }
                entries.push(entry(slot)?);
            }
            read += n as u64;
        }
        Ok(Self { file, len, entries })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn find(&self, path: &str) -> Option<&Entry> {
        let want = normalize(path).to_lowercase();
        self.entries.iter().find(|e| e.path.to_lowercase() == want)
    }

    /// A file's contents, decrypted.
    pub fn read(&mut self, path: &str) -> Result<Vec<u8>> {
        let e = self
            .find(path)
            .with_context(|| format!("no {path} in the package"))?
            .clone();
        ensure!(!e.is_dir, "{path} is a folder");
        ensure!(
            e.offset
                .checked_add(e.size)
                .is_some_and(|end| end <= self.len - TABLE_SIZE),
            "{path} points outside the package"
        );
        self.file.seek(SeekFrom::Start(e.offset))?;
        let mut data = vec![0u8; e.size as usize];
        self.file.read_exact(&mut data)?;
        if e.encrypted {
            xor(&mut data);
        }
        Ok(data)
    }
}

fn entry(slot: &[u8]) -> Result<Entry> {
    let len = u16::from_le_bytes([slot[230], slot[231]]) as usize;
    if len == 0 || len > MAX_PATH {
        bail!("bad path length {len} in the file table");
    }
    let word = |at: usize| u64::from_le_bytes(slot[at..at + 8].try_into().expect("8 bytes"));
    Ok(Entry {
        path: String::from_utf8_lossy(&slot[..len]).into_owned(),
        is_dir: slot[228] == 1,
        encrypted: slot[229] == 1,
        hash: word(232),
        size: word(240),
        offset: word(248),
    })
}

/// Replaces files of a package in place without moving anything: from `original_len` (the package
/// as shipped, its table the 64 MiB before it) the new contents are written, then a copy of the
/// original table with those files pointing at them. Whatever was after `original_len` (an earlier
/// patch) goes. Every other byte stays as it was, so truncating to `original_len` undoes it
/// ([`unpatch`]). Each path must be a file already in the package. Returns the new length.
pub fn patch(path: &Path, original_len: u64, files: &[(String, Vec<u8>)]) -> Result<u64> {
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .with_context(|| format!("opening {} to write (is the game running?)", path.display()))?;
    let len = f.metadata()?.len();
    ensure!(
        original_len >= TABLE_SIZE && original_len <= len,
        "{} is shorter than it was ({len} < {original_len}): not patching it",
        path.display()
    );
    let mut table = vec![0u8; TABLE_SIZE as usize];
    f.seek(SeekFrom::Start(original_len - TABLE_SIZE))?;
    f.read_exact(&mut table)?;
    xor(&mut table);
    // Each file's slot, found before anything is written.
    let mut slots = Vec::new();
    for (p, _) in files {
        let want = normalize(p).to_lowercase();
        let k = table
            .chunks_exact(ENTRY)
            .take_while(|slot| slot[0] != 0)
            .position(|slot| entry(slot).is_ok_and(|e| !e.is_dir && e.path.to_lowercase() == want))
            .with_context(|| format!("{p} isn't a file of {}", path.display()))?;
        slots.push(k);
    }
    f.set_len(original_len)?;
    f.seek(SeekFrom::Start(original_len))?;
    let mut at = original_len;
    let mut w = BufWriter::new(&mut f);
    for ((_, data), &k) in files.iter().zip(&slots) {
        let slot = &mut table[k * ENTRY..(k + 1) * ENTRY];
        let mut bytes = data.clone();
        if slot[229] == 1 {
            xor(&mut bytes);
        }
        w.write_all(&bytes)?;
        slot[240..248].copy_from_slice(&(data.len() as u64).to_le_bytes());
        slot[248..256].copy_from_slice(&at.to_le_bytes());
        at += data.len() as u64;
    }
    let pad = ALIGN - (at % ALIGN);
    w.write_all(&vec![0u8; pad as usize])?;
    xor(&mut table);
    w.write_all(&table)?;
    w.flush()?;
    drop(w);
    f.sync_all()?;
    Ok(at + pad + TABLE_SIZE)
}

/// Undoes [`patch`]: back to `original_len`, if the package is still `patched_len` long (a
/// package of another length was replaced since, by an update, and is left alone). Returns
/// whether it was cut.
pub fn unpatch(path: &Path, original_len: u64, patched_len: u64) -> Result<bool> {
    let f = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .with_context(|| format!("opening {} to write (is the game running?)", path.display()))?;
    if f.metadata()?.len() != patched_len || original_len >= patched_len {
        return Ok(false);
    }
    f.set_len(original_len)?;
    f.sync_all()?;
    Ok(true)
}

/// A package being put together in memory, then written out.
#[derive(Default)]
pub struct Writer {
    /// Lower-cased path -> (path as given, contents).
    files: BTreeMap<String, (String, Vec<u8>)>,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, path: &str, data: Vec<u8>) -> Result<()> {
        let p = normalize(path);
        ensure!(
            !p.is_empty() && p.len() <= MAX_PATH,
            "package path {p:?} is empty or too long"
        );
        self.files.insert(p.to_lowercase(), (p, data));
        Ok(())
    }

    pub fn write(&self, out: &Path) -> Result<()> {
        // Every folder above a file is an entry of its own.
        let mut dirs = BTreeMap::new();
        for (path, _) in self.files.values() {
            let parts: Vec<&str> = path.split('\\').collect();
            for k in 1..parts.len() {
                let d = parts[..k].join("\\");
                dirs.insert(d.to_lowercase(), d);
            }
        }
        ensure!(
            self.files.len() + dirs.len() <= MAX_ENTRIES,
            "too many files for one package"
        );
        let tmp = out.with_extension("kspkg.part");
        let mut f = BufWriter::new(File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?);
        let mut entries = Vec::new();
        let mut at = 0u64;
        for (path, data) in self.files.values() {
            let encrypted = !path.to_lowercase().ends_with(".texturemips");
            let mut bytes = data.clone();
            if encrypted {
                xor(&mut bytes);
            }
            f.write_all(&bytes)?;
            entries.push(Entry {
                path: path.clone(),
                is_dir: false,
                encrypted,
                hash: path_hash(path),
                size: data.len() as u64,
                offset: at,
            });
            at += data.len() as u64;
        }
        for d in dirs.values() {
            entries.push(Entry {
                path: d.clone(),
                is_dir: true,
                encrypted: false,
                hash: path_hash(d),
                size: 0,
                offset: 0,
            });
        }
        // The SDK's packer always pads, a whole block when already aligned.
        let pad = ALIGN - (at % ALIGN);
        f.write_all(&vec![0u8; pad as usize])?;
        entries.sort_by_key(|e| e.hash);
        let mut table = vec![0u8; TABLE_SIZE as usize];
        for (k, e) in entries.iter().enumerate() {
            let slot = &mut table[k * ENTRY..(k + 1) * ENTRY];
            let name = e.path.to_lowercase();
            slot[..name.len()].copy_from_slice(name.as_bytes());
            slot[228] = e.is_dir as u8;
            slot[229] = e.encrypted as u8;
            slot[230..232].copy_from_slice(&(name.len() as u16).to_le_bytes());
            slot[232..240].copy_from_slice(&e.hash.to_le_bytes());
            slot[240..248].copy_from_slice(&e.size.to_le_bytes());
            slot[248..256].copy_from_slice(&e.offset.to_le_bytes());
        }
        xor(&mut table);
        f.write_all(&table)?;
        f.flush()?;
        drop(f);
        if let Err(e) = std::fs::rename(&tmp, out) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e).with_context(|| format!("replacing {} (is the game running?)", out.display()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_ignore_case_and_slashes() {
        assert_eq!(
            path_hash("content/Tracks/X.scene"),
            path_hash("content\\tracks\\x.scene")
        );
        // FNV-1a 64 of "a" as UTF-16LE ("a\0"): offset basis, xor 0x61, multiply, xor 0, multiply.
        let mut h: u64 = 0xCBF2_9CE4_8422_2325;
        for b in [0x61u8, 0] {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01B3);
        }
        assert_eq!(path_hash("A"), h);
    }

    #[test]
    fn a_patch_replaces_files_and_cutting_it_off_restores_the_package() {
        let dir = std::env::temp_dir().join(format!("gt-kspkg-patch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = dir.join("content.kspkg");
        let mut w = Writer::new();
        w.add("system\\tracks.table", b"official tracks".to_vec()).unwrap();
        w.add("system\\other.table", b"untouched".to_vec()).unwrap();
        w.add("content\\a.texturemips", vec![7u8; 3000]).unwrap();
        w.write(&pkg).unwrap();
        let original = std::fs::read(&pkg).unwrap();
        let len = original.len() as u64;
        let patched = patch(
            &pkg,
            len,
            &[("system/tracks.table".into(), b"ours and theirs".to_vec())],
        )
        .unwrap();
        assert_eq!(std::fs::metadata(&pkg).unwrap().len(), patched);
        let mut r = Reader::open(&pkg).unwrap();
        assert_eq!(r.read("system\\tracks.table").unwrap(), b"ours and theirs");
        assert_eq!(r.read("system\\other.table").unwrap(), b"untouched");
        assert_eq!(r.read("content\\a.texturemips").unwrap(), vec![7u8; 3000]);
        // The original is still readable where it ended.
        assert_eq!(
            Reader::open_at(&pkg, len)
                .unwrap()
                .read("system\\tracks.table")
                .unwrap(),
            b"official tracks"
        );
        // Patching again starts from the original, not on top of the last patch.
        let again = patch(&pkg, len, &[("system\\tracks.table".into(), b"v2".to_vec())]).unwrap();
        assert_eq!(again, patched, "same sizes, same length");
        assert_eq!(Reader::open(&pkg).unwrap().read("system\\tracks.table").unwrap(), b"v2");
        // A path that isn't there leaves the package as it was.
        assert!(patch(&pkg, len, &[("system\\nope.table".into(), vec![1])]).is_err());
        assert_eq!(std::fs::metadata(&pkg).unwrap().len(), again);
        // Cut back: byte for byte the original; a second cut does nothing.
        assert!(unpatch(&pkg, len, again).unwrap());
        assert_eq!(std::fs::read(&pkg).unwrap(), original);
        assert!(!unpatch(&pkg, len, again).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_package_reads_back_what_was_written() {
        let dir = std::env::temp_dir().join(format!("gt-evo-kspkg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("t.kspkg");
        let mut w = Writer::new();
        w.add("content/tracks/gt_x/gt_x.scene", b"scene bytes".to_vec())
            .unwrap();
        w.add("content\\tracks\\gt_x\\road.texturemips", vec![7; 100]).unwrap();
        w.write(&out).unwrap();
        let len = std::fs::metadata(&out).unwrap().len();
        assert_eq!((len - TABLE_SIZE) % ALIGN, 0);
        let mut r = Reader::open(&out).unwrap();
        // Two files and the three folders above them, sorted by hash.
        assert_eq!(r.entries().len(), 5);
        assert!(r.entries().windows(2).all(|w| w[0].hash < w[1].hash));
        assert!(r.entries().iter().all(|e| e.hash == path_hash(&e.path)));
        assert_eq!(r.read("content/tracks/gt_x/gt_x.scene").unwrap(), b"scene bytes");
        assert_eq!(r.read("content/tracks/gt_x/road.texturemips").unwrap(), vec![7; 100]);
        assert!(!r.find("content/tracks/gt_x/road.texturemips").unwrap().encrypted);
        assert!(r.find("content/tracks").unwrap().is_dir);
        // On disk the scene is scrambled, the texture isn't.
        let raw = std::fs::read(&out).unwrap();
        assert!(!raw.windows(11).any(|w| w == b"scene bytes"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The SDK's own package, when GT_TEST_EVO_SDK points at it: every entry's hash matches its
    /// path and the track registry reads.
    #[test]
    fn reads_the_sdk_package() {
        let Some(path) = std::env::var_os("GT_TEST_EVO_SDK") else {
            return;
        };
        let mut r = Reader::open(Path::new(&path)).unwrap();
        assert!(r.entries().len() > 1000);
        assert!(r.entries().iter().all(|e| e.hash == path_hash(&e.path)));
        assert!(!r.read("system/tracks.table").unwrap().is_empty());
    }
}
