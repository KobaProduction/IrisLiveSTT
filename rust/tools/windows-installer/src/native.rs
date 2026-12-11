//! Safe Windows process discovery and shutdown for NSIS maintenance.
//! Unlike former PowerShell scripts, this uses no FFI or process kills.
//! Sysinfo is the platform adapter for exact image/session matching.
use std::{
    ffi::OsStr,
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use sysinfo::{Pid, ProcessesToUpdate, System, get_current_pid};

#[derive(Clone, Copy)]
struct Instance {
    pid: Pid,
    started: u64,
}

fn matching(system: &System, expected: &Path) -> Result<Vec<Instance>, String> {
    let own_pid = get_current_pid().map_err(str::to_owned)?;
    let own_session = system
        .process(own_pid)
        .and_then(sysinfo::Process::session_id)
        .ok_or("Cannot identify maintenance process Windows session")?;
    let mut found = Vec::new();
    for process in system.processes_by_exact_name(OsStr::new("IrisLive.exe")) {
        let path = process
            .exe()
            .ok_or("Cannot determine Iris Live executable path")?;
        let actual = fs::canonicalize(path).map_err(|error| error.to_string())?;
        if actual != expected {
            continue;
        }
        if process.session_id() != Some(own_session) {
            return Err("Iris Live is open in another Windows session".into());
        }
        found.push(Instance {
            pid: process.pid(),
            started: process.start_time(),
        });
    }
    Ok(found)
}

/// Confirm the unelevated shell actually spawned the registered executable in
/// the same interactive Windows session, not merely accepted a launch request.
/// This does not claim that a tray icon has been painted yet.
///
/// # Errors
/// Cannot inspect the current session, matching process, or start within 6s.
pub fn await_launch(root: &Path) -> Result<(), String> {
    let target = fs::canonicalize(root.join("IrisLive.exe")).map_err(|error| error.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut system = System::new();
    let mut since = None;
    loop {
        system.refresh_processes(ProcessesToUpdate::All, true);
        if matching(&system, &target)?.is_empty() {
            since = None;
        } else if since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(500) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("Iris Live did not start in the interactive user session".into());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn still_running(system: &System, old: &[Instance]) -> bool {
    old.iter().any(|entry| {
        system
            .process(entry.pid)
            .is_some_and(|process| process.start_time() == entry.started)
    })
}

/// Request exact installed Iris Live to exit (including tray-only mode) and
/// wait for its process identity to disappear. Never terminate other apps.
///
/// # Errors
/// Process image/session cannot be authenticated, marker is blocked, or
/// user recording did not finish in time. No application files are deleted.
pub fn close_installed(root: &Path) -> Result<(), String> {
    let executable = root.join("IrisLive.exe");
    if !executable.exists() {
        return Ok(());
    }
    let expected = fs::canonicalize(executable).map_err(|error| error.to_string())?;
    let mut system = System::new();
    system.refresh_processes(ProcessesToUpdate::All, true);
    let processes = matching(&system, &expected)?;
    if processes.is_empty() {
        return Ok(());
    }

    let marker = root.join(".iris-maintenance-close");
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&marker)
        .map_err(|error| error.to_string())?;
    let request = file
        .write_all(b"IrisLive.Close.v1")
        .and_then(|()| file.sync_all())
        .map_err(|error| error.to_string());
    drop(file);
    if let Err(problem) = request {
        let _ = fs::remove_file(marker);
        return Err(problem);
    }

    let deadline = Instant::now() + Duration::from_secs(15);
    let outcome = loop {
        system.refresh_processes(ProcessesToUpdate::All, true);
        if !still_running(&system, &processes) {
            break Ok(());
        }
        if Instant::now() >= deadline {
            break Err("Iris Live did not close normally. Use tray Exit and retry".into());
        }
        thread::sleep(Duration::from_millis(100));
    };
    let cleanup = fs::remove_file(marker).map_err(|error| error.to_string());
    outcome.and(cleanup)
}
