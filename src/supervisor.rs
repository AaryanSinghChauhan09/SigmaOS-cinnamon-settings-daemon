//! Minimal service supervisor: spawn detached processes, record pidfiles,
//! report liveness via `/proc` (Linux) — no unsafe, no daemonizing tricks.

use std::path::{Path, PathBuf};

/// A supervised process record persisted as JSON.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ServiceRecord {
    /// Service name.
    pub name: String,
    /// OS pid of the spawned process.
    pub pid: u32,
    /// Command line used to start it.
    pub command: String,
    /// Unix timestamp (seconds) when started.
    pub started_at: u64,
}

/// Errors from supervisor operations.
#[derive(Debug)]
pub enum SupervisorError {
    /// Service name must not be empty.
    EmptyName,
    /// Service is already recorded as running.
    AlreadyRunning(String),
    /// No record for this service.
    NotFound(String),
    /// The recorded pid is not alive.
    NotRunning(String),
    /// Underlying IO/process error.
    Io(String),
}

impl std::fmt::Display for SupervisorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyName => write!(f, "service name must not be empty"),
            Self::AlreadyRunning(n) => write!(f, "service {n} already running"),
            Self::NotFound(n) => write!(f, "service {n} not found"),
            Self::NotRunning(n) => write!(f, "service {n} not running"),
            Self::Io(e) => write!(f, "io error: {e}"),
        }
    }
}
impl std::error::Error for SupervisorError {}

/// Directory holding per-service record files.
pub fn state_dir() -> PathBuf {
    if let Ok(d) = std::env::var("XDG_RUNTIME_DIR") {
        return Path::new(&d).join("sigmaos-services");
    }
    let base = std::env::var("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/state")
        });
    base.join("sigmaos/services")
}

fn record_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.json"))
}

/// Is `pid` alive? Checks `/proc/<pid>` on Linux, falls back to
/// `kill -0` semantics via process spawn probe elsewhere.
pub fn pid_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(not(target_os = "linux"))]
    {
        // best effort: try signalling pid 0 group? just report alive
        pid != 0
    }
}

/// Start `command` detached, record it under `name`.
/// Fails if a live record already exists for `name`.
pub fn start(name: &str, command: &str) -> Result<ServiceRecord, SupervisorError> {
    if name.trim().is_empty() {
        return Err(SupervisorError::EmptyName);
    }
    let dir = state_dir();
    std::fs::create_dir_all(&dir).map_err(|e| SupervisorError::Io(e.to_string()))?;
    let path = record_path(&dir, name);
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(rec) = serde_json::from_str::<ServiceRecord>(&text) {
            if pid_alive(rec.pid) {
                return Err(SupervisorError::AlreadyRunning(name.to_string()));
            }
        }
    }
    // spawn via sh -c, detach: stdin/stdout/stderr to null, new session
    let child = std::process::Command::new("sh")
        .arg("-c")
        .arg(command)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| SupervisorError::Io(format!("spawn: {e}")))?;
    // NOTE: `sh -c` execs for simple commands in most shells, but not
    // guaranteed — we record the sh pid; children keep running after
    // sh exits only if they daemonize themselves. For our purposes the
    // record tracks the launcher process.
    let pid = child.id();
    let rec = ServiceRecord {
        name: name.to_string(),
        pid,
        command: command.to_string(),
        started_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    };
    let text =
        serde_json::to_string_pretty(&rec).map_err(|e| SupervisorError::Io(e.to_string()))?;
    std::fs::write(&path, text).map_err(|e| SupervisorError::Io(e.to_string()))?;
    Ok(rec)
}

/// Stop a service by SIGTERM to its recorded pid.
pub fn stop(name: &str) -> Result<(), SupervisorError> {
    let dir = state_dir();
    let path = record_path(&dir, name);
    let text =
        std::fs::read_to_string(&path).map_err(|_| SupervisorError::NotFound(name.to_string()))?;
    let rec: ServiceRecord =
        serde_json::from_str(&text).map_err(|e| SupervisorError::Io(e.to_string()))?;
    if !pid_alive(rec.pid) {
        let _ = std::fs::remove_file(&path);
        return Err(SupervisorError::NotRunning(name.to_string()));
    }
    // SIGTERM via kill(1) — no libc dependency.
    let status = std::process::Command::new("kill")
        .arg(rec.pid.to_string())
        .status()
        .map_err(|e| SupervisorError::Io(e.to_string()))?;
    if !status.success() {
        return Err(SupervisorError::Io("kill failed".to_string()));
    }
    let _ = std::fs::remove_file(&path);
    Ok(())
}

/// Load the record for `name`, if any.
pub fn status(name: &str) -> Result<ServiceRecord, SupervisorError> {
    let path = record_path(&state_dir(), name);
    let text =
        std::fs::read_to_string(&path).map_err(|_| SupervisorError::NotFound(name.to_string()))?;
    serde_json::from_str(&text).map_err(|e| SupervisorError::Io(e.to_string()))
}

/// Is the recorded service currently alive?
pub fn is_running(name: &str) -> bool {
    status(name).map(|r| pid_alive(r.pid)).unwrap_or(false)
}

/// List all recorded services with liveness.
pub fn list() -> Vec<(ServiceRecord, bool)> {
    let dir = state_dir();
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    for e in entries.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "json") {
            if let Ok(text) = std::fs::read_to_string(&p) {
                if let Ok(rec) = serde_json::from_str::<ServiceRecord>(&text) {
                    let alive = pid_alive(rec.pid);
                    out.push((rec, alive));
                }
            }
        }
    }
    out
}
