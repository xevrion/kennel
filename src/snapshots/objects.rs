//! The store's objects: file contents and folder listings, each kept once
//! under the SHA-256 of what it holds, compressed when that makes it
//! smaller. Every object is written to a temporary file and renamed into
//! place, so one that is there is whole; `Written` lists the new ones for a
//! single sync before anything refers to them.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use flate2::{Compress, Compression, FlushCompress, Status};

use crate::platform;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use sha2::{Digest, Sha256};

// The first byte of every object says how the rest is kept.
const RAW: u8 = b'r';
const ZLIB: u8 = b'z';
// Files up to this size are read whole, so one that is already kept costs
// no write at all; bigger ones are hashed and compressed as they stream.
const IN_MEMORY: u64 = 1 << 20;
const CHUNK: usize = 64 * 1024;
// What reading a copy back or hashing a file takes at a time: small, since
// most files are, and the buffer is cleared for every one.
pub const READ: usize = 16 * 1024;
// The block most disks give even the smallest file.
const BLOCK: u64 = 4096;

pub type Hash = String;

pub fn hash(bytes: &[u8]) -> Hash {
    hex(&Sha256::digest(bytes))
}

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[usize::from(b >> 4)] as char);
        out.push(DIGITS[usize::from(b & 15)] as char);
    }
    out
}

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

// What one snapshot wrote: the new objects, to sync before the snapshot's
// record names them, and their size on disk.
#[derive(Default)]
pub struct Written {
    pub paths: Vec<PathBuf>,
    pub bytes: u64,
}

pub struct Objects {
    dir: PathBuf,
    tmp: PathBuf,
    packer: Mutex<Compress>,
}

static SERIAL: AtomicU64 = AtomicU64::new(0);

// A name no other write in this process or another one is using.
pub fn temp_name() -> String {
    let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
    let random = uuid::Uuid::new_v4().simple().to_string();
    format!("{}-{serial}-{}", std::process::id(), &random[..8])
}

impl Objects {
    pub fn new(root: &Path) -> Objects {
        Objects {
            dir: root.join("objects"),
            tmp: root.join("tmp"),
            packer: Mutex::new(Compress::new(Compression::fast(), true)),
        }
    }

    pub fn path(&self, hash: &str) -> PathBuf {
        self.dir.join(&hash[..2]).join(&hash[2..])
    }

    pub fn has(&self, hash: &str) -> bool {
        self.path(hash).is_file()
    }

    // Temporary files left by a kennel that was stopped halfway. Only called
    // with the store's lock held, so none of them is still being written.
    pub fn clear_temp(&self) -> io::Result<()> {
        fs::create_dir_all(&self.tmp)?;
        for entry in fs::read_dir(&self.tmp)?.flatten() {
            let _ = fs::remove_file(entry.path());
        }
        Ok(())
    }

    pub fn put(&self, bytes: &[u8], written: &mut Written) -> io::Result<Hash> {
        self.put_packed(bytes, true, written)
    }

    // `pack` false keeps the bytes as they are, for what is compressed
    // already.
    fn put_packed(&self, bytes: &[u8], pack: bool, written: &mut Written) -> io::Result<Hash> {
        let hash = hash(bytes);
        if self.has(&hash) {
            return Ok(hash);
        }
        let mut packed = match pack {
            true => self.pack(bytes)?,
            false => Vec::new(),
        };
        if !pack || packed.len() > bytes.len() + 1 {
            packed.clear();
            packed.push(RAW);
            packed.extend_from_slice(bytes);
        }
        let tmp = self.tmp.join(temp_name());
        fs::write(&tmp, &packed)?;
        self.settle(&tmp, &hash, packed.len() as u64, written)?;
        Ok(hash)
    }

    // ZLIB and the bytes compressed. One compressor serves every file: a
    // new one per file spends more time clearing its tables than a small
    // file takes to compress.
    fn pack(&self, bytes: &[u8]) -> io::Result<Vec<u8>> {
        let mut packer = self.packer.lock().unwrap_or_else(PoisonError::into_inner);
        packer.reset();
        let mut out = Vec::with_capacity(bytes.len() / 2 + 64);
        out.push(ZLIB);
        loop {
            let read = packer.total_in() as usize;
            let status = packer
                .compress_vec(&bytes[read..], &mut out, FlushCompress::Finish)
                .map_err(io::Error::other)?;
            if status == Status::StreamEnd {
                return Ok(out);
            }
            out.reserve(out.capacity().max(1024));
        }
    }

    // A file's contents, read at most `limit` bytes into it: None when it
    // turns out bigger (it grew since it was listed). Returns the hash and
    // how many bytes the file held.
    pub fn put_file(
        &self,
        path: &Path,
        limit: u64,
        written: &mut Written,
    ) -> io::Result<Option<(Hash, u64)>> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let pack = compressible(path);
        if size <= IN_MEMORY {
            let mut bytes = Vec::with_capacity(size as usize);
            // A restore keeps what it replaces with no limit at all, u64::MAX,
            // which one more would wrap to nothing read.
            (&mut file)
                .take(limit.saturating_add(1))
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > limit {
                return Ok(None);
            }
            let size = bytes.len() as u64;
            return Ok(Some((self.put_packed(&bytes, pack, written)?, size)));
        }
        let tmp = self.tmp.join(temp_name());
        let mut out = File::create(&tmp)?;
        let result = (|| {
            let mut hasher = Sha256::new();
            let total = if pack {
                out.write_all(&[ZLIB])?;
                let mut packed = ZlibEncoder::new(&mut out, Compression::fast());
                let total = stream(&mut file, &mut packed, limit, &mut hasher)?;
                packed.finish()?;
                total
            } else {
                out.write_all(&[RAW])?;
                stream(&mut file, &mut out, limit, &mut hasher)?
            };
            let Some(total) = total else {
                return Ok(None);
            };
            let on_disk = out.metadata()?.len();
            Ok(Some((hex(&hasher.finalize()), total, on_disk)))
        })();
        match result {
            Ok(Some((hash, total, on_disk))) => {
                if self.has(&hash) {
                    let _ = fs::remove_file(&tmp);
                } else {
                    self.settle(&tmp, &hash, on_disk, written)?;
                }
                Ok(Some((hash, total)))
            }
            other => {
                let _ = fs::remove_file(&tmp);
                other.map(|_| None)
            }
        }
    }

    fn settle(&self, tmp: &Path, hash: &str, size: u64, written: &mut Written) -> io::Result<()> {
        let path = self.path(hash);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(tmp, &path)?;
        written.paths.push(path);
        // A small file still takes a whole block; the next count reads
        // what the disk says.
        written.bytes += size.div_ceil(BLOCK) * BLOCK;
        Ok(())
    }

    // An object's contents, checked against its hash: a damaged copy is an
    // error, never handed back as if it were the file.
    pub fn get(&self, hash: &str) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        self.copy(hash, &mut out)?;
        Ok(out)
    }

    pub fn copy(&self, hash: &str, out: &mut impl Write) -> io::Result<u64> {
        if !is_hash(hash) {
            return Err(damaged(hash));
        }
        let mut file = File::open(self.path(hash))?;
        let mut kind = [0u8];
        file.read_exact(&mut kind)?;
        let mut reader: Box<dyn Read> = match kind[0] {
            RAW => Box::new(file),
            ZLIB => Box::new(ZlibDecoder::new(file)),
            _ => return Err(damaged(hash)),
        };
        let mut hasher = Sha256::new();
        let mut buf = [0; READ];
        let mut total = 0u64;
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(damaged(hash)),
            };
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            total += n as u64;
        }
        if hex(&hasher.finalize()) != hash {
            return Err(damaged(hash));
        }
        Ok(total)
    }

    // Every object on disk, with its size, for pruning.
    pub fn all(&self) -> io::Result<Vec<(Hash, u64)>> {
        let mut found = Vec::new();
        let Ok(fans) = fs::read_dir(&self.dir) else {
            return Ok(found);
        };
        for fan in fans.flatten() {
            let prefix = fan.file_name().to_string_lossy().into_owned();
            let Ok(entries) = fs::read_dir(fan.path()) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
                let size = entry.metadata().map_or(0, |m| platform::disk_size(&m));
                if is_hash(&name) {
                    found.push((name, size));
                }
            }
        }
        Ok(found)
    }

    pub fn remove(&self, hash: &str) -> io::Result<()> {
        fs::remove_file(self.path(hash))
    }
}

// A file into `sink` and the hasher, None once it passes `limit`.
fn stream(
    file: &mut File,
    sink: &mut impl Write,
    limit: u64,
    hasher: &mut Sha256,
) -> io::Result<Option<u64>> {
    let mut buf = vec![0; CHUNK];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(Some(total));
        }
        total += n as u64;
        if total > limit {
            return Ok(None);
        }
        hasher.update(&buf[..n]);
        sink.write_all(&buf[..n])?;
    }
}

// Whether a file is worth compressing, by its name: images, video, sound,
// archives and fonts are compressed already, and trying again only costs.
fn compressible(path: &Path) -> bool {
    const PACKED: [&str; 26] = [
        "png", "jpg", "jpeg", "gif", "webp", "avif", "heic", "ico", "mp4", "mov", "mkv", "webm",
        "mp3", "ogg", "flac", "m4a", "zip", "gz", "tgz", "bz2", "xz", "zst", "7z", "jar", "woff",
        "woff2",
    ];
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    !PACKED.iter().any(|p| ext.eq_ignore_ascii_case(p))
}

fn damaged(hash: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "kennel's copy {} is damaged",
            hash.get(..12).unwrap_or(hash)
        ),
    )
}
