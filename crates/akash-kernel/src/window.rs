//! The launcher can read a complete ticket, never a half-written replacement.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};

use crate::Result;

const NAME: &str = "window-ticket";

pub(crate) fn publish(keys: &Path, ticket: Option<&str>) -> Result<()> {
    let path = keys.join(NAME);
    let Some(ticket) = ticket else {
        return Ok(fs::remove_file(path)?);
    };
    let mut builder = tempfile::Builder::new();
    builder.prefix("window-").rand_bytes(24);
    #[cfg(unix)]
    let mut draft = builder.tempfile_in(keys)?;
    #[cfg(windows)]
    let mut draft = builder.make_in(keys, owner_only)?;
    check_private(draft.as_file())?;
    draft.write_all(ticket.as_bytes())?;
    draft.into_temp_path().persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub(crate) fn read(keys: &Path) -> Result<String> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(keys.join(NAME))?;
    check_private(&file)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::from(io::ErrorKind::InvalidData).into());
    }
    let mut ticket = String::new();
    file.take(44).read_to_string(&mut ticket)?;
    if ticket.len() != 43
        || !ticket
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(io::Error::from(io::ErrorKind::InvalidData).into());
    }
    Ok(ticket)
}

#[cfg(unix)]
fn check_private(file: &File) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    if meta.mode() & 0o077 != 0 || meta.nlink() != 1 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

#[cfg(windows)]
fn owner_only(path: &Path) -> io::Result<File> {
    use std::{
        os::windows::{ffi::OsStrExt, io::FromRawHandle},
        ptr::null_mut,
    };
    use windows_sys::{
        Win32::{
            Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE, LocalFree},
            Security::{
                Authorization::{
                    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
                },
                SECURITY_ATTRIBUTES,
            },
            Storage::FileSystem::{
                CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NOT_CONTENT_INDEXED,
                FILE_ATTRIBUTE_TEMPORARY, FILE_READ_ATTRIBUTES,
            },
        },
        core::w,
    };

    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    // Set a protected owner-only DACL at creation, before any bytes are written.
    // SAFETY: both strings are NUL-terminated. The descriptor lives through CreateFileW
    // and the returned handle is transferred to File exactly once.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:P(A;;FA;;;OW)"),
            SDDL_REVISION_1,
            &mut attributes.lpSecurityDescriptor,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let handle = CreateFileW(
            path.as_ptr(),
            GENERIC_WRITE | FILE_READ_ATTRIBUTES,
            0,
            &attributes,
            CREATE_NEW,
            FILE_ATTRIBUTE_TEMPORARY | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED,
            null_mut(),
        );
        let file = if handle == INVALID_HANDLE_VALUE {
            Err(io::Error::last_os_error())
        } else {
            Ok(File::from_raw_handle(handle))
        };
        LocalFree(attributes.lpSecurityDescriptor);
        file
    }
}

#[cfg(windows)]
fn check_private(file: &File) -> io::Result<()> {
    use std::{os::windows::io::AsRawHandle, ptr::null_mut};
    use windows_sys::Win32::{
        Storage::FileSystem::GetVolumeInformationByHandleW,
        System::SystemServices::FILE_PERSISTENT_ACLS,
    };

    // Filesystems without persistent ACLs can ignore the requested protection.
    let mut flags = 0;
    // SAFETY: the file remains open and flags is the sole requested output.
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            &mut flags,
            null_mut(),
            0,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if flags & FILE_PERSISTENT_ACLS == 0 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_latest_ticket_is_available_to_the_launcher() {
        let keys = tempfile::tempdir().unwrap();
        let dir = keys.path();
        for _ in 0..2 {
            let mut bytes = [0; 43];
            crate::system_random(&mut bytes).unwrap();
            let value: String = bytes
                .into_iter()
                .map(|b| char::from(b'a' + b % 26))
                .collect();
            publish(dir, Some(&value)).unwrap();
            assert!(read(dir).unwrap() == value);
            assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join(NAME);
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(read(dir).is_err());
        }
        publish(dir, None).unwrap();
        assert!(read(dir).is_err());
    }
}
