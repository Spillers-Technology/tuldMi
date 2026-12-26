//! Device-bound desktop history. The database is installed last during upgrade.
//! Until then the original SQLite database and pending key allow an interrupted
//! conversion to resume, authenticating each already converted clip.

use super::{LATEST_SCHEMA, device, paths};
use crate::{Error, Result};
use ogg::PacketReader;
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use rusqlite::{Connection, OpenFlags, params};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::Path;
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

const MAGIC: &[u8] = b"tuldMi\x01\0";
const KEY: &str = "tuldmi.key";
const PENDING: &str = "tuldmi.key.pending";
const MAX_CLIP: u64 = 16 * 1024 * 1024;
const OVERHEAD: u64 = MAGIC.len() as u64 + aead::NONCE_LEN as u64 + 16;
const MAX_SEALED: u64 = MAX_CLIP + OVERHEAD;

fn invalid() -> Error {
    Error::Other("Local recording could not be authenticated".into())
}

pub(super) struct AudioKey(aead::LessSafeKey);

impl AudioKey {
    pub(super) fn new(bytes: &[u8]) -> Result<Self> {
        let key =
            aead::UnboundKey::new(&aead::AES_256_GCM, bytes).map_err(|_| device::unavailable())?;
        Ok(Self(aead::LessSafeKey::new(key)))
    }

    fn seal(&self, relative: &str, mut data: Vec<u8>) -> Result<Vec<u8>> {
        if data.len() as u64 > MAX_CLIP {
            return Err(invalid());
        }
        let mut nonce = [0; aead::NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| invalid())?;
        self.0
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(relative.as_bytes()),
                &mut data,
            )
            .map_err(|_| invalid())?;
        Ok([MAGIC, &nonce, &data].concat())
    }

    fn open(&self, relative: &str, data: &mut [u8]) -> Result<Vec<u8>> {
        if !data.starts_with(MAGIC) {
            return Err(invalid());
        }
        let body = &mut data[MAGIC.len()..];
        let (iv, ciphertext) = body
            .split_at_mut_checked(aead::NONCE_LEN)
            .ok_or_else(invalid)?;
        let nonce = aead::Nonce::try_assume_unique_for_key(iv).map_err(|_| invalid())?;
        let plain = self
            .0
            .open_in_place(nonce, aead::Aad::from(relative.as_bytes()), ciphertext)
            .map_err(|_| invalid())?;
        Ok(plain.to_vec())
    }

    pub(super) fn read(&self, root: &Path, path: &Path) -> Result<Vec<u8>> {
        self.open(&paths::relative(root, path)?, &mut read_clip(path)?)
    }

    pub(super) fn write(&self, root: &Path, path: &Path, data: Vec<u8>) -> Result<u64> {
        let sealed = self.seal(&paths::relative(root, path)?, data)?;
        atomic_write(path, &sealed, false)?;
        Ok(sealed.len() as u64)
    }
}

fn read_clip(path: &Path) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?
        .take(MAX_SEALED + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_SEALED {
        return Err(invalid());
    }
    Ok(data)
}

fn sync_parent(path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(path.parent().ok_or_else(invalid)?)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn atomic_write(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    let mut file = NamedTempFile::new_in(path.parent().ok_or_else(invalid)?)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    if replace {
        file.persist(path)
    } else {
        file.persist_noclobber(path)
    }
    .map_err(|e| e.error)?;
    sync_parent(path)
}

// SQLCipher's raw-key syntax bypasses password stretching for 256 random bits.
// Never put the key into a diagnostic or trace an expanded statement.
fn raw_key(bytes: &[u8]) -> Zeroizing<String> {
    use std::fmt::Write;
    let mut key = Zeroizing::new(String::with_capacity(67));
    key.push_str("x'");
    for byte in bytes {
        write!(&mut *key, "{byte:02x}").unwrap();
    }
    key.push('\'');
    key
}

fn connect(path: &Path, key: &str, read_only: bool) -> Result<Connection> {
    let db = if read_only {
        Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?
    } else {
        Connection::open(path)?
    };
    db.pragma_update(None, "key", key)
        .map_err(|_| device::unavailable())?;
    // Ordinary SQLite silently accepts unknown pragmas. Require SQLCipher and
    // authenticate page one before changing journal mode or running migrations.
    let _: String = db.query_row("PRAGMA cipher_version", [], |row| row.get(0))?;
    db.query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))
        .map_err(|_| device::unavailable())?;
    db.pragma_update(None, "temp_store", "MEMORY")?;
    Ok(db)
}

fn has_audio_entries(root: &Path) -> Result<bool> {
    let audio = root.join("audio");
    Ok(audio.try_exists()? && fs::read_dir(audio)?.next().is_some())
}

fn file_len(path: &Path) -> Result<Option<u64>> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(Some(metadata.len())),
        Ok(_) => Err(device::unavailable()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn unlock(root: &Path, read_only: bool) -> Result<(Connection, AudioKey)> {
    let db_path = root.join("tuldmi.db");
    let key_path = root.join(KEY);
    let pending = root.join(PENDING);
    let db_len = file_len(&db_path)?;
    let empty = db_len.unwrap_or_default() == 0;
    let ready = key_path.try_exists()?;
    if (read_only && !ready) || (ready && (empty || pending.try_exists()?)) {
        return Err(device::unavailable());
    }
    // A pending key can belong to an interrupted migration. Reject a missing or
    // empty database before SQLite can reinitialize it and orphan surviving data.
    if empty
        && (has_audio_entries(root)?
            || file_len(&root.join("tuldmi.db-wal"))?.unwrap_or_default() > 0
            || file_len(&root.join("tuldmi.db-journal"))?.unwrap_or_default() > 0)
    {
        return Err(device::unavailable());
    }
    // Only inspect legacy headers before provisioning. Opening and closing a
    // second fd can release other SQLite connections' POSIX locks.
    let legacy = if !ready && db_len.unwrap_or_default() >= 16 {
        let mut file = File::open(&db_path)?;
        let mut header = [0; 16];
        file.read_exact(&mut header)?;
        &header == b"SQLite format 3\0"
    } else {
        false
    };
    let handle_path = if ready { &key_path } else { &pending };
    if !handle_path.try_exists()? {
        if db_len.is_some() && !legacy {
            return Err(device::unavailable());
        }
        atomic_write(handle_path, &device::provision()?, false)?;
    }
    if fs::metadata(handle_path)?.len() > 4096 {
        return Err(device::unavailable());
    }
    let keys = device::load(&fs::read(handle_path)?)?;
    if keys.len() != 64 {
        return Err(device::unavailable());
    }
    let sql = raw_key(&keys[..32]);
    let audio = AudioKey::new(&keys[32..])?;
    if legacy {
        migrate(root, &db_path, &sql, &audio)?;
    }
    let db = connect(&db_path, &sql, read_only)?;
    let version: u32 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    // An initialized header can still describe a blank database. Only finish
    // setting up a new profile when there are no recordings to preserve.
    if version == 0 && (ready || has_audio_entries(root)?) {
        return Err(device::unavailable());
    }
    if !ready && !legacy && (1..=LATEST_SCHEMA).contains(&version) {
        // The encrypted database was installed before the pending key was promoted.
        // Its asset lengths already include sealing overhead.
        migrate_audio(root, &audio, live_assets(&db, OVERHEAD)?).map_err(audio_upgrade_error)?;
    }
    Ok((db, audio))
}

// Promote only after even a brand-new profile has committed its schema.
pub(super) fn finish(root: &Path) -> Result<()> {
    if root.join(PENDING).try_exists()? {
        fs::rename(root.join(PENDING), root.join(KEY))?;
        sync_parent(&root.join(KEY))?;
    }
    Ok(())
}

fn migrate(root: &Path, path: &Path, key: &str, audio: &AudioKey) -> Result<()> {
    let old = Connection::open(path)?;
    // Checkpoint *all* legacy WAL frames and exclude concurrent writers before
    // export. A busy legacy reader must block conversion, never strand its WAL.
    old.pragma_update(None, "temp_store", "MEMORY")?;
    let mode: String = old.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
    if mode != "delete" {
        return Err(Error::Other(
            "Close other tuldMi processes before upgrading".into(),
        ));
    }
    old.execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT;")?;
    let version: u32 = old.pragma_query_value(None, "user_version", |r| r.get(0))?;
    // A legacy first start could commit the WAL header before creating any tables.
    // Never mistake an unversioned library or surviving recordings for a blank profile.
    if version == 0 {
        let populated: bool =
            old.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema)", [], |row| {
                row.get(0)
            })?;
        if populated || has_audio_entries(root)? {
            return Err(Error::Other("Unversioned history contains data".into()));
        }
    } else if version > LATEST_SCHEMA {
        return Err(Error::Other("Unsupported legacy history version".into()));
    }
    let target = NamedTempFile::new_in(root)?.into_temp_path();
    let name = target.to_str().ok_or_else(invalid)?;
    old.execute("ATTACH DATABASE ?1 AS encrypted KEY ?2", params![name, key])
        .map_err(|_| device::unavailable())?;
    old.query_row("SELECT sqlcipher_export('encrypted')", [], |_| Ok(()))?;
    old.execute_batch(&format!("PRAGMA encrypted.user_version={version}"))?;
    old.execute_batch("DETACH DATABASE encrypted")?;
    let live = {
        let check = connect(&target, key, false)?;
        let result: String = check.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if result != "ok" {
            return Err(Error::Other("Could not verify encrypted history".into()));
        }
        if version == 0 {
            HashMap::new()
        } else {
            upgrade_assets(&check, root)?
        }
    };
    File::options().write(true).open(&target)?.sync_all()?;
    migrate_audio(root, audio, live).map_err(audio_upgrade_error)?;
    // SQLite on Windows denies replacement while its handle is open. The app's
    // single-instance guard and setup lock still cover that platform.
    #[cfg(windows)]
    old.close().map_err(|(_, e)| e)?;
    target.persist(path).map_err(|e| e.error)?;
    #[cfg(not(windows))]
    old.close().map_err(|(_, e)| e)?;
    sync_parent(path)
}

fn upgrade_assets(check: &Connection, root: &Path) -> Result<HashMap<String, u64>> {
    // A legacy crash could leave the final filename on disk with the old
    // temporary name still in the row. Repair only those, before sealing.
    super::repair_legacy_names(check, root)?;
    // Reject unexpected asset locations instead of silently leaving a live
    // recording outside the managed tree. The export is disposable on error.
    let unsupported: bool = check.query_row(
        "SELECT EXISTS(SELECT 1 FROM audio_assets WHERE rel_path IS NOT NULL
         AND (rel_path NOT GLOB 'audio/*.ogg' OR rel_path LIKE '%/../%' OR instr(rel_path, char(92)) > 0))",
        [], |r| r.get(0))?;
    if unsupported {
        return Err(Error::Other("Unsupported legacy recording location".into()));
    }
    let live = live_assets(check, 0)?;
    check.execute(
        "UPDATE audio_assets SET bytes = bytes + ?1 WHERE rel_path IS NOT NULL AND expired_at IS NULL",
        [OVERHEAD as i64],
    )?;
    Ok(live)
}

fn live_assets(db: &Connection, overhead: u64) -> Result<HashMap<String, u64>> {
    let mut query = db.prepare(
        "SELECT rel_path, bytes FROM audio_assets WHERE rel_path IS NOT NULL AND expired_at IS NULL",
    )?;
    let mut rows = query.query([])?;
    let mut live = HashMap::new();
    while let Some(row) = rows.next()? {
        let relative: String = row.get(0)?;
        let bytes = super::read::unsigned(row, 1)?.checked_sub(overhead).ok_or_else(invalid)?;
        if !(1..=MAX_CLIP).contains(&bytes)
            || live.insert(relative, bytes).is_some_and(|previous| previous != bytes)
        {
            return Err(invalid());
        }
    }
    Ok(live)
}

fn audio_upgrade_error(error: Error) -> Error {
    Error::Other(format!(
        "Could not upgrade the audio folder. Keep the original files and pending key together. \
         Check for damaged recordings, partial files or links before retrying. {error}"
    ))
}

fn migrate_audio(root: &Path, audio: &AudioKey, mut live: HashMap<String, u64>) -> Result<()> {
    let mut dirs = vec![root.join("audio")];
    while let Some(dir) = dirs.pop() {
        match fs::symlink_metadata(&dir) {
            Ok(meta) if meta.is_dir() => (),
            Ok(_) => return Err(invalid()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                dirs.push(path);
                continue;
            }
            if !kind.is_file() {
                return Err(invalid());
            }
            let extension = path.extension().and_then(|s| s.to_str());
            if !matches!(extension, Some("ogg" | "part")) {
                continue;
            }
            let relative = paths::relative(root, &path)?;
            let expected = live.remove(&relative);
            let partial = extension == Some("part");
            let mut data = read_clip(&path)?;
            if data.starts_with(MAGIC) {
                if expected.is_some_and(|size| data.len() as u64 != size + OVERHEAD) {
                    return Err(invalid());
                }
                let opened = audio.open(&relative, &mut data)?;
                validate_legacy_clip(&opened, partial)?;
            } else {
                if expected.is_some_and(|size| data.len() as u64 != size) {
                    return Err(invalid());
                }
                validate_legacy_clip(&data, partial)?;
                let sealed = audio.seal(&relative, data)?;
                atomic_write(&path, &sealed, true)?;
            }
        }
    }
    if live.is_empty() {
        Ok(())
    } else {
        Err(Error::Other("A legacy recording is missing from the audio folder".into()))
    }
}

fn validate_legacy_clip(data: &[u8], partial: bool) -> Result<()> {
    // An abandoned .part can contain only the start of the Ogg stream. Keep
    // it protected on disk without treating its contents as a live recording.
    if partial && (data.starts_with(b"OggS") || b"OggS".starts_with(data)) {
        return Ok(());
    }
    if !data.starts_with(b"OggS") {
        return Err(invalid());
    }
    // Check the packet headers, page checksums and complete stream without
    // decoding all the samples during a potentially large upgrade.
    let mut reader = PacketReader::new(Cursor::new(data));
    let mut read_packet = || reader.read_packet().map_err(|_| invalid());
    let head = read_packet()?.ok_or_else(invalid)?;
    if head.data.len() != 19
        || !head.data.starts_with(b"OpusHead\x01\x01")
        || head.data[18] != 0
        || !head.first_in_stream()
        || !head.last_in_page()
        || head.absgp_page() != 0
    {
        return Err(invalid());
    }
    let serial = head.stream_serial();
    let tags = read_packet()?.ok_or_else(invalid)?;
    if tags.stream_serial() != serial
        || tags.data.len() < 16
        || !tags.data.starts_with(b"OpusTags")
        || tags.last_in_stream()
    {
        return Err(invalid());
    }
    loop {
        let packet = read_packet()?.ok_or_else(invalid)?;
        if packet.stream_serial() != serial || packet.data.is_empty() {
            return Err(invalid());
        }
        if packet.last_in_stream() {
            break;
        }
    }
    if read_packet()?.is_some() {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_limits_apply_to_the_plaintext_size() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("audio/large.ogg.part");
        fs::create_dir(path.parent().unwrap())?;
        let key = AudioKey::new(&[1; 32])?;
        let mut plaintext = File::create(&path)?;
        plaintext.write_all(b"OggS")?;
        plaintext.set_len(MAX_CLIP)?;
        drop(plaintext);
        migrate_audio(dir.path(), &key, HashMap::new())?;
        assert_eq!(path.metadata()?.len(), MAX_SEALED);
        assert_eq!(key.read(dir.path(), &path)?.len() as u64, MAX_CLIP);
        let excess = dir.path().join("audio/over.ogg.part");
        let mut plaintext = File::create(&excess)?;
        plaintext.write_all(b"OggS")?;
        plaintext.set_len(MAX_CLIP + 1)?;
        drop(plaintext);
        assert!(migrate_audio(dir.path(), &key, HashMap::new()).is_err());
        assert_eq!(excess.metadata()?.len(), MAX_CLIP + 1);
        Ok(())
    }
}
