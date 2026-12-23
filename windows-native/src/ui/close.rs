//! The settings close button has different semantics from the overlay close
//! button. Keep the decision local to the modal dialog, not in preferences.
use super::{tr, wide};
use anyhow::{ensure, Result};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Controls::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub(super) enum Choice {
    Background = 101,
    Quit = 102,
    Cancel = IDCANCEL,
}

unsafe extern "system" fn on_event(
    hwnd: HWND,
    event: u32,
    _: WPARAM,
    _: LPARAM,
    probe_button: isize,
) -> i32 {
    if event == TDN_CREATED as u32 {
        // The standard button follows Windows' language. Match the app instead.
        SetDlgItemTextW(hwnd, IDCANCEL, wide(tr("close.cancel")).as_ptr());
        if probe_button != 0 {
            PostMessageW(hwnd, TDM_CLICK_BUTTON as u32, probe_button as usize, 0);
        }
    }
    0
}

pub(super) unsafe fn ask(owner: HWND, probe: Option<Choice>) -> Result<Choice> {
    let title = wide("whicc");
    let question = wide(tr("close.question"));
    let background = wide(&format!(
        "{}\n{}",
        tr("close.background"),
        tr("close.tray_hint")
    ));
    let quit = wide(&format!("{}\n{}", tr("btn.exit"), tr("close.exit_hint")));
    let buttons = [
        TASKDIALOG_BUTTON {
            nButtonID: Choice::Background as i32,
            pszButtonText: background.as_ptr(),
        },
        TASKDIALOG_BUTTON {
            nButtonID: Choice::Quit as i32,
            pszButtonText: quit.as_ptr(),
        },
    ];
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: owner,
        dwFlags: TDF_USE_COMMAND_LINKS
            | TDF_ALLOW_DIALOG_CANCELLATION
            | TDF_POSITION_RELATIVE_TO_WINDOW,
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        pszWindowTitle: title.as_ptr(),
        pszMainInstruction: question.as_ptr(),
        pButtons: buttons.as_ptr(),
        cButtons: buttons.len() as u32,
        nDefaultButton: IDCANCEL,
        pfCallback: Some(on_event),
        lpCallbackData: probe.map_or(0, |choice| choice as isize),
        ..Default::default()
    };
    // Synchronous call. All UTF-16 buffers and buttons live through dismissal.
    let mut button = IDCANCEL;
    let result = TaskDialogIndirect(
        &config,
        &mut button,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    ensure!(result >= 0, "TaskDialogIndirect: {result:#x}");
    Ok(match button {
        id if id == Choice::Background as i32 => Choice::Background,
        id if id == Choice::Quit as i32 => Choice::Quit,
        _ => Choice::Cancel,
    })
}
