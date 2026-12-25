//! Starting and tracking user-requested programs.
//!
//! Safety rules:
//! * programs run only after an explicit, confirmed key press;
//! * they are executed directly (`execve`), never through a shell;
//! * each child gets its own process group, so it outlives Untitled Mini and
//!   receives no terminal signals from it;
//! * only processes started here can be stopped here (SIGTERM, never SIGKILL).

use std::fs::{self, File, OpenOptions};
use std::io;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::spec::{Availability, LauncherSpec};

#[derive(Debug, Clone, PartialEq)]
pub enum ProcState {
    Idle,
    Running {
        pid: u32,
        since: Instant,
    },
    Exited {
        code: Option<i32>,
        /// How long it ran. A quick clean exit usually means a launcher
        /// script handed off to an already-running app (e.g. Steam).
        ran_for: Duration,
    },
    Failed(String),
    /// The URL was already served; only the browser was opened.
    Reused,
}

#[derive(Debug)]
pub enum LaunchOutcome {
    Started { pid: u32, log: PathBuf },
    OpenedExisting(String),
}

struct Slot {
    child: Option<Child>,
    state: ProcState,
}

pub struct LaunchManager {
    specs: Vec<LauncherSpec>,
    slots: Vec<Slot>,
    log_dir: PathBuf,
}

impl LaunchManager {
    pub fn new(specs: Vec<LauncherSpec>, log_dir: PathBuf) -> Self {
        let slots = specs
            .iter()
            .map(|_| Slot {
                child: None,
                state: ProcState::Idle,
            })
            .collect();
        Self {
            specs,
            slots,
            log_dir,
        }
    }

    pub fn specs(&self) -> &[LauncherSpec] {
        &self.specs
    }

    pub fn state(&self, index: usize) -> &ProcState {
        &self.slots[index].state
    }

    /// Where the output of shortcut `index` is written.
    pub fn log_path(&self, index: usize) -> PathBuf {
        self.log_dir.join(format!("{}.log", self.specs[index].id))
    }

    pub fn is_running(&self, index: usize) -> bool {
        matches!(self.slots[index].state, ProcState::Running { .. })
    }

    /// Whether the process for `index` started quickly and exited cleanly,
    /// i.e. it most likely handed off to another process.
    pub fn handed_off(&self, index: usize) -> bool {
        matches!(
            self.slots[index].state,
            ProcState::Exited { code: Some(0), ran_for } if ran_for < Duration::from_secs(10)
        )
    }

    pub fn running_count(&self) -> usize {
        (0..self.slots.len())
            .filter(|&i| self.is_running(i))
            .count()
    }

    /// Reaps finished children. Call once per UI tick.
    pub fn poll(&mut self) {
        for slot in &mut self.slots {
            let Some(child) = slot.child.as_mut() else {
                continue;
            };
            match child.try_wait() {
                Ok(Some(status)) => {
                    let ran_for = match slot.state {
                        ProcState::Running { since, .. } => since.elapsed(),
                        _ => Duration::ZERO,
                    };
                    slot.state = ProcState::Exited {
                        code: status.code(),
                        ran_for,
                    };
                    slot.child = None;
                }
                Ok(None) => {}
                Err(e) => {
                    slot.state = ProcState::Failed(e.to_string());
                    slot.child = None;
                }
            }
        }
    }

    pub fn launch(&mut self, index: usize) -> Result<LaunchOutcome, String> {
        let spec = self.specs.get(index).ok_or("unknown launcher")?.clone();
        if self.is_running(index) {
            return Err(format!("{} is already running", spec.name));
        }
        if let Availability::Missing(why) = spec.availability() {
            return Err(format!("{} unavailable: {why}", spec.name));
        }

        if let Some(url) = &spec.url
            && let Some(addr) = url_socket_addr(url)
            && port_open(addr)
        {
            open_in_browser(url);
            self.slots[index].state = ProcState::Reused;
            return Ok(LaunchOutcome::OpenedExisting(url.clone()));
        }

        let log = self.log_path(index);
        let result = spawn_detached(&spec, &log);
        let slot = &mut self.slots[index];
        match result {
            Ok(child) => {
                let pid = child.id();
                slot.state = ProcState::Running {
                    pid,
                    since: Instant::now(),
                };
                slot.child = Some(child);
                if let Some(url) = spec.url.clone() {
                    open_when_ready(url);
                }
                Ok(LaunchOutcome::Started { pid, log })
            }
            Err(e) => {
                let msg = format!("could not start {}: {e}", spec.name);
                slot.state = ProcState::Failed(msg.clone());
                Err(msg)
            }
        }
    }

    /// Politely asks a process we started (and its group) to exit.
    pub fn stop(&mut self, index: usize) -> Result<String, String> {
        let name = self.specs[index].name.clone();
        let ProcState::Running { pid, .. } = self.slots[index].state else {
            return Err(format!("{name} was not started by Untitled Mini"));
        };
        #[cfg(unix)]
        {
            let pgid = libc::pid_t::try_from(pid).map_err(|_| "invalid pid".to_string())?;
            // SAFETY: kill(2) with a negative pid signals the process group we
            // created in `spawn_detached`; it has no memory-safety implications.
            let rc = unsafe { libc::kill(-pgid, libc::SIGTERM) };
            if rc == 0 {
                Ok(format!("sent SIGTERM to {name} (group {pid})"))
            } else {
                Err(format!(
                    "could not stop {name}: {}",
                    io::Error::last_os_error()
                ))
            }
        }
        #[cfg(not(unix))]
        {
            let _ = pid;
            self.slots[index]
                .child
                .as_mut()
                .ok_or_else(|| "process handle unavailable".to_string())?
                .kill()
                .map_err(|e| format!("could not stop {name}: {e}"))?;
            Ok(format!("stopped {name}"))
        }
    }
}

fn open_log(path: &Path) -> io::Result<File> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // One log per shortcut, replaced on each launch so it never grows unbounded.
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
}

fn spawn_detached(spec: &LauncherSpec, log: &Path) -> io::Result<Child> {
    let out = open_log(log)?;
    let err = out.try_clone()?;
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err);
    #[cfg(unix)]
    cmd.process_group(0);
    // Keep child processes out of the terminal's Ctrl+C process group.
    #[cfg(windows)]
    cmd.creation_flags(0x0000_0200); // CREATE_NEW_PROCESS_GROUP
    if let Some(cwd) = &spec.cwd {
        cmd.current_dir(cwd);
    }
    cmd.spawn()
}

/// Extracts `host:port` from an `http(s)://host:port/...` URL.
pub fn url_socket_addr(url: &str) -> Option<SocketAddr> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split('/').next()?;
    let with_port = if authority.contains(':') {
        authority.to_string()
    } else {
        let port = if scheme == "https" { 443 } else { 80 };
        format!("{authority}:{port}")
    };
    with_port.to_socket_addrs().ok()?.next()
}

fn port_open(addr: SocketAddr) -> bool {
    TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok()
}

/// Opens a URL with the desktop's default handler. Direct exec, no shell.
fn open_in_browser(url: &str) {
    #[cfg(target_os = "linux")]
    let opener = "xdg-open";
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(windows)]
    let opener = "explorer";
    let spawned = Command::new(opener)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut child) = spawned {
        // Reap in the background so no zombie is left behind.
        thread::spawn(move || child.wait());
    }
}

/// Waits (off the UI thread) for a freshly started server, then opens it.
fn open_when_ready(url: String) {
    thread::spawn(move || {
        let Some(addr) = url_socket_addr(&url) else {
            return;
        };
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if port_open(addr) {
                open_in_browser(&url);
                return;
            }
            thread::sleep(Duration::from_millis(300));
        }
    });
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn spec_for(program: PathBuf) -> LauncherSpec {
        let mut spec = LauncherSpec::new("test", "Test", program);
        spec.args = vec!["hello".into()];
        spec
    }

    fn wait_until_not_running(mgr: &mut LaunchManager) {
        for _ in 0..100 {
            mgr.poll();
            if !mgr.is_running(0) {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("child never finished");
    }

    #[test]
    fn parses_url_socket_address() {
        assert_eq!(
            url_socket_addr("http://127.0.0.1:4175/"),
            Some("127.0.0.1:4175".parse().unwrap())
        );
        assert_eq!(
            url_socket_addr("http://127.0.0.1"),
            Some("127.0.0.1:80".parse().unwrap())
        );
        assert_eq!(url_socket_addr("not a url"), None);
    }

    #[test]
    fn launches_tracks_and_logs_a_child() {
        let tmp = tempfile::tempdir().unwrap();
        let mut spec = spec_for(PathBuf::from("/bin/sh"));
        spec.args = ["-c", "echo \"got $1\"; exit 3", "test", "hello"]
            .map(String::from)
            .to_vec();
        let mut mgr = LaunchManager::new(vec![spec], tmp.path().join("logs"));

        let outcome = mgr.launch(0).unwrap();
        let LaunchOutcome::Started { log, .. } = outcome else {
            panic!("expected a started process");
        };
        wait_until_not_running(&mut mgr);
        assert!(matches!(
            mgr.state(0),
            ProcState::Exited { code: Some(3), .. }
        ));
        assert_eq!(fs::read_to_string(log).unwrap().trim(), "got hello");
    }

    #[test]
    fn refuses_unavailable_programs() {
        let tmp = tempfile::tempdir().unwrap();
        let mut mgr = LaunchManager::new(
            vec![spec_for(tmp.path().join("missing"))],
            tmp.path().to_path_buf(),
        );
        assert!(mgr.launch(0).is_err());
        assert_eq!(mgr.state(0), &ProcState::Idle);
    }

    #[test]
    fn arguments_are_not_shell_interpreted() {
        let tmp = tempfile::tempdir().unwrap();
        let mut spec = spec_for(PathBuf::from("/usr/bin/printf"));
        spec.args = vec!["%s".into(), "$(touch pwned); `id`".into()];
        spec.cwd = Some(tmp.path().to_path_buf());
        let mut mgr = LaunchManager::new(vec![spec], tmp.path().join("logs"));
        mgr.launch(0).unwrap();
        wait_until_not_running(&mut mgr);
        let log = fs::read_to_string(tmp.path().join("logs/test.log")).unwrap();
        assert_eq!(log, "$(touch pwned); `id`");
        assert!(!tmp.path().join("pwned").exists());
    }

    #[test]
    fn stops_only_processes_it_started() {
        let tmp = tempfile::tempdir().unwrap();
        // macOS keeps it in /bin, some Linux systems only in /usr/bin.
        let sleep = ["/bin/sleep", "/usr/bin/sleep"]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.exists())
            .expect("sleep");
        let mut spec = spec_for(sleep);
        spec.args = vec!["30".into()];
        let mut mgr = LaunchManager::new(vec![spec], tmp.path().join("logs"));
        assert!(mgr.stop(0).is_err());

        mgr.launch(0).unwrap();
        assert!(mgr.launch(0).is_err(), "double launch must be refused");
        mgr.stop(0).unwrap();
        wait_until_not_running(&mut mgr);
        assert!(matches!(mgr.state(0), ProcState::Exited { .. }));
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    #[test]
    fn launches_unicode_executable_path_with_arguments() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("программа with spaces.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        let mut spec = LauncherSpec::new("unicode", "Unicode", exe);
        spec.args.push("--list".into());
        let mut manager = LaunchManager::new(vec![spec], tmp.path().join("logs"));
        manager.launch(0).unwrap();
        for _ in 0..200 {
            manager.poll();
            if !manager.is_running(0) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(matches!(
            manager.state(0),
            ProcState::Exited { code: Some(0), .. }
        ));
        assert!(
            !std::fs::read_to_string(manager.log_path(0))
                .unwrap()
                .is_empty()
        );
    }
}
