// SPDX-License-Identifier: MIT
use crate::ffi::CString;
unsafe extern "C" {
    fn edos_spawn(
        args: *const *const i8,
        cwd: *const i8,
        env: *const *const i8,
        redirects: *const i32,
    ) -> i32;
    fn waitpid(pid: i32, status: *mut i32, flags: i32) -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
}

fn string(s: &OsStr) -> io::Result<CString> {
    CString::new(s.as_encoded_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}
fn pointers(v: &[CString]) -> Vec<*const i8> {
    v.iter()
        .map(|s| s.as_ptr())
        .chain(crate::iter::once(crate::ptr::null()))
        .collect()
}

impl Command {
    fn edos_spawn(&self, default: Stdio, needs_stdin: bool) -> io::Result<(Process, StdioPipes)> {
        let mut redirects = [-1; 3];
        let mut children = [None, None, None];
        let mut pipes = StdioPipes {
            stdin: None,
            stdout: None,
            stderr: None,
        };
        for (i, (stream, parent)) in [
            (&self.stdin, &mut pipes.stdin),
            (&self.stdout, &mut pipes.stdout),
            (&self.stderr, &mut pipes.stderr),
        ]
        .into_iter()
        .enumerate()
        {
            let fallback = if i == 0 && !needs_stdin {
                &Stdio::Null
            } else {
                &default
            };
            redirects[i] = match stream.as_ref().unwrap_or(fallback) {
                Stdio::Inherit => -1,
                Stdio::Null => -2,
                Stdio::ParentStdout => 1,
                Stdio::ParentStderr => 2,
                Stdio::InheritFile(file) => file.0,
                Stdio::MakePipe => {
                    let (r, w) = crate::sys::pipe::pipe()?;
                    let (child, end) = if i == 0 { (r, w) } else { (w, r) };
                    *parent = Some(end);
                    let fd = child.0.0;
                    children[i] = Some(child);
                    fd
                }
            };
        }
        let args = self
            .args
            .iter()
            .map(|s| string(s))
            .collect::<io::Result<Vec<_>>>()?;
        let cwd = self.cwd.as_ref().map(|s| string(s)).transpose()?;
        let mut env = Vec::new();
        let mut envp = None;
        if let Some(vars) = self.env.capture_if_changed() {
            for (mut k, v) in vars {
                k.push("=");
                k.push(v);
                env.push(string(&k)?);
            }
            envp = Some(pointers(&env));
        }
        let argv = pointers(&args);
        let pid = unsafe {
            edos_spawn(
                argv.as_ptr(),
                cwd.as_ref().map_or(crate::ptr::null(), |s| s.as_ptr()),
                envp.as_ref().map_or(crate::ptr::null(), |v| v.as_ptr()),
                redirects.as_ptr(),
            )
        };
        if pid < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((Process { pid, status: None }, pipes))
    }
}

fn capture(cmd: &mut Command) -> io::Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
    let (mut child, pipes) = cmd.spawn(Stdio::MakePipe, false)?;
    drop(pipes.stdin);
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let result = match (pipes.stdout, pipes.stderr) {
        (Some(out), Some(err)) => read_output(out, &mut a, err, &mut b),
        (Some(out), _) => out.read_to_end(&mut a).map(drop),
        (_, Some(err)) => err.read_to_end(&mut b).map(drop),
        _ => Ok(()),
    };
    let status = child.wait();
    result?;
    Ok((status?, a, b))
}

fn drain_pair(out: ChildPipe, a: &mut Vec<u8>, err: ChildPipe, b: &mut Vec<u8>) -> io::Result<()> {
    unsafe extern "C" {
        fn edos_ready(out: i32, err: i32) -> i32;
    }
    loop {
        let ready = unsafe { edos_ready(out.0.0, err.0.0) };
        if ready < 0 {
            return Err(io::Error::last_os_error());
        }
        if ready & 1 != 0 && !out.drain(a)? {
            return err.read_to_end(b).map(drop);
        }
        if ready & 2 != 0 && !err.drain(b)? {
            return out.read_to_end(a).map(drop);
        }
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Debug, Default)]
pub struct ExitStatus(i32);
impl ExitStatus {
    pub fn exit_ok(&self) -> Result<(), ExitStatusError> {
        if self.0 == 0 {
            Ok(())
        } else {
            Err(ExitStatusError(*self))
        }
    }
    pub fn code(&self) -> Option<i32> {
        (self.0 & 127 == 0).then_some((self.0 >> 8) & 255)
    }
    #[allow(dead_code)]
    pub fn exit_code(self) -> Option<ExitCode> {
        self.code().map(|v| ExitCode(v as u8))
    }
}
impl fmt::Display for ExitStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code() {
            Some(n) => write!(f, "exit status: {n}"),
            None => write!(f, "signal: {}", self.0 & 127),
        }
    }
}
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub struct ExitStatusError(ExitStatus);
impl From<ExitStatusError> for ExitStatus {
    fn from(e: ExitStatusError) -> Self {
        e.0
    }
}
impl ExitStatusError {
    pub fn code(self) -> Option<NonZero<i32>> {
        self.0.code().and_then(NonZero::new)
    }
}

pub struct Process {
    pid: i32,
    status: Option<ExitStatus>,
}
impl Process {
    pub fn id(&self) -> u32 {
        self.pid as u32
    }
    pub fn kill(&mut self) -> io::Result<()> {
        if self.status.is_some() || unsafe { kill(self.pid, 9) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    fn poll(&mut self, flags: i32) -> io::Result<Option<ExitStatus>> {
        if self.status.is_none() {
            let mut status = 0;
            let pid = unsafe { waitpid(self.pid, &mut status, flags) };
            if pid < 0 {
                return Err(io::Error::last_os_error());
            }
            if pid > 0 {
                self.status = Some(ExitStatus(status));
            }
        }
        Ok(self.status)
    }
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        loop {
            if let Some(status) = self.poll(0)? {
                return Ok(status);
            }
        }
    }
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.poll(1)
    }
}
