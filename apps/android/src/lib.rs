#![cfg(unix)]

use converting_core::Task;
use converting_text::NormalizeLf;
use std::ffi::c_void;
use std::fs::File;
use std::io::{self, Seek, Write};
use std::os::fd::FromRawFd;

fn normalize(mut file: File) -> io::Result<()> {
    file.rewind()?;
    let mut output = Vec::new();
    Task {
        cancellation: Default::default(),
        progress: &mut |_| {},
    }
    .run(&NormalizeLf, &mut file, &mut output)?;
    file.rewind()?;
    file.set_len(0)?;
    file.write_all(&output)
}

/// # Safety
/// Java transfers ownership of a detached, read/write cache file descriptor.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_org_converting_MainActivity_normalizeLf(
    _env: *mut c_void,
    _class: *mut c_void,
    fd: i32,
) -> u8 {
    // SAFETY: detachFd relinquishes the duplicate; File closes it on return.
    let file = unsafe { File::from_raw_fd(fd) };
    matches!(std::panic::catch_unwind(|| normalize(file)), Ok(Ok(()))) as u8
}
