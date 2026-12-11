//! Windows-specific maintenance transport. NSIS already stages this native
//! executable; no PowerShell interpreter, task scripts, or process-name kills.
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        RemoteDesktop::ProcessIdToSessionId,
        Threading::{
            GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW, WaitForSingleObject,
        },
    },
};

const SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;

struct OwnedHandle(HANDLE);
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: this RAII wrapper exclusively owns an OpenProcess or snapshot handle.
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn current_session() -> Result<u32, String> {
    let mut session = 0;
    // SAFETY: writable session output and valid current process ID.
    let ok = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &raw mut session) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(session)
}

fn owned_process(pid: u32, expected: &Path, session: u32) -> Result<Option<OwnedHandle>, String> {
    // SAFETY: handle access requests only query and synchronization; never terminate.
    let handle = OwnedHandle(unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE_ACCESS,
            0,
            pid,
        )
    });
    if handle.0.is_null() {
        return Err(format!(
            "Cannot inspect Iris Live process {pid}: {}",
            std::io::Error::last_os_error()
        ));
    }
    let mut actual_session = 0;
    // SAFETY: pid is from ToolHelp and output pointer is writable.
    if unsafe { ProcessIdToSessionId(pid, &raw mut actual_session) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let mut buffer = vec![0_u16; 32768];
    let mut length = u32::try_from(buffer.len()).map_err(|error| error.to_string())?;
    // SAFETY: valid query handle and a writable UTF-16 path buffer with bounded length.
    if unsafe { QueryFullProcessImageNameW(handle.0, 0, buffer.as_mut_ptr(), &raw mut length) } == 0
    {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let path = String::from_utf16(&buffer[..length as usize]).map_err(|e| e.to_string())?;
    let actual = fs::canonicalize(path).map_err(|e| e.to_string())?;
    if actual != expected {
        return Ok(None);
    }
    if session != actual_session {
        return Err("Iris Live is open in another Windows session".into());
    }
    Ok(Some(handle))
}

fn running_instances(expected: &Path) -> Result<Vec<OwnedHandle>, String> {
    let snapshot = {
        // SAFETY: read-only system process snapshot.
        let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if handle == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error().to_string());
        }
        OwnedHandle(handle)
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(std::mem::size_of::<PROCESSENTRY32W>())
            .map_err(|error| error.to_string())?,
        ..Default::default()
    };
    let session = current_session()?;
    let mut found = Vec::new();
    // SAFETY: the snapshot handle and entry output are valid for ToolHelp traversal.
    let mut ok = unsafe { Process32FirstW(snapshot.0, &raw mut entry) };
    while ok != 0 {
        let name_end = entry
            .szExeFile
            .iter()
            .position(|&ch| ch == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..name_end]);
        if name.eq_ignore_ascii_case("IrisLive.exe") {
            if let Some(handle) = owned_process(entry.th32ProcessID, expected, session)? {
                found.push(handle);
            }
        }
        // SAFETY: same valid snapshot and writable entry.
        ok = unsafe { Process32NextW(snapshot.0, &raw mut entry) };
    }
    Ok(found)
}

/// Requests the *exact installed* Iris Live to shut down, including tray-only
/// processes. A registered filename is not enough: inspect its full OS path,
/// PID/session and process handle. Never send WM_CLOSE to a foreign program.
///
/// # Errors
/// Inaccessible process, wrong session, locked marker or timeout.
/// No other program is killed, and no installed files are removed.
pub fn close_installed(root: &Path) -> Result<(), String> {
    let executable = root.join("IrisLive.exe");
    if !executable.exists() {
        return Ok(());
    }
    let expected = fs::canonicalize(&executable).map_err(|e| e.to_string())?;
    let processes = running_instances(&expected)?;
    if processes.is_empty() {
        return Ok(());
    }
    let marker = root.join(".iris-maintenance-close");
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&marker)
        .map_err(|e| e.to_string())?;
    file.write_all(b"IrisLive.Close.v1")
        .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut result = Ok(());
    for process in &processes {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let ms = u32::try_from(remaining.as_millis()).unwrap_or(0);
        // SAFETY: handle is owned, holds SYNCHRONIZE and is live until this function returns.
        if unsafe { WaitForSingleObject(process.0, ms) } != WAIT_OBJECT_0 {
            result = Err("Iris Live did not close normally. Use tray Exit and retry".into());
            break;
        }
    }
    let cleanup = fs::remove_file(marker).map_err(|e| e.to_string());
    result.and(cleanup)
}
