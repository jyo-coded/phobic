//! Windows Job Objects: every process the agent starts (and the engine) runs inside a job that kills its whole
//! process tree when the job is closed. A command's leftover background processes die with it, and the engine
//! can't outlive the app.
//!
//! Not a security boundary: processes created through WMI (Win32_Process.Create) are not added to the job, and a
//! child can start grandchildren in the instant before it is assigned. The OS sandbox is the boundary.

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};

    pub struct Job(HANDLE);
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        pub fn new() -> Option<Job> {
            unsafe {
                let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if h.is_null() {
                    return None;
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    h,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const core::ffi::c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    CloseHandle(h);
                    return None;
                }
                Some(Job(h))
            }
        }

        /// Puts a running process (and the children it starts afterwards) into the job.
        pub fn assign(&self, pid: u32) -> bool {
            unsafe {
                let p = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
                if p.is_null() {
                    eprintln!("job: OpenProcess failed ({})", windows_sys::Win32::Foundation::GetLastError());
                    return false;
                }
                let ok = AssignProcessToJobObject(self.0, p) != 0;
                if !ok {
                    eprintln!("job: AssignProcessToJobObject failed ({})", windows_sys::Win32::Foundation::GetLastError());
                }
                CloseHandle(p);
                ok
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0); // last handle closed: every process in the job is terminated
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct Job;
    impl Job {
        pub fn new() -> Option<Job> {
            None
        }
        pub fn assign(&self, _pid: u32) -> bool {
            false
        }
    }
}

pub use imp::Job;

/// A started command with everything it starts. Dropping it stops all of them.
pub struct Tree {
    #[cfg(windows)]
    _job: Option<Job>,
    #[cfg(not(windows))]
    group: Option<u32>,
}

impl Tree {
    /// `pid`: the command, started in a process group of its own on Unix.
    pub fn of(pid: Option<u32>) -> Tree {
        #[cfg(windows)]
        {
            let job = Job::new();
            if let (Some(j), Some(p)) = (&job, pid) {
                j.assign(p);
            }
            Tree { _job: job }
        }
        #[cfg(not(windows))]
        Tree { group: pid }
    }
}

#[cfg(not(windows))]
impl Drop for Tree {
    fn drop(&mut self) {
        if let Some(g) = self.group {
            let _ = std::process::Command::new("kill").args(["-KILL", "--", &format!("-{g}")]).stderr(std::process::Stdio::null()).status();
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn closing_the_job_kills_its_process_tree() {
        // a shell that starts a long-running grandchild
        let mut child = std::process::Command::new("cmd").args(["/c", "ping -n 30 127.0.0.1 >nul"]).spawn().unwrap();
        let started = std::time::Instant::now();
        let job = Job::new().expect("job");
        assert!(job.assign(child.id()));
        drop(job);
        child.wait().unwrap(); // a job-killed process reports exit code 0, so check the time instead
        assert!(started.elapsed().as_secs() < 10, "the 30-second command should have been killed");
    }
}
