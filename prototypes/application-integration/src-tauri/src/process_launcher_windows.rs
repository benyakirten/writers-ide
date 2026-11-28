use super::{quote, Options, FAILURE};
use std::{
    ffi::c_void,
    io::{self, Write},
    mem::{size_of, zeroed},
    os::windows::ffi::OsStrExt,
    ptr::{null, null_mut},
    sync::mpsc::{self, TrySendError},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, SetHandleInformation, ERROR_BROKEN_PIPE, GENERIC_READ, HANDLE,
        HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Security::SECURITY_ATTRIBUTES,
    Storage::FileSystem::{
        CreateFileW, ReadFile, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    },
    System::{
        JobObjects::*,
        Pipes::{CreatePipe, PeekNamedPipe},
        Threading::*,
    },
};

const STEP: Duration = Duration::from_millis(5);
const CLEANUP: Duration = Duration::from_secs(5);

struct Handle(HANDLE);
impl Handle {
    fn new(raw: HANDLE) -> Result<Self, &'static str> {
        if raw.is_null() || raw == INVALID_HANDLE_VALUE {
            Err("handle creation failed")
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

struct Job(Handle);
impl Job {
    fn new() -> Result<Self, &'static str> {
        let job = Self(Handle::new(unsafe { CreateJobObjectW(null(), null()) })?);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe {
            SetInformationJobObject(
                job.0 .0,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as *const c_void,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        } == 0
        {
            return Err("job limit setup failed");
        }
        Ok(job)
    }

    fn stop(&self) -> Result<(), &'static str> {
        if unsafe { TerminateJobObject(self.0 .0, FAILURE as u32) } == 0 {
            return Err("job termination failed");
        }
        // Keep the sole job handle until zero active processes is verified. Closing
        // it first would remove our ability to query completion. KILL_ON_JOB_CLOSE
        // remains the fail-safe for launcher crashes and runner cancellation.
        let deadline = Instant::now() + CLEANUP;
        loop {
            let mut accounting: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { zeroed() };
            if unsafe {
                QueryInformationJobObject(
                    self.0 .0,
                    JobObjectBasicAccountingInformation,
                    &mut accounting as *mut _ as *mut c_void,
                    size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                    null_mut(),
                )
            } == 0
            {
                return Err("job completion query failed");
            }
            if accounting.ActiveProcesses == 0 {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("job cleanup deadline exceeded");
            }
            thread::sleep(STEP);
        }
    }
}

struct Attributes {
    storage: Vec<usize>,
    initialized: bool,
}
impl Attributes {
    fn new(handles: &[HANDLE], jobs: &[HANDLE]) -> Result<Self, &'static str> {
        let mut bytes = 0;
        unsafe { InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut bytes) };
        let mut value = Self {
            storage: vec![0; bytes.div_ceil(size_of::<usize>())],
            initialized: false,
        };
        if unsafe { InitializeProcThreadAttributeList(value.pointer(), 2, 0, &mut bytes) } == 0 {
            // DeleteProcThreadAttributeList only accepts initialized storage.
            return Err("handle inheritance setup failed");
        }
        value.initialized = true;
        if unsafe {
            UpdateProcThreadAttribute(
                value.pointer(),
                0,
                PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                jobs.as_ptr() as *const c_void,
                std::mem::size_of_val(jobs),
                null_mut(),
                null(),
            )
        } == 0
        {
            return Err("job containment attribute setup failed");
        }
        if unsafe {
            UpdateProcThreadAttribute(
                value.pointer(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr() as *const c_void,
                std::mem::size_of_val(handles),
                null_mut(),
                null(),
            )
        } == 0
        {
            return Err("handle allowlist setup failed");
        }
        Ok(value)
    }
    fn pointer(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.storage.as_mut_ptr().cast()
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { DeleteProcThreadAttributeList(self.pointer()) };
        }
    }
}

struct Child {
    process: Handle,
    thread: Handle,
    suspended_cleanup: bool,
}
impl Drop for Child {
    fn drop(&mut self) {
        // Also covers assignment failure: never leave an uncontained suspended
        // process behind, and never resume it on an error path.
        if self.suspended_cleanup {
            unsafe {
                TerminateProcess(self.process.0, FAILURE as u32);
                WaitForSingleObject(self.process.0, CLEANUP.as_millis() as u32);
            }
        }
    }
}

fn spawn(options: &Options, job: &Job) -> Result<(Child, Handle), &'static str> {
    let program: Vec<u16> = options.command[0].encode_wide().collect();
    if program.contains(&0) || program.contains(&34) {
        return Err("invalid executable");
    }
    // Explicit executable path avoids CreateProcess's ambiguous unquoted-path
    // search. The runner supplies an absolute .exe path, never a shell script.
    if !std::path::Path::new(&options.command[0]).is_absolute() {
        return Err("executable must be an absolute path");
    }
    let mut application = program;
    application.push(0);
    let mut command = Vec::new();
    for argument in &options.command {
        if !command.is_empty() {
            command.push(32);
        }
        command.extend(quote(&argument.encode_wide().collect::<Vec<_>>())?);
    }
    command.push(0);
    if command.len() > 32767 {
        return Err("command line too long");
    }
    let security = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let mut read = null_mut();
    let mut write = null_mut();
    if unsafe { CreatePipe(&mut read, &mut write, &security, 0) } == 0 {
        return Err("output pipe creation failed");
    }
    let read = Handle::new(read)?;
    let write = Handle::new(write)?;
    if unsafe { SetHandleInformation(read.0, HANDLE_FLAG_INHERIT, 0) } == 0 {
        return Err("output pipe inheritance setup failed");
    }
    let nul: Vec<u16> = "NUL\0".encode_utf16().collect();
    let stdin = Handle::new(unsafe {
        CreateFileW(
            nul.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &security,
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    })?;
    let inherited = [stdin.0, write.0];
    // Atomic assignment at creation also closes the launcher-killed-between-
    // CreateProcess-and-AssignProcess window. No job handle is inherited.
    let jobs = [job.0 .0];
    let mut attributes = Attributes::new(&inherited, &jobs)?;
    let mut startup: STARTUPINFOEXW = unsafe { zeroed() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = stdin.0;
    startup.StartupInfo.hStdOutput = write.0;
    startup.StartupInfo.hStdError = write.0;
    startup.lpAttributeList = attributes.pointer();
    let mut info: PROCESS_INFORMATION = unsafe { zeroed() };
    if unsafe {
        CreateProcessW(
            application.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            1,
            CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW,
            null(),
            null(),
            &startup.StartupInfo,
            &mut info,
        )
    } == 0
    {
        return Err("process creation failed");
    }
    let mut child = Child {
        process: Handle::new(info.hProcess)?,
        thread: Handle::new(info.hThread)?,
        suspended_cleanup: true,
    };
    assign_and_resume(&child, job.0 .0)?;
    child.suspended_cleanup = false;
    Ok((child, read))
}

fn assign_and_resume(child: &Child, job: HANDLE) -> Result<(), &'static str> {
    let mut contained = 0;
    if unsafe { IsProcessInJob(child.process.0, job, &mut contained) } == 0 || contained == 0 {
        return Err("job containment verification failed before resume");
    }
    if unsafe { ResumeThread(child.thread.0) } != 1 {
        return Err("primary thread resume failed");
    }
    Ok(())
}

pub(super) fn run(options: Options) -> Result<i32, &'static str> {
    let deadline = Instant::now() + options.timeout;
    let job = Job::new()?;
    let (child, pipe) = spawn(&options, &job)?;
    // The writer may block on the runner's pipe. Only this thread supervises the
    // deadline and job. At most eight chunks plus one pending chunk are queued.
    let (send, receive) = mpsc::sync_channel::<Vec<u8>>(8);
    let (done_send, done_receive) = mpsc::channel();
    let relay = thread::Builder::new().spawn(move || {
        let mut stdout = io::stdout().lock();
        let result = (|| {
            for bytes in receive {
                stdout.write_all(&bytes)?;
            }
            stdout.flush()
        })();
        let _ = done_send.send(result);
    });
    if relay.is_err() {
        job.stop()?;
        return Err("output relay thread creation failed");
    }
    let result = supervise(&options, deadline, &job, &child, &pipe, &send);
    // Always attempt and verify cleanup, including timeout/output/relay failures.
    let cleanup = job.stop();
    drop(child);
    drop(job);
    drop(send);
    cleanup?;
    let code = result?;
    let remaining = deadline.saturating_duration_since(Instant::now());
    match done_receive.recv_timeout(remaining) {
        Ok(Ok(())) => Ok(code),
        Ok(Err(_)) => Err("output relay failed"),
        Err(_) => Err("deadline exceeded while relaying output"),
    }
}

fn supervise(
    options: &Options,
    deadline: Instant,
    job: &Job,
    child: &Child,
    pipe: &Handle,
    send: &mpsc::SyncSender<Vec<u8>>,
) -> Result<i32, &'static str> {
    let mut code = None;
    let mut total = 0_u64;
    let mut pending = None;
    loop {
        if Instant::now() >= deadline {
            return Err("deadline exceeded");
        }
        if code.is_none() {
            match unsafe { WaitForSingleObject(child.process.0, 0) } {
                WAIT_OBJECT_0 => {
                    let mut exit = 0;
                    if unsafe { GetExitCodeProcess(child.process.0, &mut exit) } == 0 {
                        return Err("exit status query failed");
                    }
                    // Stop descendants immediately, then drain their pipe. The
                    // caller certifies zero active processes before returning.
                    if unsafe { TerminateJobObject(job.0 .0, FAILURE as u32) } == 0 {
                        return Err("job termination failed");
                    }
                    code = Some(exit);
                }
                WAIT_TIMEOUT => {}
                _ => return Err("process wait failed"),
            }
        }
        if let Some(bytes) = pending.take() {
            match send.try_send(bytes) {
                Ok(()) => {}
                Err(TrySendError::Full(bytes)) => pending = Some(bytes),
                Err(TrySendError::Disconnected(_)) => return Err("output relay failed"),
            }
            if pending.is_some() {
                thread::sleep(STEP);
                continue;
            }
        }
        let mut available = 0;
        if unsafe {
            PeekNamedPipe(
                pipe.0,
                null_mut(),
                0,
                null_mut(),
                &mut available,
                null_mut(),
            )
        } == 0
        {
            if io::Error::last_os_error().raw_os_error() == Some(ERROR_BROKEN_PIPE as i32) {
                if let Some(exit) = code {
                    return match exit {
                        0..=2 => Ok(exit as i32),
                        _ => Err("unsupported child exit status"),
                    };
                }
                thread::sleep(STEP);
                continue;
            }
            return Err("output pipe inspection failed");
        }
        if available == 0 {
            thread::sleep(STEP);
            continue;
        }
        let mut bytes = vec![0; available.min(8192) as usize];
        let mut read = 0;
        if unsafe {
            ReadFile(
                pipe.0,
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                &mut read,
                null_mut(),
            )
        } == 0
        {
            return Err("output pipe read failed");
        }
        bytes.truncate(read as usize);
        total = total
            .checked_add(u64::from(read))
            .ok_or("output budget exceeded")?;
        if total > options.budget {
            return Err("output budget exceeded");
        }
        pending = Some(bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn containment_failure_never_resumes_primary_thread() {
        let executable = std::env::current_exe().unwrap();
        let mut application: Vec<u16> = executable.as_os_str().encode_wide().collect();
        application.push(0);
        let mut command = quote(&application[..application.len() - 1]).unwrap();
        command.extend(" --list\0".encode_utf16());
        let mut startup: STARTUPINFOW = unsafe { zeroed() };
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        let mut info: PROCESS_INFORMATION = unsafe { zeroed() };
        assert_ne!(
            unsafe {
                CreateProcessW(
                    application.as_ptr(),
                    command.as_mut_ptr(),
                    null(),
                    null(),
                    0,
                    CREATE_SUSPENDED | CREATE_NO_WINDOW,
                    null(),
                    null(),
                    &startup,
                    &mut info,
                )
            },
            0
        );
        let child = Child {
            process: Handle::new(info.hProcess).unwrap(),
            thread: Handle::new(info.hThread).unwrap(),
            suspended_cleanup: true,
        };
        // A non-job kernel handle forces verification failure. SuspendThread
        // returns the old count: one proves that no ResumeThread call occurred.
        assert!(assign_and_resume(&child, child.thread.0).is_err());
        assert_eq!(unsafe { SuspendThread(child.thread.0) }, 1);
        let process = child.process.0;
        assert_ne!(unsafe { TerminateProcess(process, FAILURE as u32) }, 0);
        assert_eq!(unsafe { WaitForSingleObject(process, 5000) }, WAIT_OBJECT_0);
    }

    #[test]
    fn invalid_job_at_creation_fails_without_launching_target() {
        let options = Options {
            timeout: Duration::from_secs(1),
            budget: 1024,
            command: vec![
                std::env::current_exe().unwrap().into_os_string(),
                "--list".into(),
            ],
        };
        let invalid = Job(Handle(INVALID_HANDLE_VALUE));
        assert!(spawn(&options, &invalid).is_err());
    }
}
