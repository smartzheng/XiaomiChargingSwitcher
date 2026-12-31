use crate::{
    charging::{self, wide, Action, Status},
    menu_motion,
    ui::{self, Interaction, View, BUTTONS, EXIT, FULL, MANAGER, PROTECT, REFRESH, STARTUP},
};
use std::{
    cell::{Cell, RefCell},
    io,
    ptr::{null, null_mut},
    thread,
    time::Duration,
};
use windows_sys::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Registry::*, Threading::CreateMutexW},
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

const PREVIEW: bool = cfg!(feature = "preview");
const CLASS: PCWSTR = if PREVIEW {
    w!("XCS.Preview.2")
} else {
    w!("XCS.Popup.2")
};
const TITLE: PCWSTR = w!("小米充电上限");
const TRAY: u32 = WM_APP + 1;
const OPEN: u32 = WM_APP + 2;
const DONE: u32 = WM_APP + 3;
const STATE_CHANGED: u32 = WM_APP + 4;
const ICON_ID: u32 = 1;

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(null_mut()) };
    static STATE: Cell<View> = Cell::new(View::default());
    static TASKBAR: Cell<u32> = const { Cell::new(0) };
    static ADDED: Cell<bool> = const { Cell::new(false) };
    static V4: Cell<bool> = const { Cell::new(false) };
    static HOT: Cell<HWND> = const { Cell::new(null_mut()) };
    static KEYBOARD: Cell<bool> = const { Cell::new(false) };
    static QUITTING: Cell<bool> = const { Cell::new(false) };
    static RESULT: RefCell<Option<std::sync::mpsc::Receiver<io::Result<()>>>> = const { RefCell::new(None) };
}

pub fn refresh_instance() {
    unsafe {
        let hwnd = FindWindowW(CLASS, TITLE);
        if !hwnd.is_null() {
            PostMessageW(hwnd, STATE_CHANGED, 0, 0);
        }
    }
}

pub fn warning(message: &str) {
    unsafe {
        MessageBoxW(
            WINDOW.get(),
            wide(message).as_ptr(),
            TITLE,
            MB_OK | MB_ICONWARNING,
        );
    }
}

fn system_light() -> bool {
    let mut light = 1u32;
    let mut bytes = 4;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut light as *mut u32).cast(),
            &mut bytes,
        );
    }
    light != 0
}

unsafe fn resource_icon(id: usize, dpi: u32) -> HICON {
    let n = GetSystemMetricsForDpi(SM_CXSMICON, dpi.max(96));
    LoadImageW(
        GetModuleHandleW(null()),
        id as PCWSTR,
        IMAGE_ICON,
        n,
        n,
        LR_SHARED,
    )
}

unsafe fn notify(remove: bool) {
    if PREVIEW {
        return;
    }
    let hwnd = WINDOW.get();
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    };
    if remove {
        if ADDED.replace(false) {
            Shell_NotifyIconW(NIM_DELETE, &data);
        }
        return;
    }
    let view = STATE.get();
    let icon = match view.status.protected {
        Some(true) => 2,
        Some(false) => 3,
        None => 4,
    };
    let tip = if view.busy {
        String::from("小米充电上限 · 正在切换…")
    } else {
        match (view.status.protected, view.status.limit()) {
            (None, _) => "小米充电上限 · 未检测到配置".into(),
            (_, Some(limit)) => format!("小米充电上限 · {limit}%\n左键切换，右键查看"),
            _ => "小米充电上限 · 保护已开启\n左键切换，右键查看".into(),
        }
    };
    let tip = wide(&tip);
    data.szTip[..tip.len()].copy_from_slice(&tip);
    data.hIcon = resource_icon(icon, GetDpiForSystem());
    data.uCallbackMessage = TRAY;
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    if ADDED.get() && Shell_NotifyIconW(NIM_MODIFY, &data) != 0 {
        return;
    }
    let added = Shell_NotifyIconW(NIM_ADD, &data) != 0;
    ADDED.set(added);
    if added {
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        V4.set(Shell_NotifyIconW(NIM_SETVERSION, &data) != 0);
    }
}

unsafe fn sync() {
    let hwnd = WINDOW.get();
    let mut view = STATE.get();
    if !PREVIEW {
        view.status = charging::status();
        view.startup = charging::startup_enabled();
    }
    view.light = system_light();
    STATE.set(view);
    for (id, ..) in BUTTONS {
        let child = GetDlgItem(hwnd, id);
        SetWindowTextW(child, wide(&view.name(id)).as_ptr());
        EnableWindow(child, view.enabled(id) as i32);
    }
    RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
    notify(false);
}

unsafe fn perform(action: Action) {
    let mut view = STATE.get();
    if view.busy || QUITTING.get() {
        return;
    }
    if PREVIEW {
        view.status.protected = Some(match action {
            Action::Toggle => !view.status.protected.unwrap_or(false),
            Action::Protect => true,
            Action::Full => false,
        });
        STATE.set(view);
        sync();
        return;
    }
    let destination = WINDOW.get() as usize;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    match thread::Builder::new()
        .name("charging-policy".into())
        .spawn(move || {
            let result = charging::apply(action);
            if tx.send(result).is_ok() {
                PostMessageW(destination as HWND, DONE, 0, 0);
            }
        }) {
        Ok(_) => {
            view.busy = true;
            STATE.set(view);
            RESULT.with(|slot| *slot.borrow_mut() = Some(rx));
            sync();
        }
        Err(error) => warning(&format!("无法启动充电切换，{error}")),
    }
}

unsafe fn select(id: i32) {
    let view = STATE.get();
    if !view.enabled(id) {
        return;
    }
    match id {
        PROTECT => perform(Action::Protect),
        FULL => perform(Action::Full),
        REFRESH => sync(),
        MANAGER => {
            menu_motion::close(WINDOW.get());
            if !PREVIEW {
                if let Err(err) = charging::open_manager() {
                    warning(&err.to_string());
                }
            }
        }
        STARTUP => {
            if PREVIEW {
                STATE.set(View {
                    startup: !view.startup,
                    ..view
                });
            } else if let Err(error) = charging::set_startup(!view.startup) {
                warning(&format!("无法修改 Windows 启动项，{error}"));
            }
            sync();
        }
        EXIT => {
            QUITTING.set(true);
            menu_motion::hide(WINDOW.get());
            if !view.busy {
                PostQuitMessage(0);
            }
        }
        _ => (),
    }
}

fn scale(dpi: u32) -> f32 {
    dpi.max(96) as f32 / 96.
}
fn pixels(value: i32, k: f32) -> i32 {
    (value as f32 * k).round() as i32
}
unsafe fn pointer() -> POINT {
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    p
}

unsafe fn open(point: POINT) {
    if QUITTING.get() {
        return;
    }
    let hwnd = WINDOW.get();
    sync();
    KEYBOARD.set(false);
    let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    GetMonitorInfoW(monitor, &mut info);
    let mut xdpi = 96;
    let mut ydpi = 96;
    GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut xdpi, &mut ydpi);
    let k = scale(xdpi);
    let (w, h) = (pixels(ui::SIZE.0, k), pixels(ui::SIZE.1, k));
    let gap = pixels(8, k);
    let area = info.rcWork;
    let y = if point.y - h - gap >= area.top {
        point.y - h - gap
    } else {
        point.y + gap
    };
    let x = (point.x - w + pixels(18, k))
        .clamp(area.left + gap, (area.right - w - gap).max(area.left + gap));
    let y = y.clamp(area.top + gap, (area.bottom - h - gap).max(area.top + gap));
    SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
    menu_motion::open(hwnd, point, k);
    SetForegroundWindow(hwnd);
    SetFocus(hwnd);
}

unsafe fn layout(hwnd: HWND, create: bool) -> io::Result<()> {
    let k = scale(GetDpiForWindow(hwnd));
    for (id, x, y, wid, hei) in BUTTONS {
        let (x, y, wid, hei) = (pixels(x, k), pixels(y, k), pixels(wid, k), pixels(hei, k));
        if create {
            let child = CreateWindowExW(
                0,
                w!("BUTTON"),
                wide(&STATE.get().name(id)).as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
                x,
                y,
                wid,
                hei,
                hwnd,
                id as usize as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            if child.is_null() || SetWindowSubclass(child, Some(button), 1, 0) == 0 {
                return Err(io::Error::last_os_error());
            }
        } else {
            SetWindowPos(
                GetDlgItem(hwnd, id),
                null_mut(),
                x,
                y,
                wid,
                hei,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    Ok(())
}

unsafe fn paint(hwnd: HWND, dc: HDC, id: i32, interaction: Interaction) {
    let mut rect = RECT::default();
    GetClientRect(hwnd, &mut rect);
    ui::paint(
        dc,
        id,
        STATE.get(),
        interaction,
        rect.right,
        rect.bottom,
        scale(GetDpiForWindow(hwnd)),
    );
}

unsafe extern "system" fn button(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE if HOT.get() != hwnd => {
            let prev = HOT.replace(hwnd);
            if !prev.is_null() {
                InvalidateRect(prev, null(), 0);
            }
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_MOUSELEAVE if HOT.get() == hwnd => {
            HOT.set(null_mut());
            InvalidateRect(hwnd, null(), 0);
        }
        WM_SETCURSOR if IsWindowEnabled(hwnd) != 0 => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            return 1;
        }
        WM_LBUTTONDOWN => {
            KEYBOARD.set(false);
        }
        WM_PRINTCLIENT => {
            paint(hwnd, wp as HDC, GetDlgCtrlID(hwnd), Interaction::default());
            return 0;
        }
        WM_ERASEBKGND => return 1,
        _ => (),
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

unsafe fn keyboard(msg: &MSG) -> bool {
    let hwnd = WINDOW.get();
    if GetAncestor(msg.hwnd, GA_ROOT) != hwnd {
        return false;
    }
    let key = msg.wParam as u16;
    let current = GetDlgCtrlID(GetFocus());
    match key {
        VK_ESCAPE => menu_motion::close(hwnd),
        VK_RETURN | VK_SPACE => {
            if current != 0 && msg.lParam & (1 << 30) == 0 {
                select(current);
            }
        }
        VK_TAB | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
            let items: Vec<_> = BUTTONS
                .into_iter()
                .filter(|&(id, ..)| STATE.get().enabled(id))
                .map(|(id, ..)| id)
                .collect();
            let prev = matches!(key, VK_UP | VK_LEFT)
                || (key == VK_TAB && GetKeyState(VK_SHIFT as i32) < 0);
            let i = items.iter().position(|&id| id == current);
            let next = if key == VK_HOME {
                0
            } else if key == VK_END {
                items.len() - 1
            } else if prev {
                (i.unwrap_or(0) + items.len() - 1) % items.len()
            } else {
                i.map_or(0, |i| (i + 1) % items.len())
            };
            KEYBOARD.set(true);
            SetFocus(GetDlgItem(hwnd, items[next]));
        }
        _ => return false,
    }
    true
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCCALCSIZE => return 0,
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            paint(hwnd, dc, 0, Interaction::default());
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_PRINTCLIENT => {
            paint(hwnd, wp as HDC, 0, Interaction::default());
            return 0;
        }
        WM_DRAWITEM if lp != 0 => {
            let i = &*(lp as *const DRAWITEMSTRUCT);
            paint(
                i.hwndItem,
                i.hDC,
                i.CtlID as i32,
                Interaction {
                    hot: HOT.get() == i.hwndItem,
                    down: i.itemState & ODS_SELECTED != 0,
                    focus: KEYBOARD.get() && GetFocus() == i.hwndItem,
                },
            );
            return 1;
        }
        WM_COMMAND if lp != 0 && wp >> 16 == BN_CLICKED as usize => {
            select((wp & 0xffff) as i32);
            return 0;
        }
        WM_ACTIVATE if wp & 0xffff == WA_INACTIVE as usize => {
            menu_motion::close(hwnd);
            return 0;
        }
        WM_CLOSE => {
            menu_motion::close(hwnd);
            return 0;
        }
        WM_SHOWWINDOW if wp == 0 => {
            HOT.set(null_mut());
        }
        WM_DPICHANGED if lp != 0 => {
            let rect = &*(lp as *const RECT);
            let k = scale((wp & 0xffff) as u32);
            SetWindowPos(
                hwnd,
                null_mut(),
                rect.left,
                rect.top,
                pixels(ui::SIZE.0, k),
                pixels(ui::SIZE.1, k),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = layout(hwnd, false);
            return 0;
        }
        WM_TIMER if wp == menu_motion::TIMER => {
            menu_motion::tick(hwnd);
            return 0;
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED if !WINDOW.get().is_null() => {
            sync();
        }
        TRAY => {
            let event = (lp & 0xffff) as u32;
            if (V4.get() && (event == NIN_SELECT || event == (NIN_SELECT | 1)))
                || (!V4.get() && event == WM_LBUTTONUP)
            {
                menu_motion::close(hwnd);
                perform(Action::Toggle);
            } else if (V4.get() && event == WM_CONTEXTMENU) || (!V4.get() && event == WM_RBUTTONUP)
            {
                let point = if V4.get() && wp as u32 != u32::MAX {
                    POINT {
                        x: wp as i16 as i32,
                        y: (wp >> 16) as i16 as i32,
                    }
                } else {
                    pointer()
                };
                open(point);
            }
            return 0;
        }
        OPEN => {
            open(pointer());
            return 0;
        }
        STATE_CHANGED => {
            sync();
            return 0;
        }
        DONE => {
            let result =
                RESULT.with(|slot| slot.borrow_mut().take().and_then(|rx| rx.try_recv().ok()));
            STATE.set(View {
                busy: false,
                ..STATE.get()
            });
            sync();
            if let Some(Err(error)) = result {
                warning(&error.to_string());
            }
            if QUITTING.get() {
                PostQuitMessage(0);
            }
            return 0;
        }
        WM_ENDSESSION if wp != 0 => {
            notify(true);
            PostQuitMessage(0);
            return 0;
        }
        m if m != 0 && m == TASKBAR.get() => {
            ADDED.set(false);
            notify(false);
            return 0;
        }
        _ => (),
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

pub fn run(show: bool) -> io::Result<()> {
    unsafe {
        let mutex = CreateMutexW(
            null(),
            0,
            if PREVIEW {
                w!("Local\\XiaomiChargingSwitcher.Preview.2")
            } else {
                w!("Local\\XiaomiChargingSwitcher_5A4D")
            },
        );
        if mutex.is_null() {
            return Err(io::Error::last_os_error());
        }
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        if exists {
            CloseHandle(mutex);
            if show {
                for _ in 0..20 {
                    let other = FindWindowW(CLASS, TITLE);
                    if !other.is_null() {
                        let mut pid = 0;
                        GetWindowThreadProcessId(other, &mut pid);
                        AllowSetForegroundWindow(pid);
                        PostMessageW(other, OPEN, 0, 0);
                        break;
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            }
            return Ok(());
        }
        let result = run_window(show);
        CloseHandle(mutex);
        result
    }
}

unsafe fn run_window(show: bool) -> io::Result<()> {
    let instance = GetModuleHandleW(null());
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        hInstance: instance,
        lpszClassName: CLASS,
        lpfnWndProc: Some(procedure),
        hIcon: resource_icon(1, GetDpiForSystem()),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    if RegisterClassExW(&wc) == 0 {
        return Err(io::Error::last_os_error());
    }
    STATE.set(View {
        status: if PREVIEW {
            Status {
                protected: Some(true),
                threshold: Some(80),
            }
        } else {
            charging::status()
        },
        startup: !PREVIEW && charging::startup_enabled(),
        light: system_light(),
        busy: false,
    });
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        CLASS,
        TITLE,
        WS_POPUP | WS_CLIPCHILDREN,
        0,
        0,
        ui::SIZE.0,
        ui::SIZE.1,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if hwnd.is_null() {
        return Err(io::Error::last_os_error());
    }
    WINDOW.set(hwnd);
    let policy = DWMNCRP_DISABLED;
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_NCRENDERING_POLICY as u32,
        (&policy as *const i32).cast(),
        4,
    );
    layout(hwnd, true)?;
    TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
    sync();
    if show {
        open(pointer());
    }
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.message == WM_KEYDOWN && keyboard(&msg) {
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    menu_motion::shutdown(hwnd);
    notify(true);
    DestroyWindow(hwnd);
    Ok(())
}
