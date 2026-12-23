use super::{execute, handles, tr, wide, with, Action};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub(super) const CALLBACK: u32 = WM_APP + 2;
pub(super) const REOPEN: u32 = WM_APP + 3;

pub(super) unsafe fn restore() {
    let main = handles().main;
    if IsWindowEnabled(main) == 0 {
        SetForegroundWindow(GetLastActivePopup(main));
        return;
    }
    if IsIconic(main) != 0 {
        ShowWindow(main, SW_RESTORE);
    } else if IsWindowVisible(main) == 0 {
        ShowWindow(main, SW_SHOW);
    }
    SetForegroundWindow(main);
}

unsafe fn icon() -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: handles().main,
        uID: 1,
        ..Default::default()
    }
}

pub(super) unsafe fn remove() {
    if with(|a| a.tray_status.take().is_some()) {
        Shell_NotifyIconW(NIM_DELETE, &icon());
    }
}

// Return false when Explorer is unavailable. Never leave the user without
// a taskbar or notification-area entry to reopen settings and stop capture.
pub(super) unsafe fn sync(force: bool) -> bool {
    let status = with(|a| {
        if a.probe {
            return None;
        }
        let key = match &a.session {
            None => "status.idle",
            Some(s) if s.paused.load(std::sync::atomic::Ordering::Relaxed) => "status.paused",
            Some(_) if a.demo => "status.demo",
            Some(s) if !s.ready => "status.loading",
            Some(_) => "status.live",
        };
        Some((tr(key), a.tray_status))
    });
    let Some((label, prior)) = status else {
        return false;
    };
    if !force && prior == Some(label) {
        return true;
    }
    let mut data = icon();
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = CALLBACK;
    data.hIcon = LoadIconW(GetModuleHandleW(std::ptr::null()), 1usize as _);
    for (to, c) in data
        .szTip
        .iter_mut()
        .take(127)
        .zip(format!("whicc · {label}").encode_utf16())
    {
        *to = c;
    }
    let ok = Shell_NotifyIconW(NIM_MODIFY, &data) != 0 || Shell_NotifyIconW(NIM_ADD, &data) != 0;
    with(|a| a.tray_status = ok.then_some(label));
    ok
}

pub(super) unsafe fn menu() {
    let h = handles();
    if IsWindowEnabled(h.main) == 0 {
        restore();
        return;
    }
    let popup = CreatePopupMenu();
    if popup.is_null() {
        restore();
        return;
    }
    let visible = IsWindowVisible(h.hud) != 0 && IsIconic(h.hud) == 0;
    let add = |id, key| AppendMenuW(popup, MF_STRING, id, wide(tr(key)).as_ptr());
    add(1, "tip.settings");
    add(2, if visible { "btn.hide" } else { "btn.show" });
    if with(|a| a.session.is_some()) {
        add(3, "btn.stop");
    }
    AppendMenuW(popup, MF_SEPARATOR, 0, std::ptr::null());
    add(4, "btn.exit");
    let mut pt = POINT::default();
    GetCursorPos(&mut pt);
    SetForegroundWindow(h.main);
    let choice = TrackPopupMenu(
        popup,
        TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        0,
        h.main,
        std::ptr::null(),
    );
    DestroyMenu(popup);
    PostMessageW(h.main, WM_NULL, 0, 0);
    match choice {
        1 => restore(),
        2 => execute(Action::Show),
        3 if with(|a| a.session.is_some()) => execute(Action::Toggle),
        4 => execute(Action::Exit),
        _ => {}
    }
}
