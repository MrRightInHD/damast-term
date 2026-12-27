//! Information about other processes: what runs in a terminal, its arguments and folder.
//! Linux reads /proc, macOS asks the kernel through libproc and sysctl.

use std::path::PathBuf;

#[cfg(target_os = "linux")]
pub use linux::{args, children, cwd, foreground_group, name};
#[cfg(target_os = "macos")]
pub use macos::{args, children, cwd, foreground_group, name};

// Both versions are compiled on every system, so the Linux build also checks the macOS code;
// only the one for the current system is used.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod linux {
    use std::path::PathBuf;

    /// Foreground process group of the terminal the process belongs to (tpgid)
    pub fn foreground_group(pid: u32) -> Option<u32> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // Fields after the program name in parentheses: state ppid pgrp session tty tpgid
        let fields: Vec<&str> = stat[stat.rfind(')')? + 1..].split_whitespace().collect();
        let group: i64 = fields.get(5)?.parse().ok()?;
        (group > 0).then_some(group as u32)
    }

    /// Direct child processes
    pub fn children(pid: u32) -> Vec<u32> {
        std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|c| c.parse().ok())
            .collect()
    }

    /// Program and arguments
    pub fn args(pid: u32) -> Option<Vec<String>> {
        let raw = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        Some(
            raw.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect(),
        )
    }

    /// Current folder
    pub fn cwd(pid: u32) -> Option<PathBuf> {
        std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
    }

    /// Program name only (readable even where the arguments are not)
    pub fn name(pid: u32) -> Option<String> {
        let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_string())
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod macos {
    use std::ffi::{c_int, c_void};
    use std::path::PathBuf;

    unsafe extern "C" {
        fn proc_pidinfo(pid: c_int, flavor: c_int, arg: u64, buffer: *mut c_void, buffersize: c_int) -> c_int;
        fn proc_listpids(kind: u32, typeinfo: u32, buffer: *mut c_void, buffersize: c_int) -> c_int;
        fn proc_name(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
        fn sysctl(
            name: *mut c_int,
            namelen: u32,
            oldp: *mut c_void,
            oldlenp: *mut usize,
            newp: *mut c_void,
            newlen: usize,
        ) -> c_int;
    }

    const PROC_PIDTBSDINFO: c_int = 3;
    const PROC_PIDVNODEPATHINFO: c_int = 9;
    const PROC_PPID_ONLY: u32 = 6;
    const CTL_KERN: c_int = 1;
    const KERN_PROCARGS2: c_int = 49;

    /// struct proc_bsdinfo from <sys/proc_info.h>
    #[repr(C)]
    struct ProcBsdInfo {
        flags: u32,
        status: u32,
        xstatus: u32,
        pid: u32,
        ppid: u32,
        uid: u32,
        gid: u32,
        ruid: u32,
        rgid: u32,
        svuid: u32,
        svgid: u32,
        rfu_1: u32,
        comm: [u8; 16],
        name: [u8; 32],
        nfiles: u32,
        pgid: u32,
        pjobc: u32,
        tdev: u32,
        tpgid: u32,
        nice: i32,
        start_tvsec: u64,
        start_tvusec: u64,
    }

    /// struct proc_vnodepathinfo: two vnode_info_path (152 bytes vnode_info + 1024 bytes path)
    const VNODE_INFO: usize = 152;
    const PATH_MAX: usize = 1024;
    const VNODE_PATH_INFO: usize = 2 * (VNODE_INFO + PATH_MAX);

    pub fn foreground_group(pid: u32) -> Option<u32> {
        let mut info = std::mem::MaybeUninit::<ProcBsdInfo>::zeroed();
        let size = std::mem::size_of::<ProcBsdInfo>() as c_int;
        let written = unsafe { proc_pidinfo(pid as c_int, PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
        if written != size {
            return None;
        }
        let info = unsafe { info.assume_init() };
        (info.tpgid > 0).then_some(info.tpgid)
    }

    pub fn children(pid: u32) -> Vec<u32> {
        let mut pids = vec![0i32; 1024];
        let bytes = (pids.len() * std::mem::size_of::<i32>()) as c_int;
        let written = unsafe { proc_listpids(PROC_PPID_ONLY, pid, pids.as_mut_ptr().cast(), bytes) };
        if written <= 0 {
            return Vec::new();
        }
        let count = (written as usize / std::mem::size_of::<i32>()).min(pids.len());
        pids[..count].iter().filter(|p| **p > 0).map(|p| *p as u32).collect()
    }

    pub fn args(pid: u32) -> Option<Vec<String>> {
        let mut mib = [CTL_KERN, KERN_PROCARGS2, pid as c_int];
        let mut buffer = vec![0u8; 256 * 1024];
        let mut size = buffer.len();
        let result =
            unsafe { sysctl(mib.as_mut_ptr(), 3, buffer.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) };
        if result != 0 || size < 4 {
            return None;
        }
        let data = &buffer[..size];
        // Layout: argc (int), executable path, NUL padding, then argc NUL-terminated arguments
        let argc = i32::from_ne_bytes([data[0], data[1], data[2], data[3]]).max(0) as usize;
        let mut rest = &data[4..];
        let exe_end = rest.iter().position(|b| *b == 0)?;
        rest = &rest[exe_end..];
        let start = rest.iter().position(|b| *b != 0)?;
        rest = &rest[start..];
        Some(
            rest.split(|b| *b == 0)
                .take(argc)
                .filter(|a| !a.is_empty())
                .map(|a| String::from_utf8_lossy(a).into_owned())
                .collect(),
        )
    }

    /// Program name only: works for processes of other users too (e.g. sudo), where macOS
    /// does not hand out the arguments
    pub fn name(pid: u32) -> Option<String> {
        let mut buffer = [0u8; 256];
        let len = unsafe { proc_name(pid as c_int, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        (len > 0).then(|| String::from_utf8_lossy(&buffer[..len as usize]).into_owned())
    }

    pub fn cwd(pid: u32) -> Option<PathBuf> {
        let mut buffer = vec![0u8; VNODE_PATH_INFO];
        let written = unsafe {
            proc_pidinfo(pid as c_int, PROC_PIDVNODEPATHINFO, 0, buffer.as_mut_ptr().cast(), VNODE_PATH_INFO as c_int)
        };
        if written as usize != VNODE_PATH_INFO {
            return None;
        }
        // The first entry is the current folder: its path follows the vnode_info
        let path = &buffer[VNODE_INFO..VNODE_INFO + PATH_MAX];
        let end = path.iter().position(|b| *b == 0)?;
        (end > 0).then(|| PathBuf::from(String::from_utf8_lossy(&path[..end]).into_owned()))
    }
}

/// What runs in the foreground of a shell instead of the shell itself (None while it waits).
pub fn foreground_process(shell_pid: u32) -> Option<u32> {
    match foreground_group(shell_pid) {
        Some(group) if group != shell_pid => Some(group),
        // No job control (e.g. the ssh wrapper "sh -c"): a child process counts
        _ => children(shell_pid).into_iter().next(),
    }
}

/// The shell's folder written as the shell shows it (see terminal::below_home)
pub fn shell_dir(pid: u32) -> Option<PathBuf> {
    cwd(pid).map(crate::terminal::below_home)
}
