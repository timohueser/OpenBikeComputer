//! Running a step in a child process and measuring what it cost.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use super::{Function, Request, Run};
#[cfg(unix)]
use crate::store::disk_bytes;

pub struct Usage {
    pub wall_ms: u64,
    pub cpu_ms: Option<u64>,
    pub peak_rss_bytes: Option<u64>,
    /// The highest size on disk of the files in the work folder of the step.
    pub work_bytes: Option<u64>,
}

#[derive(Default)]
pub(super) struct Memory {
    #[cfg(target_os = "linux")]
    pub total: Option<u64>,
    pub largest_worker: Option<u64>,
    pub all_workers: Option<u64>,
}

#[cfg(target_os = "linux")]
impl Memory {
    fn observe(&mut self, sample: Self) {
        self.largest_worker = self.largest_worker.max(sample.largest_worker);
        if sample.total > self.total {
            self.total = sample.total;
            self.all_workers = sample.all_workers;
        }
    }
}

/// The first argument of the child process that runs a Rust step: `<binary> obc_data_step
/// <function>`. A test binary reads its arguments as test names, so it runs its test of this name.
pub(super) const CHILD: &str = "obc_data_step";

/// When the arguments of this process are `obc_data_step <function>`, run that function of
/// `functions` with the request on standard input, and exit: with 0 when it succeeds, else with 1
/// after its error on standard error. Else return. A binary that runs Rust steps calls it first
/// with the functions of its steps: `obc data` in `main`, a test binary in its test
/// `obc_data_step`.
pub fn child(functions: &[&Function]) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [first, name] = &args[..] else { return };
    if first != CHILD {
        return;
    }
    let function = functions.iter().find(|function| function.name == name);
    let result = function.ok_or_else(|| format!("this binary has no function `{name}`")).and_then(|function| {
        let request = serde_json::from_reader(std::io::stdin().lock()).map_err(|e| format!("the request: {e}"))?;
        let ran = panic::catch_unwind(AssertUnwindSafe(|| (function.run)(&request)));
        ran.unwrap_or_else(|payload| Err(panicked(payload)))
    });
    if let Err(error) = &result {
        // Not `eprintln!`, which a test binary captures.
        let _ = writeln!(std::io::stderr(), "{error}");
    }
    std::process::exit(if result.is_ok() { 0 } else { 1 })
}

pub(crate) fn panicked(payload: Box<dyn std::any::Any + Send>) -> String {
    let message = payload.downcast_ref::<&str>().map(|text| text.to_string());
    let message = message.or_else(|| payload.downcast_ref::<String>().cloned());
    format!("it panicked: {}", message.unwrap_or_default())
}

/// Run the step `run` in a child process in `root`, in a process group of its own, with the request
/// as JSON on standard input and `work` as its `TMPDIR`. Its standard output goes to standard error.
/// When `stop` is set, its process group gets SIGTERM, and the step fails. The CPU time is that of
/// the process and of the children that it waited for; [`wait`] gives the peaks.
pub(super) fn run(
    root: &Path,
    run: &Run,
    request: &Request,
    work: &Path,
    cache: bool,
    stop: &AtomicBool,
) -> Result<(Usage, Memory), String> {
    let (mut command, name) = match run {
        Run::Rust(function) => {
            let mut command = Command::new(this_binary()?);
            command.args([CHILD, function.name]).current_dir(root);
            (command, function.name.to_string())
        }
        Run::Command(argv) => (command(root, argv, false)?, argv.join(" ")),
        Run::Python(argv) => (command(root, argv, true)?, argv.join(" ")),
    };
    // Not `/tmp`, which can be a tmpfs, whose files take memory that no receipt counts.
    std::fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    command.env("TMPDIR", work);
    // Shared across input versions of this step, scoped to this store and emptied by its collection.
    command.env_remove("OBC_DATA_STEP_CACHE");
    if cache {
        let dir = work.with_file_name(format!("cache-{}", crate::store::sha256_hex(request.step.as_bytes())));
        command.env("OBC_DATA_STEP_CACHE", dir);
    }
    // A step with worker processes sizes its pool from it.
    if let Some(memory) = request.memory_bytes {
        command.env("OBC_DATA_MEMORY_BYTES", memory.to_string());
    }
    command.stdin(Stdio::piped()).stdout(std::io::stderr()).stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        if let (Run::Rust(_), Some(program)) = (run, std::env::args_os().next()) {
            // `ps` shows `obc-data obc_data_step <function>`, not `/proc/self/exe`.
            command.arg0(program);
        }
        #[cfg(target_os = "linux")]
        let engine = std::process::id();
        // SAFETY: setpgid, prctl and getppid are async-signal-safe. A pre_exec also makes
        // `Command` fork, not vfork: where the peak is `ru_maxrss`, that of a forked child starts
        // at the resident set of the engine now, not at its peak.
        unsafe {
            command.pre_exec(move || {
                if libc::setpgid(0, 0) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                // The step ends with the engine, also when the kernel kills the engine.
                #[cfg(target_os = "linux")]
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 || libc::getppid() as u32 != engine {
                    // No allocation between fork and exec: another thread can hold the malloc lock.
                    return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
                }
                Ok(())
            });
        }
    }
    let start = Instant::now();
    let mut child = command.spawn().map_err(|e| format!("cannot start `{name}`: {e}"))?;
    let errors = copy_lines(child.stderr.take(), "");
    let json = serde_json::to_vec(request).map_err(|e| e.to_string())?;
    // A step that does not read its request closes the pipe; its exit status tells the rest.
    let unwritten = match child.stdin.take().map(|mut stdin| stdin.write_all(&json)) {
        Some(Err(e)) if e.kind() != ErrorKind::BrokenPipe => Some(e),
        _ => None,
    };
    let mut peaks = Memory::default();
    let ((status, cpu_ms, peak_rss_bytes), work_bytes) = wait(child, work, stop, &mut peaks)?;
    ended(&name, status, errors)?;
    if let Some(e) = unwritten {
        return Err(format!("cannot write the request to `{name}`: {e}"));
    }
    let wall_ms = start.elapsed().as_millis() as u64;
    Ok((Usage { wall_ms, cpu_ms, peak_rss_bytes, work_bytes }, peaks))
}

/// The program of this process. On Linux, its image, also when a build replaced its file since.
pub(super) fn this_binary() -> Result<PathBuf, String> {
    if cfg!(target_os = "linux") {
        return Ok(PathBuf::from("/proc/self/exe"));
    }
    std::env::current_exe().map_err(|e| format!("the program of `obc data`: {e}"))
}

/// Copy `pipe`, an output of a child that a command pipes, to the standard error of this process on
/// a thread, each line that is not blank after `label` and a space. A carriage return ends a line
/// too, so a line that the child writes over shows at once. When the pipe closes, the receiver gets
/// the last line that is not blank.
pub fn copy_lines(pipe: Option<impl Read + Send + 'static>, label: &str) -> Receiver<String> {
    let (send, receive) = mpsc::channel();
    let Some(pipe) = pipe else { return receive };
    let label = if label.is_empty() { String::new() } else { format!("{label} ") };
    std::thread::spawn(move || {
        let (mut pipe, mut last) = (BufReader::new(pipe), String::new());
        loop {
            let mut line = segment(&mut pipe);
            if line.is_empty() {
                break;
            }
            let text = String::from_utf8_lossy(&line).trim().to_string();
            if !text.is_empty() {
                line = [label.as_bytes(), &line].concat();
                last = text;
            }
            if !line.ends_with(b"\n") && !line.ends_with(b"\r") {
                line.push(b'\n');
            }
            let _ = std::io::stderr().write_all(&line);
        }
        let _ = send.send(last);
    });
    receive
}

/// The bytes of `pipe` up to and with the next line feed or carriage return; none at the end.
fn segment(pipe: &mut impl BufRead) -> Vec<u8> {
    let mut line = Vec::new();
    while !line.ends_with(b"\n") && !line.ends_with(b"\r") {
        let buffer = match pipe.fill_buf() {
            Ok([]) => break,
            Ok(buffer) => buffer,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        let end = buffer.iter().position(|&byte| byte == b'\n' || byte == b'\r').map_or(buffer.len(), |at| at + 1);
        line.extend_from_slice(&buffer[..end]);
        pipe.consume(end);
    }
    line
}

/// Wait until the copy of `errors` ends, and give the error of the program `name` that ended
/// with `status`, with its [`last_line`].
pub fn ended(name: &str, status: ExitStatus, errors: Receiver<String>) -> Result<(), String> {
    match last_line(status, &errors) {
        _ if status.success() => Ok(()),
        Some(last) => Err(format!("`{name}` failed ({status}): {last}")),
        None => Err(format!("`{name}` failed: {status}")),
    }
}

/// Wait until the copy of `errors` ends, and give the last error line of a program that ended with
/// `status`, such as a Python exception. A program that a signal ended gets no line: what it wrote
/// last is not why it ended. A grandchild that keeps the pipe open delays this by two seconds at
/// most.
pub fn last_line(status: ExitStatus, errors: &Receiver<String>) -> Option<String> {
    let last = errors.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    (status.code().is_some() && !last.is_empty()).then_some(last)
}

/// The interpreter of a Python step: the system Python that `uv python find` selects for the
/// project, offline, with an explicit `UV_PYTHON` request when set.
pub fn python_executable(root: &Path) -> Result<PathBuf, String> {
    let mut find = Command::new("uv");
    find.current_dir(root).args(["python", "find", "--system", "--offline", "--no-python-downloads"]);
    if let Some(request) = std::env::var_os("UV_PYTHON") {
        find.arg(request);
    }
    let output = find.output().map_err(|e| format!("uv offline interpreter: {e}; prepare the Python runtime first"))?;
    if !output.status.success() {
        return Err(format!(
            "uv offline interpreter: {}; prepare the selected offline Python runtime first",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let path = String::from_utf8(output.stdout).map_err(|e| format!("uv offline interpreter: {e}"))?;
    Ok(PathBuf::from(path.trim()))
}

/// The command `argv` in `root`. A `python` command runs under `uv run` with the interpreter of
/// [`python_executable`].
fn command(root: &Path, argv: &[String], python: bool) -> Result<Command, String> {
    let (program, args) = argv.split_first().ok_or("the command is empty")?;
    let mut command = Command::new(program);
    command.args(args).current_dir(root);
    if python {
        command.env("UV_PYTHON", python_executable(root)?);
        // A no-sync override can make uv keep a project interpreter of another version.
        command.env("UV_NO_SYNC", "0");
    }
    Ok(command)
}

/// Wait for `child`, the leader of the process group of a step, as [`wait_pid`] does, and give the
/// highest [`disk_bytes`] of `work`, sampled by [`poll`] and once more when the step ends: the files
/// that it leaves count too. The peak is the highest [`anonymous`] memory of the group, sampled by
/// [`poll`]; `None` when the step ends before the first sample. Its `ru_maxrss` would hold the
/// resident set of the engine at the fork.
#[cfg(target_os = "linux")]
fn wait(child: Child, work: &Path, stop: &AtomicBool, peaks: &mut Memory) -> Result<(End, Option<u64>), String> {
    let group = child.id();
    let mut work_bytes = 0;
    let mut memory = || peaks.observe(anonymous(group));
    let mut walk = || work_bytes = work_bytes.max(disk_bytes(work));
    let (status, cpu_ms, _) = poll(group, stop, &mut [&mut memory, &mut walk])?;
    Ok(((status, cpu_ms, peaks.total), Some(work_bytes.max(disk_bytes(work)))))
}

/// [`wait_pid`]: the peak is that of the largest process.
#[cfg(all(unix, not(target_os = "linux")))]
fn wait(child: Child, work: &Path, stop: &AtomicBool, _: &mut Memory) -> Result<(End, Option<u64>), String> {
    let mut work_bytes = 0;
    let end = poll(child.id(), stop, &mut [&mut || work_bytes = work_bytes.max(disk_bytes(work))])?;
    Ok((end, Some(work_bytes.max(disk_bytes(work)))))
}

/// The anonymous memory, resident or swapped, of the processes of the process group `group`: the
/// sum of `Pss_Anon` and `SwapPss` of their `smaps_rollup`, which splits a page that processes
/// share, such as a page that a forked worker has not written. A child between `vfork` and `exec`
/// shares the whole memory of its parent, so each memory counts once. A process that ends between
/// the listing and its read does not count. `None` when no process of the group can be read. The
/// kernel walks the page tables of each process, so a sample takes time in proportion to the
/// memory of the group.
#[cfg(target_os = "linux")]
pub(super) fn anonymous(group: u32) -> Memory {
    let mut sample = Memory::default();
    let Ok(entries) = std::fs::read_dir("/proc") else { return sample };
    let pids = entries.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok());
    // SAFETY: getpgid reads the group of a process, or fails for a process that ended.
    let members = pids.filter(|&pid: &libc::pid_t| unsafe { libc::getpgid(pid) } == group as libc::pid_t);
    let mut counted = Vec::new();
    for pid in members {
        if counted.iter().any(|&other| same_memory(pid, other)) {
            continue;
        }
        let Ok(rollup) = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")) else { continue };
        let kib = |key| super::stages::kib(&rollup, key);
        let Some(resident) = kib("Pss_Anon:") else { continue };
        counted.push(pid);
        *sample.total.get_or_insert(0) += resident + kib("SwapPss:").unwrap_or(0);
        if std::fs::read_to_string(format!("/proc/{pid}/comm")).as_deref().ok() == Some("obc-pool-worker\n") {
            if let Some(bytes) = kib("Private_Dirty:") {
                sample.largest_worker = sample.largest_worker.max(Some(bytes));
                *sample.all_workers.get_or_insert(0) += bytes;
            }
        }
    }
    sample
}

/// Whether the processes `a` and `b` share one memory.
#[cfg(target_os = "linux")]
fn same_memory(a: libc::pid_t, b: libc::pid_t) -> bool {
    const KCMP_VM: libc::c_long = 1;
    // SAFETY: kcmp compares two processes; it fails for a process that ended.
    unsafe { libc::syscall(libc::SYS_kcmp, a, b, KCMP_VM, 0, 0) == 0 }
}

/// The end of a child: its exit status, user plus system CPU milliseconds and peak resident bytes.
pub(crate) type End = (ExitStatus, Option<u64>, Option<u64>);

/// Wait for the child `pid` of this process: its [`End`]. Once `stop` is set, its process group
/// gets SIGTERM, and the run stopped.
#[cfg(unix)]
pub(crate) fn wait_pid(pid: u32, stop: &AtomicBool) -> Result<End, String> {
    poll(pid, stop, &mut [])
}

/// How often the engine samples the memory and the work folder of a step, and when it takes the
/// first sample.
pub(super) const SAMPLE: Duration = Duration::from_secs(1);

/// [`wait_pid`], which calls each of `samples` every [`SAMPLE`] while the child runs, or less often,
/// so that each takes no more than 5 % of a core: a slow walk of the work folder comes less often,
/// but the sample of the memory waits for it, on this one thread.
#[cfg(unix)]
fn poll(pid: u32, stop: &AtomicBool, samples: &mut [&mut dyn FnMut()]) -> Result<End, String> {
    let (mut stopped, mut pause) = (false, Duration::from_millis(1));
    let mut next = vec![Instant::now() + SAMPLE; samples.len()];
    loop {
        match try_wait_pid(pid)? {
            Some(_) if stopped => return Err("the run stopped".into()),
            Some(end) => return Ok(end),
            None => {}
        }
        for (sample, next) in samples.iter_mut().zip(&mut next) {
            let now = Instant::now();
            if now >= *next {
                sample();
                *next = Instant::now() + SAMPLE.max(now.elapsed() * 20);
            }
        }
        if !stopped && stop.load(Ordering::Relaxed) {
            // SAFETY: kill sends a signal. The child is not reaped, so its group is still its own.
            unsafe { libc::kill(-(pid as libc::pid_t), libc::SIGTERM) };
            stopped = true;
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(10));
    }
}

/// [`wait_pid`] without the wait: `None` while the child runs.
#[cfg(unix)]
pub(crate) fn try_wait_pid(pid: u32) -> Result<Option<End>, String> {
    use std::os::unix::process::ExitStatusExt;
    let mut status = 0;
    // SAFETY: rusage is plain data, and wait4 fills it.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: the pid is our child, which nothing else waits for.
    match unsafe { libc::wait4(pid as libc::pid_t, &mut status, libc::WNOHANG, &mut usage) } {
        0 => Ok(None),
        -1 => {
            let error = std::io::Error::last_os_error();
            match error.kind() {
                ErrorKind::Interrupted => Ok(None),
                _ => Err(format!("wait for the step: {error}")),
            }
        }
        _ => {
            let (cpu, peak) = measure(&usage);
            Ok(Some((ExitStatus::from_raw(status), Some(cpu), Some(peak))))
        }
    }
}

#[cfg(not(unix))]
fn wait(mut child: Child, _: &Path, _: &AtomicBool, _: &mut Memory) -> Result<(End, Option<u64>), String> {
    Ok(((child.wait().map_err(|e| format!("wait for the step: {e}"))?, None, None), None))
}

/// The peak resident bytes of this process, or of the largest child that it waited for when that
/// is more.
#[cfg(unix)]
pub fn peak_rss() -> Option<u64> {
    let peak = |who| {
        // SAFETY: rusage is plain data, and getrusage fills it.
        let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
        (unsafe { libc::getrusage(who, &mut usage) } == 0).then(|| measure(&usage).1)
    };
    peak(libc::RUSAGE_SELF).max(peak(libc::RUSAGE_CHILDREN))
}

#[cfg(not(unix))]
pub fn peak_rss() -> Option<u64> {
    None
}

/// User plus system CPU milliseconds, and the peak resident set in bytes.
#[cfg(unix)]
fn measure(usage: &libc::rusage) -> (u64, u64) {
    let ms = |time: libc::timeval| time.tv_sec as u64 * 1000 + time.tv_usec as u64 / 1000;
    // macOS counts the peak in bytes; Linux and the BSDs in KiB.
    let unit = if cfg!(target_os = "macos") { 1 } else { 1024 };
    (ms(usage.ru_utime) + ms(usage.ru_stime), usage.ru_maxrss as u64 * unit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tests::{write, PYTHON};
    use crate::store::tests::Scratch;

    #[cfg(target_os = "linux")]
    #[test]
    fn the_largest_worker_can_peak_apart_from_the_step() {
        let mut peaks = Memory::default();
        peaks.observe(Memory { total: Some(200), largest_worker: Some(40), all_workers: Some(90) });
        peaks.observe(Memory { total: Some(150), largest_worker: Some(70), all_workers: Some(120) });
        assert_eq!(peaks.largest_worker, Some(70));
        assert_eq!(peaks.all_workers, Some(90));
        peaks.observe(Memory { total: Some(250), ..Memory::default() });
        assert_eq!(peaks.total, Some(250));
        assert_eq!(peaks.largest_worker, Some(70));
        assert_eq!(peaks.all_workers, None);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_program_names_the_last_line_that_it_wrote_to_standard_error() {
        let ended_by = |script: &str| {
            let mut child = Command::new("sh").args(["-c", script]).stderr(Stdio::piped()).spawn().unwrap();
            let errors = copy_lines(child.stderr.take(), "");
            let status = child.wait().unwrap();
            ended("sh", status, errors).unwrap_err()
        };
        let failed = ended_by("echo working >&2; echo 'ValueError: boom' >&2; echo >&2; exit 3");
        assert_eq!(failed, "`sh` failed (exit status: 3): ValueError: boom");
        // A carriage return ends a line, as a progress that writes over its line does.
        let progress = ended_by("printf 'a.zip: 10%%\\ra.zip: 100%%\\r' >&2; exit 3");
        assert_eq!(progress, "`sh` failed (exit status: 3): a.zip: 100%");
        let stopped = ended_by("echo 'a warning' >&2; kill -TERM $$");
        assert_eq!(stopped, "`sh` failed: signal: 15 (SIGTERM)");
    }

    #[test]
    fn a_python_step_runs_the_discovered_interpreter_despite_active_and_project_environments() {
        let scratch = Scratch::new("python-interpreter");
        let root = &scratch.0;
        let version = PYTHON.trim();
        write(&root.join(".python-version"), PYTHON);
        write(
            &root.join("pyproject.toml"),
            &format!(
                "[project]\nname = \"runtime-fixture\"\nversion = \"0\"\nrequires-python = \">={version}\"\n\
                 dependencies = []\n[tool.uv]\npackage = false\ndefault-groups = []\n"
            ),
        );
        write(
            &root.join("uv.lock"),
            &format!(
                "version = 1\nrevision = 3\nrequires-python = \">={version}\"\n[[package]]\nname = \"runtime-fixture\"\n\
                 version = \"0\"\nsource = {{ virtual = \".\" }}\n"
            ),
        );
        let base = python_executable(root).unwrap();
        let (active, project) = (root.join("active"), root.join("project"));
        for path in [&active, &project] {
            let result = Command::new(&base).args(["-m", "venv", "--without-pip"]).arg(path).output().unwrap();
            assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        }
        let script = "import json,sys; print(json.dumps([sys._base_executable, sys.prefix]))";
        let argv = ["uv", "run", "--locked", "--offline", "--no-default-groups", "--no-python-downloads"];
        let argv: Vec<String> = argv.iter().chain(&["python", "-c", script]).map(|arg| arg.to_string()).collect();
        for override_project in [false, true] {
            let mut command = command(root, &argv, true).unwrap();
            let no_sync = command.get_envs().find(|(key, _)| *key == "UV_NO_SYNC").and_then(|(_, value)| value);
            assert_eq!(no_sync, Some(std::ffi::OsStr::new("0")));
            command.env_remove("UV_PROJECT_ENVIRONMENT").env("VIRTUAL_ENV", &active);
            if override_project {
                command.env("UV_PROJECT_ENVIRONMENT", &project);
            }
            let output = command.output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            let [used, prefix]: [PathBuf; 2] = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(used.canonicalize().unwrap(), base.canonicalize().unwrap());
            let expected = if override_project { project.clone() } else { root.join(".venv") };
            assert_eq!(prefix.canonicalize().unwrap(), expected.canonicalize().unwrap());
        }
    }
}
