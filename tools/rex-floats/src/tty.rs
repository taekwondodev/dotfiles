//! Controlling terminal device lookup for proving a Rex block belongs to an attaching tty.

use std::ffi::CString;

/// Returns the device id (`st_rdev`) of a character-device tty path, if it is one.
pub fn of_path(path: &str) -> Option<u64> {
    if path.is_empty() {
        return None;
    }
    let cpath = CString::new(path).ok()?;
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::stat(cpath.as_ptr(), &mut st) };
    if rc != 0 || (st.st_mode & libc::S_IFMT) != libc::S_IFCHR {
        return None;
    }
    #[cfg(target_os = "macos")]
    let dev = u64::from(st.st_rdev as u32);
    #[cfg(not(target_os = "macos"))]
    let dev = st.st_rdev as u64;
    Some(dev)
}

/// Returns the controlling terminal device id of `pid` (`kp_eproc.e_tdev` on macOS).
#[cfg(target_os = "macos")]
pub fn of_pid(pid: u32) -> Option<u64> {
    // 64-bit macOS `struct kinfo_proc` (<sys/sysctl.h>): 648 bytes,
    // `kp_eproc` at offset 296, `e_tdev` at +276 inside `kp_eproc`.
    const KINFO_PROC_SIZE: usize = 648;
    const E_TDEV_OFFSET: usize = 296 + 276;
    const NODEV: u32 = u32::MAX;

    let pid = i32::try_from(pid).ok()?;
    if pid <= 0 {
        return None;
    }
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    let mut buf = [0u64; KINFO_PROC_SIZE / 8];
    let mut len = KINFO_PROC_SIZE;
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || len != KINFO_PROC_SIZE {
        return None;
    }
    let bytes: &[u8] = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast(), len) };
    let tdev = u32::from_ne_bytes(bytes[E_TDEV_OFFSET..E_TDEV_OFFSET + 4].try_into().ok()?);
    (tdev != NODEV).then_some(u64::from(tdev))
}

#[cfg(target_os = "linux")]
pub fn of_pid(pid: u32) -> Option<u64> {
    let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    let rparen = stat.iter().rposition(|&b| b == b')')?;
    let after_comm = std::str::from_utf8(stat.get(rparen + 2..)?).ok()?;
    let tty_nr: i64 = after_comm.split_whitespace().nth(4)?.parse().ok()?;
    if tty_nr <= 0 {
        return None;
    }
    let nr = tty_nr as u64;
    let major = ((nr >> 8) & 0xfff) as libc::c_uint;
    let minor = ((nr & 0xff) | ((nr >> 12) & 0xfff00)) as libc::c_uint;
    Some(libc::makedev(major, minor) as u64)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn of_pid(_pid: u32) -> Option<u64> {
    None
}
