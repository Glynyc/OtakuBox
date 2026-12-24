//! Cover files: `<data>/covers/` for DLsite's, `<data>/covers/custom/` for the user's own.
//! Everything here writes inside those two folders only.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};

/// Also the limit for a DLsite response.
pub const MAX_BYTES: usize = 20 * 1024 * 1024;

#[derive(Clone)]
pub struct Covers {
    dir: PathBuf,
}

/// The image's extension, from its first bytes. None: not an image we can show.
pub fn image_type(b: &[u8]) -> Option<&'static str> {
    match b {
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        [b'B', b'M', ..] => Some("bmp"),
        _ => None,
    }
}

impl Covers {
    pub fn new(data_dir: &Path) -> AppResult<Self> {
        let dir = data_dir.join("covers");
        fs::create_dir_all(dir.join("custom"))?;
        Ok(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn cached(&self, file: &str) -> PathBuf {
        self.dir.join(file)
    }

    pub fn custom(&self, file: &str) -> PathBuf {
        self.dir.join("custom").join(file)
    }

    /// Saves a downloaded cover and returns its file name.
    pub fn save_cached(&self, code: &str, bytes: &[u8]) -> AppResult<String> {
        save(&self.dir, code, bytes)
    }

    /// Copies the user's image into the data folder and returns the copy's file name. The
    /// original is only read.
    pub fn import_custom(&self, code: &str, source: &Path) -> AppResult<String> {
        if fs::metadata(source)?.len() > MAX_BYTES as u64 {
            return Err(AppError::msg("That image is larger than 20 MB."));
        }
        self.save_custom(code, &fs::read(source)?)
    }

    /// Saves a picture the user chose and returns its file name.
    pub fn save_custom(&self, code: &str, bytes: &[u8]) -> AppResult<String> {
        if bytes.len() > MAX_BYTES {
            return Err(AppError::msg("That image is larger than 20 MB."));
        }
        save(&self.dir.join("custom"), code, bytes)
    }

    pub fn delete_cached(&self, file: &str) {
        delete(&self.dir, file);
    }

    pub fn delete_custom(&self, file: &str) {
        delete(&self.dir.join("custom"), file);
    }
}

/// A new name each time, so the webview never shows an old cover from its cache.
fn save(dir: &Path, code: &str, bytes: &[u8]) -> AppResult<String> {
    if !crate::codes::is_code(code) {
        return Err(AppError::msg("Bad product code"));
    }
    let ext = image_type(bytes).ok_or_else(|| AppError::msg("That isn't a JPEG, PNG, WebP, GIF or BMP image."))?;
    let name = format!("{code}-{}.{ext}", chrono::Utc::now().timestamp_micros());
    // Write then rename, so a half-written file is never used.
    let tmp = dir.join(format!("{name}.part"));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, dir.join(&name))?;
    Ok(name)
}

/// Deletes one of our own cover files. Anything but a plain file name is ignored.
fn delete(dir: &Path, file: &str) {
    if Path::new(file).file_name().is_some_and(|n| n == file) {
        let _ = fs::remove_file(dir.join(file));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_covers_are_copied_and_deletes_stay_inside() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("mine.png");
        fs::write(&src, b"\x89PNG....").unwrap();
        let c = Covers::new(&d.path().join("data")).unwrap();
        let name = c.import_custom("RJ99000001", &src).unwrap();
        assert!(src.is_file(), "the original stays");
        assert_eq!(fs::read(c.custom(&name)).unwrap(), b"\x89PNG....");
        c.delete_custom("../../../mine.png");
        assert!(src.is_file());
        c.delete_custom(&name);
        assert!(!c.custom(&name).exists());
        fs::write(&src, b"<html>").unwrap();
        assert!(c.import_custom("RJ99000001", &src).is_err());
        assert!(c.save_cached("../x", b"\xff\xd8\xff").is_err());
    }
}
