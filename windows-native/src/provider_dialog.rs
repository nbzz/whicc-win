use crate::{
    i18n::{diagnostic, tr},
    providers::{Backend, Profile},
};
use anyhow::{ensure, Result};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{EM_EMPTYUNDOBUFFER, EM_SETLIMITTEXT},
        Input::KeyboardAndMouse::EnableWindow,
        WindowsAndMessaging::*,
    },
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
struct Dialog {
    backend: Backend,
    profile: Profile,
    font: HFONT,
    scale: f32,
    probe: bool,
    has_key: std::cell::Cell<bool>,
    ids: Vec<String>,
    catalog: Option<std::sync::mpsc::Receiver<Result<Vec<String>>>>,
}
fn address_help(b: Backend, base: &str) -> &'static str {
    match b {
        Backend::Magpie => tr("api.magpie_help"),
        Backend::Bilibili if base == b.preset().base => tr("api.bili_help"),
        Backend::Bilibili => tr("api.bili_custom"),
        Backend::Ollama | Backend::Studio => tr("api.optional"),
        _ => tr("api.vault"),
    }
}
unsafe fn gateway_profile(h: HWND) -> Result<Profile> {
    Ok(Profile {
        base: crate::magpie::normalize(&get(h, 211))?,
        model: get(h, 219),
    })
}
unsafe fn gateway_key(h: HWND, p: &Profile) -> Result<String> {
    let input = get(h, 215);
    ensure!(!input.contains("://"), tr("error.magpie_key"));
    let key = if input.is_empty() {
        Backend::Magpie.saved_key(p).unwrap_or_default()
    } else {
        input
    };
    ensure!(
        !key.is_empty() || !p.needs_key(Backend::Magpie),
        tr("error.magpie_key")
    );
    Ok(key)
}

unsafe fn refresh(h: HWND, d: &mut Dialog) {
    if d.probe || d.backend != Backend::Magpie || d.catalog.is_some() {
        return;
    }
    let (base, key) =
        match gateway_profile(h).and_then(|p| Ok((p.base.clone(), gateway_key(h, &p)?))) {
            Ok(pair) => pair,
            Err(e) => {
                set(h, 216, &diagnostic(&e.to_string()));
                return;
            }
        };
    set(h, 216, tr("api.loading_models"));
    let (tx, rx) = std::sync::mpsc::channel();
    d.catalog = Some(rx);
    std::thread::spawn(move || {
        let _ = tx.send(crate::magpie::catalog(&base, &key));
    });
    if SetTimer(h, 1, 80, None) == 0 {
        d.catalog = None;
        set(h, 216, tr("error.magpie"));
    }
}
unsafe fn update_list(h: HWND, d: &mut Dialog) {
    let Some(rx) = &d.catalog else { return };
    let result = match rx.try_recv() {
        Err(std::sync::mpsc::TryRecvError::Empty) => return,
        Err(_) => Err(anyhow::anyhow!(tr("error.magpie"))),
        Ok(v) => v,
    };
    KillTimer(h, 1);
    d.catalog = None;
    d.ids.clear();
    match result {
        Ok(ids) => {
            d.ids = ids;
            set(h, 216, tr("api.magpie_help"));
        }
        Err(e) => set(h, 216, &diagnostic(&e.to_string())),
    }
}
unsafe fn get(h: HWND, id: i32) -> String {
    let mut buf = [0u16; 2050];
    let n = GetDlgItemTextW(h, id, buf.as_mut_ptr(), buf.len() as i32);
    let value = String::from_utf16_lossy(&buf[..n as usize])
        .trim()
        .to_owned();
    buf.fill(0);
    value
}
unsafe fn set(h: HWND, id: i32, value: &str) {
    SetDlgItemTextW(h, id, wide(value).as_ptr());
}
unsafe fn read_fields(h: HWND, d: &Dialog) -> Result<(Profile, Option<String>)> {
    let b = d.backend;
    let mut p = d.profile.clone();
    p.base = Profile::input_base(&get(h, 211), b)?;
    if b == Backend::Magpie {
        p.model = get(h, 219);
    } else if !b.deepl() && b != Backend::Bilibili {
        p.model = get(h, 213);
    }
    p.validate(b)?;
    let mut entered = None;
    if b.accepts_key() && !d.probe {
        let key = get(h, 215);
        if !key.is_empty() {
            ensure!(
                !key.contains("://") && crate::providers::valid_key(&key),
                tr("error.key")
            );
            entered = Some(key);
        } else {
            ensure!(
                !p.needs_key(b) || b.saved_key(&p).is_some(),
                tr(if b == Backend::Magpie {
                    "error.magpie_key"
                } else {
                    "error.key"
                })
            );
        }
    }
    Ok((p, entered))
}
unsafe extern "system" fn callback(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    match msg {
        WM_INITDIALOG => {
            let d = &*(lp as *const Dialog);
            let b = d.backend;
            set(h, 211, &d.profile.base);
            let gateway = b == Backend::Magpie;
            if gateway {
                ShowWindow(GetDlgItem(h, 213), SW_HIDE);
                SendDlgItemMessageW(h, 219, EM_SETLIMITTEXT, 256, 0);
                set(h, 219, &d.profile.model);
            } else {
                ShowWindow(GetDlgItem(h, 219), SW_HIDE);
            }
            set(
                h,
                213,
                if b.deepl() {
                    "DeepL Translate"
                } else {
                    &d.profile.model
                },
            );
            let stored = !d.probe && b.saved_key(&d.profile).is_some();
            set(
                h,
                216,
                if stored {
                    tr("api.keep")
                } else {
                    address_help(b, &d.profile.base)
                },
            );
            set(h, 217, b.notice(true, &d.profile.base));
            d.has_key.set(stored);
            if !b.accepts_key() {
                SendDlgItemMessageW(h, 215, 0x00cc, 0, 0); // EM_SETPASSWORDCHAR
                set(h, 215, tr("api.bili_key"));
            }
            for (id, limit) in [(211, 512), (213, 256), (215, 2000)] {
                SendDlgItemMessageW(h, id, EM_SETLIMITTEXT, limit, 0);
            }
            EnableWindow(
                GetDlgItem(h, 213),
                (!b.deepl() && b != Backend::Bilibili).into(),
            );
            EnableWindow(GetDlgItem(h, 215), b.accepts_key().into());
            SetWindowLongPtrW(h, GWLP_USERDATA, lp);
            return 1;
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORDLG | WM_CTLCOLORSTATIC => {
            SetBkColor(wp as HDC, 0xffffff);
            let id = GetDlgCtrlID(lp as HWND);
            SetTextColor(
                wp as HDC,
                if id == 216 || id == 217 {
                    0x715e50
                } else {
                    0x33251c
                },
            );
            return GetStockObject(WHITE_BRUSH) as isize;
        }
        WM_TIMER if wp == 1 => {
            let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Dialog;
            if !ptr.is_null() {
                update_list(h, &mut *ptr);
            }
        }
        WM_COMMAND => {
            let id = (wp & 0xffff) as i32;
            let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Dialog;
            if ptr.is_null() {
                return 0;
            }
            let b = (*ptr).backend;
            let code = (wp >> 16) as u32;
            if !(*ptr).probe && code == EN_CHANGE {
                crate::ui::api_changed();
            }
            if matches!(code, EN_SETFOCUS | EN_KILLFOCUS) {
                InvalidateRect(GetParent(h), std::ptr::null(), 0);
            }
            if (wp >> 16) as u32 == EN_CHANGE && (id == 211 || (id == 215 && b == Backend::Magpie))
            {
                if b == Backend::Magpie {
                    KillTimer(h, 1);
                    (*ptr).catalog = None;
                    if id == 215 && crate::magpie::web_address(&get(h, 215)).is_some() {
                        set(h, 215, "");
                        SendDlgItemMessageW(h, 215, EM_EMPTYUNDOBUFFER, 0, 0);
                        set(h, 216, tr("api.magpie_web"));
                        return 1;
                    }
                    let current = if id == 211 {
                        String::new()
                    } else {
                        get(h, 219)
                    };
                    (*ptr).ids.clear();
                    set(h, 219, &current);
                }
                if id == 211 {
                    let input = get(h, 211);
                    if b == Backend::Magpie {
                        if let Some(address) = crate::magpie::web_address(&input) {
                            // Web login credentials must never enter a model request or settings.
                            set(
                                h,
                                211,
                                &crate::magpie::normalize(address).unwrap_or_default(),
                            );
                            SendDlgItemMessageW(h, 211, EM_EMPTYUNDOBUFFER, 0, 0);
                            set(h, 216, tr("api.magpie_web"));
                            return 1;
                        }
                    }
                    if b.accepts_key() {
                        set(h, 215, "");
                        SendDlgItemMessageW(h, 215, EM_EMPTYUNDOBUFFER, 0, 0);
                    }
                    let base = Profile::input_base(&input, b).unwrap_or(input);
                    let stored = !(*ptr).probe
                        && b.saved_key(&Profile {
                            base: base.clone(),
                            model: String::new(),
                        })
                        .is_some();
                    (*ptr).has_key.set(stored);
                    set(
                        h,
                        216,
                        if stored {
                            tr("api.keep")
                        } else {
                            address_help(b, &base)
                        },
                    );
                    set(h, 217, b.notice(true, &base));
                }
                return 1;
            }
            if id == 221 && b != Backend::Custom {
                let address = if b == Backend::Magpie {
                    crate::magpie::base()
                } else {
                    b.preset().base.clone()
                };
                if get(h, 211) != address {
                    set(h, 211, &address);
                }
                if b == Backend::Magpie {
                    refresh(h, &mut *ptr);
                }
                return 1;
            }
            if id == 220 {
                refresh(h, &mut *ptr);
                return 1;
            }
            if id == 218 && !(*ptr).probe {
                let Ok(base) = Profile::input_base(&get(h, 211), b) else {
                    return 1;
                };
                if MessageBoxW(
                    h,
                    wide(tr("api.confirm")).as_ptr(),
                    wide("whicc").as_ptr(),
                    MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                ) != IDYES
                {
                    return 1;
                }
                if let Err(e) = b.remove_key(&Profile {
                    base: base.clone(),
                    model: String::new(),
                }) {
                    set(h, 216, &diagnostic(&e.to_string()));
                } else {
                    set(h, 215, "");
                    (*ptr).has_key.set(false);
                    set(h, 216, address_help(b, &base));
                    crate::ui::key_removed(b, &base);
                }
            }
        }
        WM_NCDESTROY => {
            let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Dialog;
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            if !ptr.is_null() {
                let d = Box::from_raw(ptr);
                if !d.font.is_null() {
                    DeleteObject(d.font);
                }
            }
            return 0;
        }
        _ => return 0,
    }
    1
}
unsafe fn create(owner: HWND, backend: Backend, profile: Profile, probe: bool) -> Result<HWND> {
    let mut profile = profile;
    if backend == Backend::Magpie
        && crate::magpie::loopback(&profile.base)
        && profile.model.is_empty()
        && !probe
    {
        profile.base = crate::magpie::base();
    }
    let d = Box::new(Dialog {
        backend,
        profile,
        font: std::ptr::null_mut(),
        scale: 0.,
        ids: vec![],
        catalog: None,
        has_key: std::cell::Cell::new(false),
        probe,
    });
    let h = CreateDialogParamW(
        GetModuleHandleW(std::ptr::null()),
        200usize as _,
        owner,
        Some(callback),
        Box::into_raw(d) as isize,
    );
    ensure!(!h.is_null(), "API dialog");
    SetWindowLongPtrW(h, GWLP_ID, 200);
    Ok(h)
}
unsafe fn data(h: HWND) -> *mut Dialog {
    GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Dialog
}
pub unsafe fn focus(owner: HWND, id: i32) {
    let h = GetDlgItem(owner, 200);
    if h.is_null() {
        return;
    }
    if id == 0 {
        let ids = (*data(h)).ids.clone();
        if ids.is_empty() {
            SendMessageW(h, WM_COMMAND, 220, 0);
            return;
        }
        let current = get(h, 219);
        let items = ids
            .iter()
            .map(|v| (v.clone(), v == &current))
            .collect::<Vec<_>>();
        if let Some(i) = crate::ui::popup(owner, &items, [432., 240., 408., 36.]) {
            set(h, 219, &ids[i]);
        }
    } else {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(GetDlgItem(h, id));
    }
}
pub unsafe fn focused(owner: HWND) -> i32 {
    let h = GetDlgItem(owner, 200);
    let f = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus();
    if !h.is_null() && IsChild(h, f) != 0 {
        GetDlgCtrlID(f)
    } else {
        -1
    }
}
pub unsafe fn set_base(owner: HWND, base: &str) {
    let h = GetDlgItem(owner, 200);
    if !h.is_null() && get(h, 211) != base {
        set(h, 211, base);
    }
}
pub unsafe fn store_key(owner: HWND, b: Backend) -> Result<String> {
    let h = GetDlgItem(owner, 200);
    ensure!(!h.is_null() && (*data(h)).backend == b, tr("error.window"));
    let p = Profile {
        base: Profile::input_base(&get(h, 211), b)?,
        model: String::new(),
    };
    let key = get(h, 215);
    ensure!(!key.contains("://"), tr("error.key"));
    b.save_key(&p, &key)?;
    set(h, 215, "");
    SendDlgItemMessageW(h, 215, EM_EMPTYUNDOBUFFER, 0, 0);
    (*data(h)).has_key.set(true);
    set(h, 216, tr("api.keep"));
    Ok(p.base)
}
pub unsafe fn has_key(owner: HWND) -> bool {
    let h = GetDlgItem(owner, 200);
    !h.is_null() && !data(h).is_null() && (*data(h)).has_key.get()
}
pub unsafe fn command(owner: HWND, action: crate::panel::Action) {
    use crate::panel::Action::*;
    let id = match action {
        ResetApi => 221,
        RefreshApi => 220,
        DeleteApi if has_key(owner) => 218,
        _ => return,
    };
    let h = GetDlgItem(owner, 200);
    if !h.is_null() {
        SendMessageW(h, WM_COMMAND, id, 0);
    }
}
pub unsafe fn clear(owner: HWND) {
    let h = GetDlgItem(owner, 200);
    if !h.is_null() {
        DestroyWindow(h);
    }
}
pub unsafe fn fields(owner: HWND, b: Backend) -> Result<(Profile, Option<String>)> {
    let h = GetDlgItem(owner, 200);
    ensure!(!h.is_null() && (*data(h)).backend == b, tr("error.window"));
    read_fields(h, &*data(h))
}
pub unsafe fn sync(
    owner: HWND,
    backend: Option<Backend>,
    hidden: bool,
    scale: f32,
    profile: impl FnOnce(Backend) -> Profile,
) -> Result<()> {
    let mut h = GetDlgItem(owner, 200);
    if !h.is_null() && Some((*data(h)).backend) != backend {
        clear(owner);
        h = std::ptr::null_mut();
    }
    let Some(b) = backend else { return Ok(()) };
    if h.is_null() {
        h = create(owner, b, profile(b), false)?;
    }
    layout(h, scale);
    if (GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0) == hidden {
        ShowWindow(h, if hidden { SW_HIDE } else { SW_SHOWNA });
    }
    Ok(())
}
unsafe fn layout(h: HWND, scale: f32) {
    let d = data(h);
    if (*d).scale == scale {
        return;
    }
    (*d).scale = scale;
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let font = CreateFontW(
        -px(14),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET as _,
        0,
        0,
        CLEARTYPE_QUALITY as _,
        0,
        wide(crate::paint::system_font()).as_ptr(),
    );
    // Only expose the native text interiors. The main canvas owns every
    // field frame, label, focus indicator and disclosure arrow.
    MoveWindow(h, px(254), px(193), px(737), px(205), 1);
    let region = CreateRectRgn(0, 0, 0, 0);
    let gateway = (*d).backend == Backend::Magpie;
    for (id, x, y, w, height) in [
        (211, 190, 14, 384, 20),
        (213, 190, 56, 384, 20),
        (219, 190, 56, 360, 20),
        (215, 190, 98, 384, 20),
        (216, 12, 131, 716, 34),
        (217, 12, 165, 716, 40),
    ] {
        if (id == 213 && gateway) || (id == 219 && !gateway) {
            continue;
        }
        let child = GetDlgItem(h, id);
        SendMessageW(child, WM_SETFONT, font as _, 0);
        MoveWindow(child, px(x), px(y), px(w), px(height), 1);
        let part = CreateRectRgn(px(x), px(y), px(x) + px(w), px(y) + px(height));
        CombineRgn(region, region, part, RGN_OR);
        DeleteObject(part);
    }
    if SetWindowRgn(h, region, 1) == 0 {
        DeleteObject(region);
    }
    if !(*d).font.is_null() {
        DeleteObject((*d).font);
    }
    (*d).font = font;
}
pub unsafe fn keyboard(owner: HWND, msg: &MSG) -> bool {
    let h = GetDlgItem(owner, 200);
    !h.is_null()
        && IsChild(h, msg.hwnd) != 0
        && msg.message == WM_KEYDOWN
        && msg.wParam == 9
        && IsDialogMessageW(h, msg) != 0
}
pub unsafe fn probe(owner: HWND, backend: Backend, profile: Profile) -> Result<()> {
    let h = create(owner, backend, profile, true)?;
    layout(h, 1.);
    let d = data(h);
    let mut ok = GetParent(h) == owner
        && GetWindowLongW(h, GWL_STYLE) as u32 & WS_CHILD != 0
        && get(h, 211) == (*d).profile.base
        && (GetWindowLongW(GetDlgItem(h, 211), GWL_STYLE) & ES_READONLY) == 0
        && ((GetWindowLongW(GetDlgItem(h, 215), GWL_STYLE) & ES_PASSWORD) != 0)
            == backend.accepts_key()
        && ((GetWindowLongW(GetDlgItem(h, 215), GWL_STYLE) as u32 & WS_DISABLED) == 0)
            == backend.accepts_key();
    if backend == Backend::Magpie {
        let (tx, rx) = std::sync::mpsc::channel();
        (*d).catalog = Some(rx);
        let _ = tx.send(Ok(vec!["provider/model".into(), "group/live".into()]));
        update_list(h, &mut *d);
        set(h, 219, &(&(*d).ids)[1]);
        ok &= read_fields(h, &*d).map(|(p, _)| (*d).profile = p).is_ok()
            && (*d).profile.model == "group/live";
        set(h, 215, "http://192.168.1.20:3430/?k=example-web-login");
        ok &= get(h, 215).is_empty() && get(h, 216) == tr("api.magpie_web");
        set(h, 215, "discard-on-change");
        set(h, 211, "http://192.168.1.20:3430/?k=example-web-login");
        ok &= get(h, 211) == "http://192.168.1.20:3430/v1"
            && get(h, 215).is_empty()
            && get(h, 216) == tr("api.magpie_web");
        set(h, 211, "192.168.1.20:3425");
        ok &= get(h, 215).is_empty() && get(h, 219).is_empty() && (*d).ids.is_empty();
        set(h, 219, "group/subtitles");
        ok &= read_fields(h, &*d).map(|(p, _)| (*d).profile = p).is_ok()
            && (*d).profile.base == "http://192.168.1.20:3425/v1"
            && (*d).profile.model == "group/subtitles";
    } else {
        set(h, 215, "discard-on-change");
        if matches!(backend, Backend::Ollama | Backend::Studio) {
            set(h, 211, "192.168.1.20:1234");
            ok &= read_fields(h, &*d)?.0.base == "http://192.168.1.20:1234/v1";
        }
        set(h, 211, "https://relay.example/proxy/v1");
        if backend == Backend::Custom {
            set(h, 213, "demo");
        }
        ok &= (!backend.accepts_key() || get(h, 215).is_empty())
            && read_fields(h, &*d).map(|(p, _)| (*d).profile = p).is_ok()
            && (*d).profile.base == "https://relay.example/proxy/v1";
        if backend != Backend::Custom {
            SendMessageW(h, WM_COMMAND, 221, 0);
            ok &= get(h, 211) == backend.preset().base
                && read_fields(h, &*d).map(|(p, _)| (*d).profile = p).is_ok()
                && (*d).profile.base == backend.preset().base;
        }
    }
    DestroyWindow(h);
    ensure!(ok, "API fields");
    Ok(())
}
