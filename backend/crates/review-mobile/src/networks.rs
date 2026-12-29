//! Where the engine's networks come from: the app's APK (an uncompressed asset, mapped in place,
//! so the phone holds one copy on disk and pages it in as needed) or a file (tests and tools).

use std::io;
use std::path::Path;

/// The whole file, read once and kept for the life of the process.
pub fn read_file(path: &Path) -> io::Result<&'static [u8]> {
    Ok(Box::leak(std::fs::read(path)?.into_boxed_slice()))
}

/// `len` bytes at `offset` in the open file `fd`, mapped read-only for the life of the process.
/// The descriptor may be closed afterwards.
#[cfg(unix)]
#[allow(unsafe_code)]
pub fn map_fd(fd: i32, offset: u64, len: usize) -> io::Result<&'static [u8]> {
    if len == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty network"));
    }
    // SAFETY: sysconf has no preconditions.
    let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) })
        .ok()
        .filter(|p| *p > 0)
        .unwrap_or(4096);
    let start = offset - offset % page;
    let skip = usize::try_from(offset - start).expect("less than a page");
    let start = libc::off_t::try_from(start)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "offset too large"))?;
    // SAFETY: a fresh private read-only mapping of the descriptor; no Rust object aliases it.
    let ptr = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            len + skip,
            libc::PROT_READ,
            libc::MAP_PRIVATE,
            fd,
            start,
        )
    };
    if ptr == libc::MAP_FAILED {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the mapping covers `skip + len` readable bytes and is never unmapped, so the slice
    // is valid for 'static; the file is the app's own APK, which does not change while it runs.
    Ok(unsafe { std::slice::from_raw_parts(ptr.cast::<u8>().add(skip), len) })
}
