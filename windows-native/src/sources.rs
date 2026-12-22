//! Only enumerate when the user opens the source menu. List executable names,
//! not window titles. Keep an owned process handle until deselection so a
//! recycled PID cannot silently redirect capture.
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::Arc,
};
use windows_sys::Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*};

// AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK requires build 20348.
// Test the actual build, not the marketing name or a manifest-dependent version.
fn supports_app_capture(build: u32) -> bool {
    build >= 20348
}

pub fn app_capture_supported() -> bool {
    use std::sync::OnceLock;
    use windows_sys::{
        Wdk::System::SystemServices::RtlGetVersion,
        Win32::System::SystemInformation::OSVERSIONINFOW,
    };
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        let mut version = OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        // SAFETY: the structure is initialized, sized and writable for this call.
        (unsafe { RtlGetVersion(&mut version) }) == 0 && supports_app_capture(version.dwBuildNumber)
    })
}

#[derive(Clone)]
pub struct AppSource {
    pub pid: u32,
    pub label: String,
    handle: Arc<OwnedHandle>,
}
impl AppSource {
    pub fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }
}
unsafe extern "system" fn enumerate(hwnd: HWND, param: LPARAM) -> i32 {
    if IsWindowVisible(hwnd) == 0
        || GetWindowTextLengthW(hwnd) == 0
        || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
    {
        return 1;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    let list = &mut *(param as *mut Vec<AppSource>);
    if pid == 0 || pid == GetCurrentProcessId() || list.iter().any(|p| p.pid == pid) {
        return 1;
    }
    let raw = OpenProcess(
        PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
        0,
        pid,
    );
    if raw.is_null() {
        return 1;
    }
    let handle = OwnedHandle::from_raw_handle(raw);
    let mut name = [0u16; 1024];
    let mut n = name.len() as u32;
    if QueryFullProcessImageNameW(raw, PROCESS_NAME_WIN32, name.as_mut_ptr(), &mut n) != 0 {
        let path = String::from_utf16_lossy(&name[..n as usize]);
        if let Some(filename) = path.rsplit('\\').next() {
            let name = filename.strip_suffix(".exe").unwrap_or(filename);
            list.push(AppSource {
                pid,
                label: format!("{name}  ·  {pid}"),
                handle: Arc::new(handle),
            });
        }
    }
    1
}
pub fn list() -> Vec<AppSource> {
    let mut list: Vec<AppSource> = vec![];
    unsafe {
        EnumWindows(Some(enumerate), std::ptr::addr_of_mut!(list) as isize);
    }
    list.sort_by_cached_key(|p| p.label.to_lowercase());
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loopback_build_boundary() {
        for build in [0, 17763, 19044, 19045, 20347] {
            assert!(!supports_app_capture(build));
        }
        for build in [20348, 22000, 22631, 26100] {
            assert!(supports_app_capture(build));
        }
    }
    #[test]
    fn process_selection_is_session_only() {
        let pid = std::process::id();
        let raw = unsafe {
            OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            )
        };
        assert!(!raw.is_null());
        let source = AppSource {
            pid,
            label: "temporary-player".into(),
            handle: Arc::new(unsafe { OwnedHandle::from_raw_handle(raw) }),
        };
        assert!(source.alive());
        let s = crate::Settings {
            process: Some(source),
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("temporary-player"));
        let next: crate::Settings = serde_json::from_str(&json).unwrap();
        assert!(next.process.is_none() && !next.mic);
    }
}
