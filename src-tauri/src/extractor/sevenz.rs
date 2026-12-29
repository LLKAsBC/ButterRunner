use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use sevenz_rust2::{ArchiveReader, Password};

use crate::error::{AppError, AppResult};
use crate::extractor::validate_archive_entry_path;

/// Seamless `Read + Seek` view across single or split `.001` / `.002` / ... 7z volumes.
pub struct MultiVolumeReader {
    volumes: Vec<(File, u64)>, // (file, size)
    offsets: Vec<u64>,         // cumulative start offsets, len = volumes.len() + 1
    pos: u64,
    total_len: u64,
}

impl MultiVolumeReader {
    pub fn open(first_path: &Path) -> AppResult<Self> {
        let volume_paths = discover_split_volumes(first_path);
        let mut volumes = Vec::with_capacity(volume_paths.len());
        let mut offsets = Vec::with_capacity(volume_paths.len() + 1);
        let mut total = 0u64;
        offsets.push(0);

        for vp in volume_paths {
            let f = File::open(&vp)?;
            let sz = f.metadata()?.len();
            volumes.push((f, sz));
            total = total.saturating_add(sz);
            offsets.push(total);
        }

        Ok(Self {
            volumes,
            offsets,
            pos: 0,
            total_len: total,
        })
    }

    pub fn volume_count(&self) -> usize {
        self.volumes.len()
    }

    fn locate_volume(&self, pos: u64) -> Option<(usize, u64)> {
        if pos >= self.total_len || self.volumes.is_empty() {
            return None;
        }
        // Binary search for largest idx where offsets[idx] <= pos
        let idx = match self.offsets.binary_search(&pos) {
            Ok(i) => i.min(self.volumes.len() - 1),
            Err(i) => i.saturating_sub(1),
        };
        let mut cur = idx;
        while cur + 1 < self.volumes.len() && pos >= self.offsets[cur + 1] {
            cur += 1;
        }
        Some((cur, pos - self.offsets[cur]))
    }
}

impl Read for MultiVolumeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.pos >= self.total_len {
            return Ok(0);
        }
        let Some((vol_idx, local_off)) = self.locate_volume(self.pos) else {
            return Ok(0);
        };
        let (file, vol_size) = &mut self.volumes[vol_idx];
        let remaining_in_vol = vol_size.saturating_sub(local_off);
        if remaining_in_vol == 0 {
            return Ok(0);
        }
        file.seek(SeekFrom::Start(local_off))?;
        let to_read = (buf.len() as u64).min(remaining_in_vol) as usize;
        let n = file.read(&mut buf[..to_read])?;
        self.pos = self.pos.saturating_add(n as u64);
        Ok(n)
    }
}

impl Seek for MultiVolumeReader {
    fn seek(&mut self, style: SeekFrom) -> io::Result<u64> {
        let new_pos = match style {
            SeekFrom::Start(off) => off as i128,
            SeekFrom::End(off) => self.total_len as i128 + off as i128,
            SeekFrom::Current(off) => self.pos as i128 + off as i128,
        };
        if new_pos < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid seek to a negative position",
            ));
        }
        self.pos = new_pos as u64;
        Ok(self.pos)
    }
}

/// If `first_path` ends with `.001` (case-insensitive), collect `.001`, `.002`, ... in order.
pub fn discover_split_volumes(first_path: &Path) -> Vec<PathBuf> {
    let fname = first_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if let Some(stem) = fname.strip_suffix(".001") {
        let parent = first_path.parent().unwrap_or_else(|| Path::new("."));
        let mut vols = Vec::new();
        for idx in 1..=999usize {
            let candidate = parent.join(format!("{}.{:03}", stem, idx));
            if candidate.is_file() {
                vols.push(candidate);
            } else {
                break;
            }
        }
        if !vols.is_empty() {
            return vols;
        }
    }
    vec![first_path.to_path_buf()]
}

#[derive(Debug, Clone)]
pub struct SevenZPreview {
    pub entries: Vec<String>,
    pub total_entries: usize,
    pub total_uncompressed_bytes: u64,
    pub dangerous_entries: Vec<String>,
    pub is_encrypted: bool,
    pub password_needed: bool,
    pub matched_password: Option<String>,
    pub volume_count: usize,
}

fn is_password_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("password")
        || lower.contains("decrypt")
        || lower.contains("encrypted")
        || lower.contains("crc")
        || lower.contains("corrupt")
}

/// Try opening the 7z archive with a specific password and (if encrypted) probe the first non-empty file.
fn try_open_7z(
    archive_path: &Path,
    pwd: &str,
    verify_stream: bool,
) -> Result<(ArchiveReader<MultiVolumeReader>, usize, bool), String> {
    let reader = MultiVolumeReader::open(archive_path).map_err(|e| e.to_string())?;
    let vol_count = reader.volume_count();
    let mut ar =
        ArchiveReader::new(reader, Password::from(pwd)).map_err(|e| e.to_string())?;

    let has_encrypted_entry = ar
        .archive()
        .files
        .iter()
        .any(|f| !f.is_directory && f.size > 0);
    let any_coder_encrypted = ar
        .archive()
        .blocks
        .iter()
        .any(|b| b.coders.iter().any(|c| c.encoder_method_id() == [0x06, 0xF1, 0x07, 0x01]));

    if verify_stream && any_coder_encrypted && has_encrypted_entry {
        // Probe by reading up to 64 bytes of the first non-empty file to confirm password works.
        if let Some(target_name) = ar
            .archive()
            .files
            .iter()
            .find(|f| !f.is_directory && f.size > 0)
            .map(|f| f.name.clone())
        {
            let mut probed = false;
            ar.for_each_entries(|entry, r| {
                if !probed && entry.name == target_name {
                    let mut buf = [0u8; 64];
                    let _ = r.read(&mut buf)?;
                    probed = true;
                    return Ok(false);
                }
                Ok(true)
            })
            .map_err(|e| e.to_string())?;
        }
        // Reopen cleanly after probing stream position.
        let reader2 = MultiVolumeReader::open(archive_path).map_err(|e| e.to_string())?;
        let ar2 = ArchiveReader::new(reader2, Password::from(pwd)).map_err(|e| e.to_string())?;
        return Ok((ar2, vol_count, any_coder_encrypted));
    }

    Ok((ar, vol_count, any_coder_encrypted))
}

pub fn preview_7z(
    archive_path: &Path,
    explicit_password: Option<&str>,
    candidate_passwords: &[String],
    auto_try: bool,
) -> AppResult<SevenZPreview> {
    let mut attempts: Vec<String> = Vec::new();
    if let Some(p) = explicit_password {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            attempts.push(trimmed.to_string());
        }
    }
    // Always try empty password first when no explicit password given.
    if attempts.is_empty() {
        attempts.push(String::new());
    }
    if auto_try {
        for c in candidate_passwords {
            let trimmed = c.trim();
            if !trimmed.is_empty() && !attempts.iter().any(|x| x == trimmed) {
                attempts.push(trimmed.to_string());
            }
        }
    }

    let mut last_err = String::new();
    let mut opened: Option<(ArchiveReader<MultiVolumeReader>, usize, bool, String)> = None;

    for pwd in &attempts {
        match try_open_7z(archive_path, pwd, true) {
            Ok((ar, vols, encrypted)) => {
                opened = Some((ar, vols, encrypted, pwd.clone()));
                break;
            }
            Err(e) => {
                last_err = e;
            }
        }
    }

    let Some((ar, vol_count, is_encrypted, used_pwd)) = opened else {
        if is_password_error(&last_err) {
            return Err(AppError::PasswordRequired(
                "该 7z 压缩包受密码保护，请输入解压密码或将其加入常用密码本后重试。".into(),
            ));
        }
        return Err(AppError::Other(format!("无法读取 7z 压缩包: {}", last_err)));
    };

    let files = &ar.archive().files;
    let total_entries = files.len();
    let mut total_bytes = 0u64;
    let mut entries = Vec::with_capacity(total_entries.min(30));
    let mut dangerous_entries = Vec::new();

    for f in files {
        total_bytes = total_bytes.saturating_add(f.size);
        if let Err(reason) = validate_archive_entry_path(&f.name) {
            dangerous_entries.push(reason);
        }
        if entries.len() < 30 {
            entries.push(f.name.clone());
        }
    }

    let matched_password = if is_encrypted && !used_pwd.is_empty() {
        Some(used_pwd)
    } else {
        None
    };

    Ok(SevenZPreview {
        entries,
        total_entries,
        total_uncompressed_bytes: total_bytes,
        dangerous_entries,
        is_encrypted,
        password_needed: false,
        matched_password,
        volume_count: vol_count,
    })
}

pub fn extract_7z(
    archive_path: &Path,
    staging_dir: &Path,
    explicit_password: Option<&str>,
    candidate_passwords: &[String],
    auto_try: bool,
) -> AppResult<(usize, u64, Option<String>)> {
    let mut attempts: Vec<String> = Vec::new();
    if let Some(p) = explicit_password {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            attempts.push(trimmed.to_string());
        }
    }
    if attempts.is_empty() {
        attempts.push(String::new());
    }
    if auto_try {
        for c in candidate_passwords {
            let trimmed = c.trim();
            if !trimmed.is_empty() && !attempts.iter().any(|x| x == trimmed) {
                attempts.push(trimmed.to_string());
            }
        }
    }

    let mut opened: Option<(ArchiveReader<MultiVolumeReader>, bool, String)> = None;
    let mut last_err = String::new();
    for pwd in &attempts {
        match try_open_7z(archive_path, pwd, true) {
            Ok((ar, _, encrypted)) => {
                opened = Some((ar, encrypted, pwd.clone()));
                break;
            }
            Err(e) => {
                last_err = e;
            }
        }
    }

    let Some((mut ar, is_encrypted, used_pwd)) = opened else {
        if is_password_error(&last_err) {
            return Err(AppError::PasswordRequired(
                "解压密码错误或未提供密码，请输入正确的解压密码。".into(),
            ));
        }
        return Err(AppError::Other(format!("无法打开 7z 压缩包: {}", last_err)));
    };

    // Pre-check all entry names for Zip-Slip before writing anything.
    for f in &ar.archive().files {
        validate_archive_entry_path(&f.name).map_err(AppError::SecurityViolation)?;
    }

    let mut files_extracted = 0usize;
    let mut total_bytes = 0u64;
    let mut file_errors: Vec<String> = Vec::new();

    let res = ar.for_each_entries(|entry, reader| {
        let rel = match validate_archive_entry_path(&entry.name) {
            Ok(p) => p,
            Err(reason) => {
                file_errors.push(reason);
                return Ok(false);
            }
        };
        if rel.as_os_str().is_empty() {
            return Ok(true);
        }
        let out_path = staging_dir.join(&rel);
        if entry.is_directory {
            fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out_f = File::create(&out_path)?;
            let copied = io::copy(reader, &mut out_f)?;
            total_bytes = total_bytes.saturating_add(copied);
            files_extracted += 1;
        }
        Ok(true)
    });

    if !file_errors.is_empty() {
        return Err(AppError::SecurityViolation(file_errors[0].clone()));
    }

    if let Err(err) = res {
        let msg = err.to_string();
        if is_password_error(&msg) && is_encrypted {
            return Err(AppError::PasswordRequired(
                "解压密码不正确，请核对密码后重试。".into(),
            ));
        }
        return Err(AppError::Detailed {
            message: format!("7z 解压失败（已成功 {} 个文件）：{}", files_extracted, msg.lines().next().unwrap_or(&msg)),
            details: msg,
        });
    }

    let matched = if is_encrypted && !used_pwd.is_empty() {
        Some(used_pwd)
    } else {
        None
    };

    Ok((files_extracted, total_bytes, matched))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn multi_volume_reader_reads_and_seeks_across_parts() {
        let tmp = TempDir::new().unwrap();
        let p1 = tmp.path().join("demo.7z.001");
        let p2 = tmp.path().join("demo.7z.002");
        let p3 = tmp.path().join("demo.7z.003");
        File::create(&p1).unwrap().write_all(b"ABCDE").unwrap();
        File::create(&p2).unwrap().write_all(b"FGHI").unwrap();
        File::create(&p3).unwrap().write_all(b"JKLMN").unwrap();

        let mut r = MultiVolumeReader::open(&p1).unwrap();
        assert_eq!(r.volume_count(), 3);

        let mut all = String::new();
        r.read_to_string(&mut all).unwrap();
        assert_eq!(all, "ABCDEFGHIJKLMN");

        r.seek(SeekFrom::Start(3)).unwrap();
        let mut slice = [0u8; 5];
        r.read_exact(&mut slice).unwrap();
        assert_eq!(&slice, b"DEFGH");

        r.seek(SeekFrom::End(-3)).unwrap();
        let mut tail = [0u8; 3];
        r.read_exact(&mut tail).unwrap();
        assert_eq!(&tail, b"LMN");
    }

    #[test]
    #[ignore = "reads local user samples from /run/media/system/GAME/Telegram"]
    fn smoke_reads_real_telegram_samples_readonly() {
        let base = Path::new("/run/media/system/GAME/Telegram");
        // 1. 7z-zstd single file
        let s1 = base.join("因看清现实而放弃了对少女的爱_現実が見えてきたので少女を愛するのを辞めました_.7z");
        let p1 = preview_7z(&s1, None, &[], false).unwrap();
        assert!(!p1.entries.is_empty());
        assert!(!p1.is_encrypted);

        // Verify streaming decompression of first non-empty file works in memory (method 04F71101 zstd)
        let reader = MultiVolumeReader::open(&s1).unwrap();
        let mut ar = ArchiveReader::new(reader, Password::from("")).unwrap();
        let mut read_bytes = 0usize;
        ar.for_each_entries(|entry, r| {
            if !entry.is_directory && entry.size > 0 {
                let mut buf = [0u8; 256];
                read_bytes = r.read(&mut buf)?;
                return Ok(false);
            }
            Ok(true)
        })
        .unwrap();
        assert!(read_bytes > 0, "expected zstd 7z first entry to decompress");

        // 2. 7z-zstd split volume (.7z.001 + .7z.002)
        let s2 = base.join("楽園のローレライ.7z.001");
        let p2 = preview_7z(&s2, None, &[], false).unwrap();
        assert_eq!(p2.volume_count, 2);
        assert!(p2.total_entries > 0);
    }
}
