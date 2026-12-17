//! Tutto ciò che tocca le API di Windows.

use crate::{on_key, Key, BUSY, ENABLED};
use std::{
    mem::{size_of, zeroed},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        OnceLock,
    },
    thread::sleep,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    Networking::WinHttp::*,
    System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Threading::CreateMutexW},
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

/// marca i tasti iniettati da noi, per non rileggerli
const OURS: usize = 0x5445_5850;
const CF_UNICODETEXT: u32 = 13;
const WM_TRAY: u32 = WM_APP + 1;
const MENU_ENABLED: usize = 1;
const MENU_CONFIG: usize = 2;
const MENU_FUNCTIONS: usize = 3;
const MENU_QUIT: usize = 4;
const MENU_UPDATE: usize = 5;
/// chiude il programma da un altro thread (aggiornamento installato)
const WM_QUIT_APP: u32 = WM_APP + 2;
const TITLE: &str = "Text Expander";

/// numero della risorsa in app.rc
const ICON_RESOURCE: usize = 1;

struct Ui {
    dir: PathBuf,
    icon: usize,
    icon_off: usize,
    taskbar_created: u32,
}
static UI: OnceLock<Ui> = OnceLock::new();
static MUTEX: AtomicUsize = AtomicUsize::new(0);

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

pub fn single_instance() -> bool {
    unsafe {
        let mutex = CreateMutexW(null(), 0, wide("Local\\TextExpanderRust").as_ptr());
        MUTEX.store(mutex as usize, SeqCst);
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Libera l'istanza unica: serve prima di avviare la versione aggiornata.
pub fn release_instance() {
    let mutex = MUTEX.swap(0, SeqCst);
    if mutex != 0 {
        unsafe { CloseHandle(mutex as HANDLE) };
    }
}

// ---------------------------------------------------------------- dialoghi

/// Messaggio da qualsiasi thread.
pub fn message(text: &str, error: bool) {
    let icon = if error { MB_ICONERROR } else { MB_ICONINFORMATION };
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide(TITLE).as_ptr(), icon | MB_SETFOREGROUND | MB_TOPMOST) };
}

/// Domanda Sì/No da qualsiasi thread.
pub fn ask(text: &str) -> bool {
    let flags = MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND | MB_TOPMOST;
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide(TITLE).as_ptr(), flags) == IDYES }
}

/// Chiede al thread principale di chiudere il programma.
pub fn quit(window: usize) {
    unsafe { PostMessageW(window as HWND, WM_QUIT_APP, 0, 0) };
}

// ---------------------------------------------------------------- rete

struct Internet(*mut std::ffi::c_void);

impl Internet {
    fn new(handle: *mut std::ffi::c_void) -> Result<Internet, String> {
        if handle.is_null() {
            Err("Impossibile contattare il server.".into())
        } else {
            Ok(Internet(handle))
        }
    }
}

impl Drop for Internet {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// GET bloccante con WinHTTP: proxy di sistema e certificati verificati da Windows.
/// Va chiamata fuori dal thread dell'hook.
pub fn http_get(url: &str, max: usize) -> Result<Vec<u8>, String> {
    let parts = crate::update::split_url(url).ok_or_else(|| format!("Indirizzo non valido: {url}"))?;
    let offline = "Impossibile contattare il server.";
    unsafe {
        let agent = wide(format!("TextExpander/{}", crate::update::CURRENT));
        let session = Internet::new(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 30_000, 30_000);
        let connection = Internet::new(WinHttpConnect(session.0, wide(parts.host).as_ptr(), parts.port, 0))?;
        let flags = if parts.secure { WINHTTP_FLAG_SECURE } else { 0 };
        let request = Internet::new(WinHttpOpenRequest(
            connection.0,
            wide("GET").as_ptr(),
            wide(parts.path).as_ptr(),
            null(),
            null(),
            null(),
            flags,
        ))?;
        if WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, null_mut()) == 0
        {
            return Err(offline.into());
        }
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        let info = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        if WinHttpQueryHeaders(request.0, info, null(), &mut status as *mut u32 as _, &mut size, null_mut()) == 0 {
            return Err(offline.into());
        }
        if status != 200 {
            return Err(format!("Il server ha risposto {status}."));
        }
        let mut body = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            if WinHttpReadData(request.0, chunk.as_mut_ptr() as _, chunk.len() as u32, &mut read) == 0 {
                return Err("Download interrotto.".into());
            }
            if read == 0 {
                return Ok(body);
            }
            body.extend_from_slice(&chunk[..read as usize]);
            if body.len() > max {
                return Err("Il file scaricato è troppo grande.".into());
            }
        }
    }
}

// ---------------------------------------------------------------- tastiera

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let message = wparam as u32;
    if code >= 0 && (message == WM_KEYDOWN || message == WM_SYSKEYDOWN) {
        let event = &*(lparam as *const KBDLLHOOKSTRUCT);
        if event.dwExtraInfo != OURS && !BUSY.load(SeqCst) {
            if let Some(key) = translate(event) {
                on_key(key);
            }
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}

unsafe fn down(vk: VIRTUAL_KEY) -> bool {
    GetAsyncKeyState(vk as i32) < 0
}

unsafe fn translate(event: &KBDLLHOOKSTRUCT) -> Option<Key> {
    let vk = event.vkCode as VIRTUAL_KEY;
    match vk {
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU | VK_LMENU
        | VK_RMENU | VK_LWIN | VK_RWIN | VK_CAPITAL => return None,
        _ => {}
    }
    // AltGr = Ctrl + Alt destro: è testo, non una scorciatoia
    // (Windows tratta come AltGr anche Ctrl + Alt sinistro)
    let altgr = down(VK_RMENU) || (down(VK_CONTROL) && down(VK_MENU));
    if (down(VK_CONTROL) && !altgr) || down(VK_LWIN) || down(VK_RWIN) {
        return Some(Key::Reset);
    }
    match vk {
        VK_SPACE => return Some(Key::Space),
        VK_BACK => return Some(Key::Backspace),
        VK_RETURN | VK_TAB | VK_ESCAPE | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR
        | VK_NEXT | VK_DELETE => return Some(Key::Reset),
        // carattere inviato direttamente da un altro programma
        VK_PACKET => return char::from_u32(event.scanCode).map(Key::Char),
        _ => {}
    }

    let mut state = [0u8; 256];
    if down(VK_SHIFT) {
        state[VK_SHIFT as usize] = 0x80;
    }
    if altgr {
        state[VK_CONTROL as usize] = 0x80;
        state[VK_MENU as usize] = 0x80;
        state[VK_RMENU as usize] = 0x80;
    }
    state[VK_CAPITAL as usize] = (GetKeyState(VK_CAPITAL as i32) & 1) as u8;

    let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), null_mut()));
    let mut out = [0u16; 8];
    // flag 4: non alterare lo stato della tastiera (tasti morti delle altre app)
    let n = ToUnicodeEx(event.vkCode, event.scanCode, state.as_ptr(), out.as_mut_ptr(), out.len() as i32, 4, layout);
    if n != 1 {
        return None;
    }
    char::from_u32(out[0] as u32).filter(|c| !c.is_control()).map(Key::Char)
}

fn input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
    if vk == VK_LEFT {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: OURS },
        },
    }
}

fn send(inputs: &[INPUT]) {
    if !inputs.is_empty() {
        unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
    }
}

fn tap(vk: VIRTUAL_KEY, times: usize) {
    let inputs: Vec<INPUT> = (0..times).flat_map(|_| [input(vk, false), input(vk, true)]).collect();
    send(&inputs);
}

// ---------------------------------------------------------------- appunti

/// Gli appunti possono essere occupati da un altro programma: riproviamo.
unsafe fn open_clipboard(window: HWND) -> bool {
    for _ in 0..20 {
        if OpenClipboard(window) != 0 {
            return true;
        }
        sleep(Duration::from_millis(5));
    }
    false
}

unsafe fn get_clipboard(window: HWND) -> Option<Vec<u16>> {
    if !open_clipboard(window) {
        return None;
    }
    let mut text = None;
    let handle = GetClipboardData(CF_UNICODETEXT);
    if !handle.is_null() {
        let data = GlobalLock(handle) as *const u16;
        if !data.is_null() {
            let max = GlobalSize(handle) / 2;
            let len = (0..max).take_while(|&i| *data.add(i) != 0).count();
            text = Some(std::slice::from_raw_parts(data, len).to_vec());
            GlobalUnlock(handle);
        }
    }
    CloseClipboard();
    text
}

unsafe fn put(format: u32, data: &[u16]) -> bool {
    let handle = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
    if handle.is_null() {
        return false;
    }
    let target = GlobalLock(handle) as *mut u16;
    if !target.is_null() {
        std::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
        GlobalUnlock(handle);
        if !SetClipboardData(format, handle).is_null() {
            return true;
        }
    }
    GlobalFree(handle);
    false
}

/// `None` svuota gli appunti. Il contenuto è escluso dalla cronologia (Win+V).
unsafe fn set_clipboard(window: HWND, text: Option<&[u16]>) -> bool {
    if !open_clipboard(window) {
        return false;
    }
    EmptyClipboard();
    let mut ok = true;
    if let Some(text) = text {
        let mut data = text.to_vec();
        data.push(0);
        let exclude = RegisterClipboardFormatW(wide("ExcludeClipboardContentFromMonitorProcessing").as_ptr());
        put(exclude, &[0]);
        ok = put(CF_UNICODETEXT, &data);
    }
    CloseClipboard();
    ok
}

/// Cancella `erase` caratteri, incolla `text`, arretra il cursore di `back`.
pub fn replace(window: usize, erase: usize, text: &str, back: usize) {
    let window = window as HWND;
    // lasciamo che lo spazio di conferma arrivi all'applicazione
    sleep(Duration::from_millis(30));
    let old = unsafe { get_clipboard(window) };
    let new: Vec<u16> = text.encode_utf16().collect();
    // se gli appunti non sono disponibili non tocchiamo nulla
    if !unsafe { set_clipboard(window, Some(&new)) } {
        return;
    }
    tap(VK_BACK, erase);
    send(&[input(VK_CONTROL, false), input(b'V' as u16, false), input(b'V' as u16, true), input(VK_CONTROL, true)]);
    // l'app incolla in modo asincrono: aspettiamo prima di muovere il cursore
    // e di ripristinare gli appunti
    sleep(Duration::from_millis(120));
    tap(VK_LEFT, back);
    unsafe { set_clipboard(window, old.as_deref()) };
}

// ---------------------------------------------------------------- tray

unsafe fn tray(window: HWND, action: u32) {
    let Some(ui) = UI.get() else { return };
    let mut data: NOTIFYICONDATAW = zeroed();
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = window;
    data.uID = 1;
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = WM_TRAY;
    data.hIcon = if ENABLED.load(SeqCst) { ui.icon } else { ui.icon_off } as HICON;
    for (target, c) in data.szTip.iter_mut().zip(wide(TITLE)) {
        *target = c;
    }
    Shell_NotifyIconW(action, &data);
}

/// Apre un file in un editor. Il verbo "open" eseguirebbe i .js con Windows Script Host.
unsafe fn edit(path: &Path) {
    let file = wide(path);
    let result = ShellExecuteW(null_mut(), wide("edit").as_ptr(), file.as_ptr(), null(), null(), SW_SHOWNORMAL);
    if result as usize <= 32 {
        let quoted = wide(format!("\"{}\"", path.display()));
        ShellExecuteW(null_mut(), null(), wide("notepad.exe").as_ptr(), quoted.as_ptr(), null(), SW_SHOWNORMAL);
    }
}

unsafe fn show_menu(window: HWND) {
    let Some(ui) = UI.get() else { return };
    let menu = CreatePopupMenu();
    let checked = if ENABLED.load(SeqCst) { MF_CHECKED } else { 0 };
    AppendMenuW(menu, MF_STRING | checked, MENU_ENABLED, wide("Attivo").as_ptr());
    AppendMenuW(menu, MF_STRING, MENU_CONFIG, wide("Apri configurazione").as_ptr());
    AppendMenuW(menu, MF_STRING, MENU_FUNCTIONS, wide("Apri funzioni").as_ptr());
    AppendMenuW(menu, MF_STRING, MENU_UPDATE, wide("Controlla aggiornamenti").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, MENU_QUIT, wide("Esci").as_ptr());

    let mut point: POINT = zeroed();
    GetCursorPos(&mut point);
    SetForegroundWindow(window);
    let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, point.x, point.y, 0, window, null());
    DestroyMenu(menu);

    match choice as usize {
        MENU_ENABLED => {
            ENABLED.fetch_xor(true, SeqCst);
            tray(window, NIM_MODIFY);
        }
        MENU_CONFIG => {
            crate::ensure_files(&ui.dir);
            edit(&ui.dir.join("config.json"));
        }
        MENU_FUNCTIONS => {
            crate::ensure_files(&ui.dir);
            edit(&ui.dir.join("functions.js"));
        }
        MENU_UPDATE => crate::update::check_now(window as usize),
        MENU_QUIT => {
            tray(window, NIM_DELETE);
            PostQuitMessage(0);
        }
        _ => {}
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_TRAY {
        if matches!(lparam as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
            show_menu(window);
        }
        return 0;
    }
    if message == WM_QUIT_APP {
        tray(window, NIM_DELETE);
        PostQuitMessage(0);
        return 0;
    }
    // Explorer è stato riavviato: ricreiamo l'icona
    if UI.get().is_some_and(|ui| ui.taskbar_created == message) {
        tray(window, NIM_ADD);
        return 0;
    }
    DefWindowProcW(window, message, wparam, lparam)
}

/// Crea finestra, icona e hook, poi gestisce i messaggi fino a "Esci".
pub fn run(dir: PathBuf, start_worker: impl FnOnce(PathBuf, usize)) {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("TextExpanderRust");
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let window =
            CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), instance, null());
        if window.is_null() {
            return;
        }

        let size = GetSystemMetrics(SM_CXSMICON);
        let icon = LoadImageW(instance, ICON_RESOURCE as *const u16, IMAGE_ICON, size, size, 0);
        let icon_off = CopyImage(icon, IMAGE_ICON, size, size, LR_MONOCHROME);
        let _ = UI.set(Ui {
            dir: dir.clone(),
            icon: icon as usize,
            icon_off: icon_off as usize,
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        });
        tray(window, NIM_ADD);
        start_worker(dir, window as usize);

        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), instance, 0);
        if hook.is_null() {
            MessageBoxW(null_mut(), wide("Impossibile leggere la tastiera.").as_ptr(), class.as_ptr(), MB_ICONERROR);
            tray(window, NIM_DELETE);
            return;
        }
        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        UnhookWindowsHookEx(hook);
    }
}
