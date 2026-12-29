use crate::binary_reader::{read_i32, read_osu_string, write_osu_string};
use crate::error::OsuDbError;
use byteorder::{LittleEndian, WriteBytesExt};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Single collection in `collection.db`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StableCollection {
    pub name: String,
    pub beatmap_md5s: Vec<String>,
}

/// Fully parsed `collection.db` structure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StableCollectionDatabase {
    pub version: i32,
    pub collections: Vec<StableCollection>,
}

impl Default for StableCollectionDatabase {
    fn default() -> Self {
        Self {
            version: 2025_0108,
            collections: Vec::new(),
        }
    }
}

/// Reads and parses `collection.db`.
///
/// If `check_process` is true, verifies that osu! is not running before reading.
///
/// # Errors
/// Returns `OsuDbError::OsuProcessRunning` if osu! is running, or `OsuDbError` on I/O or malformed binary.
pub fn read_stable_collections<P: AsRef<Path>>(
    path: P,
    check_process: bool,
) -> Result<StableCollectionDatabase, OsuDbError> {
    let p = path.as_ref();
    if check_process {
        let parent = p.parent().filter(|parent| !parent.as_os_str().is_empty());
        bb_fs::ensure_osu_client_not_running(
            bb_core::models::backup::ClientSourceType::Stable,
            parent,
            None,
        )?;
    }

    let mut file = File::open(p)?;
    let mut data = Vec::new();
    file.read_to_end(&mut data)?;

    parse_collection_bytes(&data)
}

/// Internal parser from in-memory byte slice.
///
/// # Errors
/// Returns `OsuDbError::MalformedBinary` or `UnexpectedEof` if binary structure is invalid.
pub fn parse_collection_bytes(data: &[u8]) -> Result<StableCollectionDatabase, OsuDbError> {
    let mut cursor = data;

    let version = read_i32(&mut cursor)?;
    let num_collections = read_i32(&mut cursor)?;

    let count = usize::try_from(num_collections.max(0))
        .map_err(|_| OsuDbError::MalformedBinary("Negative collection count".to_string()))?;
    let mut collections = Vec::with_capacity(count);

    for _ in 0..count {
        let name = read_osu_string(&mut cursor)?;
        let num_beatmaps = read_i32(&mut cursor)?;
        let map_count = usize::try_from(num_beatmaps.max(0)).map_err(|_| {
            OsuDbError::MalformedBinary("Negative beatmap count in collection".to_string())
        })?;

        let mut beatmap_md5s = Vec::with_capacity(map_count);
        for _ in 0..map_count {
            let md5 = read_osu_string(&mut cursor)?.trim().to_ascii_lowercase();
            if !md5.is_empty() {
                beatmap_md5s.push(md5);
            }
        }

        collections.push(StableCollection { name, beatmap_md5s });
    }

    Ok(StableCollectionDatabase {
        version,
        collections,
    })
}

/// Serializes collections into binary format.
///
/// # Errors
/// Returns `OsuDbError::Io` on serialization failure.
pub fn serialize_collection_db(db: &StableCollectionDatabase) -> Result<Vec<u8>, OsuDbError> {
    let mut buf = Vec::new();
    buf.write_i32::<LittleEndian>(db.version)?;

    #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
    let count = db.collections.len() as i32;
    buf.write_i32::<LittleEndian>(count)?;

    for col in &db.collections {
        write_osu_string(&mut buf, &col.name);

        #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
        let map_count = col.beatmap_md5s.len() as i32;
        buf.write_i32::<LittleEndian>(map_count)?;

        for md5 in &col.beatmap_md5s {
            write_osu_string(&mut buf, md5);
        }
    }

    Ok(buf)
}

/// Safely writes collections to `collection.db`:
/// 1. Verifies osu! is not active (if `check_process` is true).
/// 2. Creates a `.bak` backup copy if the destination file already exists.
/// 3. Serializes to binary format.
/// 4. Writes via `bb_fs::atomic_write_file`.
///
/// # Errors
/// Returns `OsuDbError` on process running, I/O, or atomic write failure.
pub fn write_stable_collections<P: AsRef<Path>>(
    path: P,
    db: &StableCollectionDatabase,
    check_process: bool,
) -> Result<(), OsuDbError> {
    let p = path.as_ref();
    if check_process {
        let parent = p.parent().filter(|parent| !parent.as_os_str().is_empty());
        bb_fs::ensure_osu_client_not_running(
            bb_core::models::backup::ClientSourceType::Stable,
            parent,
            None,
        )?;
    }

    // Create .bak backup if target already exists
    if p.exists() {
        let bak_path = p.with_extension("db.bak");
        let previous = std::fs::read(p)?;
        bb_fs::atomic_write_file(&bak_path, &previous)?;
    }

    let bytes = serialize_collection_db(db)?;
    bb_fs::atomic_write_file(p, &bytes)?;

    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_collection_roundtrip_in_memory() {
        let original = StableCollectionDatabase {
            version: 2025_0108,
            collections: vec![
                StableCollection {
                    name: "Favorites".to_string(),
                    beatmap_md5s: vec![
                        "983a6860be7943e42248d9725c9cf127".to_string(),
                        "7b0b15cc66415d40e03eaffcddf03e62".to_string(),
                    ],
                },
                StableCollection {
                    name: "Stream Practice".to_string(),
                    beatmap_md5s: vec!["8a1be45fa14ed87ae8a014ec484d484a".to_string()],
                },
            ],
        };

        let bytes = serialize_collection_db(&original).unwrap();
        let parsed = parse_collection_bytes(&bytes).unwrap();
        assert_eq!(parsed, original);
    }
}
