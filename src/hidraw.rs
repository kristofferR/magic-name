use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::raw::{c_int, c_ulong, c_void};

const IOC_NRBITS: u32 = 8;
const IOC_TYPEBITS: u32 = 8;
const IOC_SIZEBITS: u32 = 14;

const IOC_NRSHIFT: u32 = 0;
const IOC_TYPESHIFT: u32 = IOC_NRSHIFT + IOC_NRBITS;
const IOC_SIZESHIFT: u32 = IOC_TYPESHIFT + IOC_TYPEBITS;
const IOC_DIRSHIFT: u32 = IOC_SIZESHIFT + IOC_SIZEBITS;

const IOC_WRITE: u32 = 1;
const IOC_READ: u32 = 2;
const HIDRAW_TYPE: u32 = b'H' as u32;

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

const fn feature_ioctl(number: u32, size: usize) -> c_ulong {
    (((IOC_READ | IOC_WRITE) << IOC_DIRSHIFT)
        | (HIDRAW_TYPE << IOC_TYPESHIFT)
        | (number << IOC_NRSHIFT)
        | ((size as u32) << IOC_SIZESHIFT)) as c_ulong
}

pub fn get_feature(file: &File, report_id: u8, capacity: usize) -> io::Result<Vec<u8>> {
    let mut report = vec![0; capacity];
    report[0] = report_id;

    // SAFETY: `report` is writable for `capacity` bytes and remains alive for the ioctl call.
    let size = unsafe {
        ioctl(
            file.as_raw_fd(),
            feature_ioctl(0x07, capacity),
            report.as_mut_ptr().cast::<c_void>(),
        )
    };

    if size < 0 {
        return Err(io::Error::last_os_error());
    }

    report.truncate(size as usize);
    Ok(report)
}

pub fn set_feature(file: &File, report: &mut [u8]) -> io::Result<()> {
    // SAFETY: `report` is readable and writable for its length and remains alive for the call.
    let size = unsafe {
        ioctl(
            file.as_raw_fd(),
            feature_ioctl(0x06, report.len()),
            report.as_mut_ptr().cast::<c_void>(),
        )
    };

    if size < 0 {
        return Err(io::Error::last_os_error());
    }

    if size as usize != report.len() {
        return Err(io::Error::other(format!(
            "device accepted {size} of {} bytes",
            report.len()
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_ioctl_matches_linux_hidraw_layout() {
        assert_eq!(feature_ioctl(0x06, 21), 0xc015_4806);
        assert_eq!(feature_ioctl(0x07, 65), 0xc041_4807);
    }
}
