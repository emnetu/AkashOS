//! How much the drive below a volume can still take.

use std::{fs::File, io};

/// All in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// Of the whole drive.
    pub size: u64,
    /// What AkashOS may still write there.
    pub free: u64,
    /// What the volume takes there: less than its length where parts were never written.
    pub taken: u64,
}

#[cfg(target_os = "linux")]
pub(crate) fn around(file: &File) -> io::Result<Room> {
    use std::os::unix::fs::MetadataExt;

    let drive = nix::sys::statvfs::fstatvfs(file)?;
    let unit = drive.fragment_size() as u64;
    Ok(Room {
        size: (drive.blocks() as u64).saturating_mul(unit),
        free: (drive.blocks_available() as u64).saturating_mul(unit),
        taken: file.metadata()?.blocks().saturating_mul(512),
    })
}

#[cfg(windows)]
pub(crate) fn around(file: &File) -> io::Result<Room> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::{
        Wdk::{
            Storage::FileSystem::{FileFsFullSizeInformation, NtQueryVolumeInformationFile},
            System::SystemServices::FILE_FS_FULL_SIZE_INFORMATION,
        },
        Win32::{
            Storage::FileSystem::{
                FILE_STANDARD_INFO, FileStandardInfo, GetFileInformationByHandleEx,
            },
            System::IO::IO_STATUS_BLOCK,
        },
    };

    let handle = file.as_raw_handle();
    let mut drive = FILE_FS_FULL_SIZE_INFORMATION::default();
    let mut done = IO_STATUS_BLOCK::default();
    let mut here = FILE_STANDARD_INFO::default();
    // Each call fills one plain structure and is told its exact size.
    crate::project::done(unsafe {
        NtQueryVolumeInformationFile(
            handle,
            &mut done,
            (&raw mut drive).cast(),
            size_of_val(&drive) as u32,
            FileFsFullSizeInformation,
        )
    })?;
    let known = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileStandardInfo,
            (&raw mut here).cast(),
            size_of_val(&here) as u32,
        )
    };
    if known == 0 {
        return Err(io::Error::last_os_error());
    }
    let unit = u64::from(drive.SectorsPerAllocationUnit) * u64::from(drive.BytesPerSector);
    let bytes = |units: i64| (units.max(0) as u64).saturating_mul(unit);
    Ok(Room {
        size: bytes(drive.TotalAllocationUnits),
        free: bytes(drive.CallerAvailableAllocationUnits),
        taken: here.AllocationSize.max(0) as u64,
    })
}

#[cfg(not(any(target_os = "linux", windows)))]
pub(crate) fn around(_: &File) -> io::Result<Room> {
    Err(io::ErrorKind::Unsupported.into())
}
