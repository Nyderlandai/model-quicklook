//! Windows desktop integration. A non-visible window on the UI thread handles
//! file opens before a second process needs to create a GPU device.
use eframe::egui::Context;
use model_preview::{i18n::text, import};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    ffi::{OsStr, OsString},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::mpsc,
};
use windows_sys::Win32::{
    Foundation::*,
    System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};

const PACKET: usize = 0x4d515631;
const TRAY: u32 = WM_APP + 14;
const LIMIT: usize = 256 * 1024;
const CLASS: &str = "ModelQuicklook.Desktop.1";

pub enum Command {
    Open(Vec<PathBuf>),
    Preview(PathBuf),
    Exit,
}

struct Receiver {
    tx: mpsc::Sender<Command>,
    ctx: Option<Context>,
    window: HWND,
}

thread_local! {
    static RECEIVER:RefCell<Option<Receiver>>=const {RefCell::new(None)};
}

fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}

fn encode(paths: &[PathBuf]) -> Option<Vec<u16>> {
    let mut data = Vec::new();
    for p in paths {
        let path = std::path::absolute(p).ok()?;
        data.extend(wide(path));
        if data.len() * 2 > LIMIT {
            return None;
        }
    }
    if data.is_empty() {
        data.push(0);
    }
    Some(data)
}

fn decode(data: &[u16]) -> Option<Vec<PathBuf>> {
    if data.last() != Some(&0) || size_of_val(data) > LIMIT {
        return None;
    }
    let mut paths = Vec::new();
    for s in data[..data.len() - 1]
        .split(|&c| c == 0)
        .filter(|chunk| !chunk.is_empty())
    {
        let path = PathBuf::from(OsString::from_wide(s));
        if !path.is_absolute() || paths.len() >= 1024 {
            return None;
        }
        paths.push(path);
    }
    (paths.is_empty() || paths.iter().any(|p| import::is_model(p))).then_some(paths)
}

fn process_matches(pid: u32, exe: &Path) -> bool {
    // Avoid handing file paths to an unrelated window with the same class.
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if proc.is_null() {
            return false;
        }
        let mut buf = vec![0u16; 32768];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(proc);
        ok != 0
            && exe
                .as_os_str()
                .eq_ignore_ascii_case(OsString::from_wide(&buf[..size as usize]))
    }
}

fn send(window: HWND, exe: &Path, paths: &[PathBuf]) -> bool {
    let Some(data) = encode(paths) else {
        return false;
    };
    let packet = COPYDATASTRUCT {
        dwData: PACKET,
        cbData: size_of_val(data.as_slice()) as u32,
        lpData: data.as_ptr().cast_mut().cast(),
    };
    // The OS marshals WM_COPYDATA and the payload lives for the synchronous call.
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if !process_matches(pid, exe) {
            return false;
        }
        AllowSetForegroundWindow(pid);
        let mut ack = 0;
        SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            GetCurrentProcessId() as usize,
            &packet as *const _ as isize,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            1800,
            &mut ack,
        ) != 0
            && ack == 1
    }
}

fn deliver(command: Command) -> bool {
    let Some((window, ctx)) = RECEIVER.with_borrow(|receiver| {
        let receiver = receiver.as_ref()?;
        receiver.tx.send(command).ok()?;
        Some((receiver.window, receiver.ctx.clone()))
    }) else {
        return false;
    };
    if !window.is_null() {
        unsafe {
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            } else if IsWindowVisible(window) == 0 {
                ShowWindow(window, SW_SHOW);
            }
            SetForegroundWindow(window);
        }
    }
    if let Some(ctx) = ctx {
        ctx.request_repaint();
    }
    true
}

fn receive(pid: usize, packet: isize) -> bool {
    if packet == 0 || pid > u32::MAX as usize {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    if !process_matches(pid as u32, &exe) {
        return false;
    }
    // WM_COPYDATA is a system message. Validate the byte count before copying.
    let packet = unsafe { &*(packet as *const COPYDATASTRUCT) };
    let size = packet.cbData as usize;
    if packet.dwData != PACKET
        || !(2..=LIMIT).contains(&size)
        || !size.is_multiple_of(2)
        || packet.lpData.is_null()
    {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(packet.lpData.cast::<u8>(), size) };
    let data = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect::<Vec<_>>();
    decode(&data).is_some_and(|paths| deliver(Command::Open(paths)))
}

unsafe extern "system" fn messages(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => isize::from(receive(w, l)),
        TRAY => {
            match l as u32 {
                WM_LBUTTONUP => {
                    deliver(Command::Open(Vec::new()));
                }
                WM_RBUTTONUP => tray_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_TIMER if w == 1 => {
            peek();
            0
        }
        WM_CLOSE => 0,
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

pub struct Desktop {
    bridge: HWND,
    rx: mpsc::Receiver<Command>,
    tray: Option<NOTIFYICONDATAW>,
    primary: bool,
}

impl Desktop {
    /// None means an existing window acknowledged the request.
    pub fn start(paths: &[PathBuf], separate: bool) -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        let exe = std::env::current_exe().unwrap_or_default();
        let mut title = wide(&exe);
        let class = wide(CLASS);
        let mut primary = !separate;
        let bridge = unsafe {
            let mutex = CreateMutexW(null(), 0, wide(r"Local\ModelQuicklook.Gate.1").as_ptr());
            let locked = !mutex.is_null()
                && matches!(
                    WaitForSingleObject(mutex, 2000),
                    WAIT_OBJECT_0 | WAIT_ABANDONED
                );
            let existing = FindWindowExW(null_mut(), null_mut(), class.as_ptr(), title.as_ptr());
            if !separate && !existing.is_null() && send(existing, &exe, paths) {
                if locked {
                    ReleaseMutex(mutex);
                }
                if !mutex.is_null() {
                    CloseHandle(mutex);
                }
                return None;
            }
            if separate || !existing.is_null() {
                primary = false;
                title = wide(format!("Separate.{}", GetCurrentProcessId()));
            }
            let h = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(messages),
                hInstance: h,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                h,
                null(),
            );
            if locked {
                ReleaseMutex(mutex);
            }
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
            window
        };
        RECEIVER.with_borrow_mut(|r| {
            *r = Some(Receiver {
                tx,
                ctx: None,
                window: null_mut(),
            })
        });
        Some(Self {
            bridge,
            rx,
            tray: None,
            primary,
        })
    }

    pub fn attach(&mut self, cc: &eframe::CreationContext<'_>) {
        if let Ok(handle) = cc.window_handle()
            && let RawWindowHandle::Win32(h) = handle.as_raw()
        {
            RECEIVER.with_borrow_mut(|slot| {
                if let Some(r) = slot {
                    r.window = h.hwnd.get() as HWND;
                    r.ctx = Some(cc.egui_ctx.clone());
                }
            });
        }
    }

    pub fn next(&self) -> Option<Command> {
        self.rx.try_recv().ok()
    }

    pub fn resident(&self) -> bool {
        self.tray.is_some()
    }

    pub fn set_resident(&mut self, on: bool) -> bool {
        if self.resident() == on {
            return true;
        }
        unsafe {
            if !on {
                if let Some(icon) = self.tray.take() {
                    Shell_NotifyIconW(NIM_DELETE, &icon);
                    DestroyIcon(icon.hIcon);
                }
                return true;
            }
            if self.bridge.is_null() {
                return false;
            }
            let mut icon = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.bridge,
                uID: 1,
                uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
                uCallbackMessage: TRAY,
                ..Default::default()
            };
            let path = std::env::current_exe().unwrap_or_default();
            icon.hIcon = ExtractIconW(null_mut(), wide(path).as_ptr(), 0);
            if icon.hIcon as usize <= 1 {
                return false;
            }
            let label = wide("Model Quicklook");
            icon.szTip[..label.len()].copy_from_slice(&label);
            if Shell_NotifyIconW(NIM_ADD, &icon) == 0 {
                DestroyIcon(icon.hIcon);
                return false;
            }
            self.tray = Some(icon);
            true
        }
    }

    pub fn set_peek(&self, on: bool) {
        if self.bridge.is_null() || !self.primary {
            return;
        }
        unsafe {
            if on {
                SetTimer(self.bridge, 1, 24, None);
            } else {
                KillTimer(self.bridge, 1);
                SPACE_STATE.set(SpaceState::default());
            }
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.set_peek(false);
        self.set_resident(false);
        RECEIVER.with_borrow_mut(|slot| *slot = None);
        if !self.bridge.is_null() {
            unsafe {
                DestroyWindow(self.bridge);
            }
        }
    }
}

fn tray_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        AppendMenuW(menu, MF_STRING, 1, wide(text().restore_window).as_ptr());
        AppendMenuW(menu, MF_STRING, 2, wide(text().quit).as_ptr());
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        match choice {
            1 => {
                deliver(Command::Open(Vec::new()));
            }
            2 => {
                deliver(Command::Exit);
            }
            _ => {}
        }
    }
}

thread_local! {
    static SPACE_STATE:std::cell::Cell<SpaceState>=std::cell::Cell::default();
}

#[derive(Clone, Copy, Default)]
struct SpaceState {
    view: usize,
    held: bool,
}

impl SpaceState {
    fn sample(&mut self, view: usize, state: i16, modified: bool) -> bool {
        // A quick tap can start and finish between samples. Only consider it
        // when both observations belong to the same focused file list.
        let same = self.view == view;
        let pressed = state < 0;
        let released = same && !modified && !pressed && (self.held || state & 1 != 0);
        self.view = if modified { 0 } else { view };
        self.held = pressed && !modified;
        released
    }
}

fn class_is(hwnd: HWND, names: &[&str]) -> bool {
    let mut buffer = [0u16; 96];
    let n = unsafe { GetClassNameW(hwnd, buffer.as_mut_ptr(), 96) };
    n > 0
        && names
            .iter()
            .any(|s| s.encode_utf16().eq(buffer[..n as usize].iter().copied()))
}

fn explorer_focus() -> Option<HWND> {
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() || !class_is(window, &["CabinetWClass", "ExploreWClass"]) {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(0, &mut info) == 0
            || info.hwndActive != window
            || !class_is(
                info.hwndFocus,
                &["DirectUIHWND", "SysListView32", "SHELLDLL_DefView"],
            )
        {
            return None;
        }
        let mut focus = info.hwndFocus;
        while !focus.is_null() && focus != window {
            if class_is(focus, &["SHELLDLL_DefView"]) {
                return Some(focus);
            }
            focus = GetParent(focus);
        }
        None
    }
}

fn peek() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    // Opt-in, only when the Explorer file list owns focus. Never hook, block or
    // inject input. Trigger on release so the viewer doesn't close on arrival.
    let Some(view) = explorer_focus() else {
        SPACE_STATE.set(SpaceState::default());
        return;
    };
    let down = |key: u16| unsafe { GetAsyncKeyState(i32::from(key)) < 0 };
    let modified = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
        .into_iter()
        .any(down);
    let key = unsafe { GetAsyncKeyState(i32::from(VK_SPACE)) };
    let mut state = SPACE_STATE.get();
    let released = state.sample(view as usize, key, modified);
    SPACE_STATE.set(state);
    if released
        && let Ok(Some(path)) = selected_model(view)
        && explorer_focus() == Some(view)
    {
        deliver(Command::Preview(path));
    }
}

fn selected_model(focus: HWND) -> windows::core::Result<Option<PathBuf>> {
    use windows::{
        Win32::{
            System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, IServiceProvider},
            UI::Shell::{
                IFolderView2, IShellBrowser, IShellWindows, SID_STopLevelBrowser,
                SIGDN_FILESYSPATH, ShellWindows,
            },
        },
        core::{Interface, VARIANT},
    };
    // The main thread is a COM STA. Match the focused shell view (including
    // the current tab) before retrieving any selected filesystem path.
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        for i in 0..windows.Count()? {
            let Ok(dispatch) = windows.Item(&VARIANT::from(i)) else {
                continue;
            };
            let Ok(provider) = dispatch.cast::<IServiceProvider>() else {
                continue;
            };
            let Ok(browser) = provider.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else {
                continue;
            };
            let Ok(view) = browser.QueryActiveShellView() else {
                continue;
            };
            if !view.GetWindow().is_ok_and(|window| window.0 == focus) {
                continue;
            }
            let items = view.cast::<IFolderView2>()?.GetSelection(false)?;
            if items.GetCount()? != 1 {
                return Ok(None);
            }
            let raw = items.GetItemAt(0)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = PathBuf::from(OsString::from_wide(raw.as_wide()));
            CoTaskMemFree(Some(raw.0.cast()));
            return Ok(import::is_model(&path).then_some(path));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_preview_handles_taps_and_ignores_focus_changes() {
        let mut s = SpaceState::default();
        assert!(!s.sample(1, 1, false));
        assert!(s.sample(1, 1, false));
        assert!(!s.sample(1, -32768, false));
        assert!(s.sample(1, 0, false));
        assert!(!s.sample(1, 0, false));
        assert!(!s.sample(1, -32768, false));
        assert!(!s.sample(2, 1, false));
        assert!(!s.sample(2, 1, true));
        assert!(!s.sample(2, 0, false));
    }

    #[test]
    fn paths_round_trip_without_interpreting_switches() {
        let paths = vec![
            PathBuf::from(r"C:\临时\素材 1.glb"),
            PathBuf::from(r"C:\临时\素材.png"),
        ];
        assert_eq!(decode(&encode(&paths).unwrap()).unwrap(), paths);
        assert!(decode(&wide("--install-shell")).is_none());
        assert!(decode(&wide("relative.obj")).is_none());
        assert!(decode(&wide(r"C:\foo.exe")).is_none());
        assert!(decode(&[1, 2]).is_none());
        assert!(decode(&vec![0; LIMIT / 2 + 1]).is_none());
        assert!(decode(&[0]).unwrap().is_empty());
    }

    #[test]
    fn reuse_window_delivers_unicode_paths_and_restore() {
        let desktop = Desktop::start(&[], false).expect("test instance");
        assert!(!desktop.bridge.is_null());
        let paths = [
            PathBuf::from(r"C:\临时\シーン 2.obj"),
            PathBuf::from(r"C:\临时\color.mtl"),
        ];
        assert!(Desktop::start(&paths, false).is_none());
        assert!(matches!(desktop.next(),Some(Command::Open(v)) if v==paths));
        assert!(Desktop::start(&[], false).is_none());
        assert!(matches!(desktop.next(),Some(Command::Open(v)) if v.is_empty()));
        assert!(!send(
            desktop.bridge,
            Path::new(r"C:\other\unrelated.exe"),
            &paths
        ));
        assert!(desktop.next().is_none());
        assert!(!desktop.resident());
    }
}
