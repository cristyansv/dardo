//! One run of a program.

use std::ffi::OsStr;
use std::mem;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

/// A process id alone can come back as another program once the first one
/// has ended; together with the moment it started it cannot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Process {
    pub pid: i32,
    /// Microseconds of the wall clock.
    pub started: u64,
}

impl Process {
    /// What runs under that id. `None`: nothing of this user's.
    pub fn of(pid: i32) -> Option<Process> {
        // SAFETY: a struct of numbers, for which all zeros is a value.
        let mut info: libc::proc_bsdinfo = unsafe { mem::zeroed() };
        let size = mem::size_of_val(&info) as i32;
        // SAFETY: `info` is as long as `size` says.
        let written = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
        (written == size).then(|| Process {
            pid,
            started: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
        })
    }

    /// The program file of what runs under that id, whoever runs it: a name is
    /// whatever a program calls itself.
    pub fn program(pid: i32) -> Option<PathBuf> {
        let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: `path` is as long as it says.
        let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
        let path = path
            .get(..usize::try_from(length).ok()?)
            .filter(|path| !path.is_empty())?;
        Some(OsStr::from_bytes(path).into())
    }

    pub fn is_running(self) -> bool {
        Process::of(self.pid) == Some(self)
    }
}

#[cfg(test)]
mod tests {
    use std::process::{Command, id};

    use super::*;

    #[test]
    fn a_process_is_known_until_it_ends() {
        let me = Process::of(id() as i32).unwrap();
        assert!(me.is_running());
        let earlier = Process {
            started: me.started - 1,
            ..me
        };
        assert!(!earlier.is_running(), "another program had that id before");

        let mut child = Command::new("/bin/sleep").arg("9").spawn().unwrap();
        let process = Process::of(child.id() as i32).unwrap();
        assert!(process.started >= me.started);
        assert_eq!(Process::program(process.pid), Some("/bin/sleep".into()));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(!process.is_running());
        assert_eq!(Process::of(-1), None);
        assert_eq!(Process::program(-1), None);
    }
}
