use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{Kernel, KernelError, KernelInfo, Result, Volume};

/// AkashOS on a Linux userland. Also runs on a developer's machine, where the
/// same `std` calls apply.
pub struct LinuxKernel {
    data: PathBuf,
    keys: PathBuf,
    address: String,
    fixed_now: Option<i64>,
}

impl LinuxKernel {
    pub fn new(
        data: impl Into<PathBuf>,
        keys: impl Into<PathBuf>,
        address: impl Into<String>,
    ) -> Result<Self> {
        let (data, keys) = (data.into(), keys.into());
        fs::create_dir_all(&data)?;
        fs::create_dir_all(&keys)?;
        Ok(Self {
            data,
            keys,
            address: address.into(),
            fixed_now: None,
        })
    }

    /// Reads `AKASH_DATA`, `AKASH_KEYS`, `AKASH_ADDR` and, for repeatable tests,
    /// `AKASH_NOW_MS`.
    pub fn from_env() -> Result<Self> {
        let var = |key: &str, default: &str| std::env::var(key).unwrap_or_else(|_| default.into());
        let mut kernel = Self::new(
            var("AKASH_DATA", "data/volumes"),
            var("AKASH_KEYS", "data/keys"),
            var("AKASH_ADDR", "127.0.0.1:7777"),
        )?;
        kernel.fixed_now = std::env::var("AKASH_NOW_MS")
            .ok()
            .and_then(|v| v.parse().ok());
        Ok(kernel)
    }

    pub fn at_fixed_time(mut self, now_ms: i64) -> Self {
        self.fixed_now = Some(now_ms);
        self
    }
}

impl Kernel for LinuxKernel {
    fn info(&self) -> KernelInfo {
        let read = |path: &str| {
            fs::read_to_string(path)
                .map(|s| s.trim().to_owned())
                .unwrap_or_default()
        };
        KernelInfo {
            name: match read("/proc/sys/kernel/ostype") {
                name if name.is_empty() => std::env::consts::OS.into(),
                name => name,
            },
            release: read("/proc/sys/kernel/osrelease"),
            vessel: std::env::var("AKASH_VESSEL").unwrap_or_else(|_| "host".into()),
        }
    }

    fn now_ms(&self) -> i64 {
        self.fixed_now.unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64)
        })
    }

    fn fill_random(&self, out: &mut [u8]) -> Result<()> {
        getrandom::fill(out).map_err(|e| KernelError::Entropy(e.to_string()))
    }

    fn volume(&self, name: &str) -> Result<Box<dyn Volume>> {
        let safe = !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !safe {
            return Err(KernelError::VolumeName(name.into()));
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.data.join(format!("{name}.akv")))?;
        Ok(Box::new(FileVolume(file)))
    }

    fn sealing_key(&self) -> Result<[u8; 32]> {
        let path = self.keys.join("seal.key");
        if let Some(key) = read_key(&path)? {
            return Ok(key);
        }
        let mut key = [0u8; 32];
        self.fill_random(&mut key)?;
        match write_new_private(&path, &key) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                read_key(&path)?.ok_or(KernelError::Storage(e))
            }
            other => {
                other?;
                Ok(key)
            }
        }
    }

    fn surface_listener(&self) -> Result<TcpListener> {
        let listener = TcpListener::bind(&self.address)?;
        listener.set_nonblocking(true)?;
        Ok(listener)
    }
}

/// A key of the wrong length is an error rather than a reason to make a new one:
/// replacing it would silently orphan everything already sealed.
fn read_key(path: &Path) -> Result<Option<[u8; 32]>> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    bytes.try_into().map(Some).map_err(|_| {
        KernelError::Storage(io::Error::new(
            io::ErrorKind::InvalidData,
            "sealing key is damaged",
        ))
    })
}

fn write_new_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[derive(Debug)]
struct FileVolume(File);

impl Volume for FileVolume {
    fn len(&self) -> Result<u64> {
        Ok(self.0.metadata()?.len())
    }

    fn set_len(&self, len: u64) -> Result<()> {
        Ok(self.0.set_len(len)?)
    }

    #[cfg(unix)]
    fn read_at(&self, offset: u64, out: &mut [u8]) -> Result<()> {
        Ok(std::os::unix::fs::FileExt::read_exact_at(
            &self.0, out, offset,
        )?)
    }

    #[cfg(unix)]
    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()> {
        Ok(std::os::unix::fs::FileExt::write_all_at(
            &self.0, data, offset,
        )?)
    }

    #[cfg(windows)]
    fn read_at(&self, mut offset: u64, mut out: &mut [u8]) -> Result<()> {
        while !out.is_empty() {
            match std::os::windows::fs::FileExt::seek_read(&self.0, out, offset)? {
                0 => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
                n => {
                    out = &mut out[n..];
                    offset += n as u64;
                }
            }
        }
        Ok(())
    }

    #[cfg(windows)]
    fn write_at(&self, mut offset: u64, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            match std::os::windows::fs::FileExt::seek_write(&self.0, data, offset)? {
                0 => return Err(io::Error::from(io::ErrorKind::WriteZero).into()),
                n => {
                    data = &data[n..];
                    offset += n as u64;
                }
            }
        }
        Ok(())
    }

    fn sync(&self) -> Result<()> {
        Ok(self.0.sync_data()?)
    }
}
