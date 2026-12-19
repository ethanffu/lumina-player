//! Windows system tray service using `Shell_NotifyIconW`.
//!
//! Runs a dedicated hidden top-level window and `GetMessageW` loop on its own
//! thread (never touching GPUI's event loop). The window is created without
//! `WS_VISIBLE` and is never shown; it uses a null parent instead of
//! `HWND_MESSAGE` because message-only windows do not receive Explorer's
//! broadcast `TaskbarCreated` message. The public contract mirrors the Linux
//! `TrayService`:
//!
//! * [`TrayService::start`] spawns the tray thread with a command channel;
//! * [`TrayService::update`] pushes window visibility, playback state,
//!   tooltip fields and localized labels;
//! * [`TrayService::is_watcher_active`] reports whether the icon was
//!   successfully added to the shell notification area;
//! * [`TrayService::shutdown`] removes the icon, destroys the window and
//!   unregisters the window class.
//!
//! When the shell is unavailable (for example Explorer is not running),
//! `Shell_NotifyIconW` failures are logged at debug level and the service
//! degrades to a no-op without panicking. The hidden top-level tray window
//! registers the `TaskbarCreated` message broadcast by Explorer and re-adds
//! the icon with the current state when it receives that broadcast; state
//! updates also retry `NIM_ADD` when `NIM_MODIFY` fails. Explorer-restart
//! recovery remains unverified on a real Windows 10/11 device.
//!
//! The icon is loaded by [`crate::windows::app_icon`] (embedded application
//! icon resource, then `ExtractIconW` from the running executable, then the
//! shared `IDI_APPLICATION` fallback).
//!
//! Pure formatting/mapping/state-diff logic lives in
//! `crate::windows::tray_logic` and is tested on Linux.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::Sender;
use windows_sys::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW, GetWindowLongPtrW,
    HICON, MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW,
    SetForegroundWindow, SetWindowLongPtrW, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx,
    TranslateMessage, UnregisterClassW, WM_CONTEXTMENU, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP,
    WNDCLASSEXW,
};

use crate::PlatformCommand;

use crate::windows::app_icon;
use crate::windows::tray_logic;
pub use crate::windows::tray_logic::{
    MENU_ID_NEXT, MENU_ID_PLAY_PAUSE, MENU_ID_PREVIOUS, MENU_ID_QUIT, MENU_ID_SHOW_HIDE,
    TOOLTIP_BUFFER_LEN, TRAY_ICON_ID, TrayAction, TrayIconOperation, TrayLabels, TrayMenuCommand,
    TrayState, WM_TRAY_CALLBACK, WM_TRAY_UPDATE,
};

const SHUTDOWN_WAIT_TIMEOUT: Duration = Duration::from_millis(500);

static NEXT_CLASS_ID: AtomicU32 = AtomicU32::new(0);

impl From<&crate::TrayLabels> for TrayLabels {
    fn from(labels: &crate::TrayLabels) -> Self {
        Self {
            show: labels.show.clone(),
            hide: labels.hide.clone(),
            play: labels.play.clone(),
            pause: labels.pause.clone(),
            next: labels.next.clone(),
            previous: labels.previous.clone(),
            quit: labels.quit.clone(),
            tooltip_title: labels.tooltip_title.clone(),
            tooltip_description: labels.tooltip_description.clone(),
        }
    }
}

impl TrayState {
    /// Build the Windows tray state from shared `PlatformBridge::update`
    /// inputs, matching the Linux `TrayState` computation.
    pub fn from_shared(
        window_visible: bool,
        playing: bool,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
        labels: &crate::TrayLabels,
    ) -> Self {
        let labels: TrayLabels = labels.into();
        let (tooltip_title, tooltip_description) =
            tray_logic::tooltip_fields(title, artist, album, &labels);
        Self {
            visible: window_visible,
            playing,
            tooltip_title,
            tooltip_description,
            labels,
        }
    }
}

fn platform_command(action: TrayAction) -> PlatformCommand {
    match action.menu_command() {
        TrayMenuCommand::ToggleWindow => PlatformCommand::ToggleWindow,
        TrayMenuCommand::TogglePlayPause => PlatformCommand::TogglePlayPause,
        TrayMenuCommand::Next => PlatformCommand::Next,
        TrayMenuCommand::Previous => PlatformCommand::Previous,
        TrayMenuCommand::Quit => PlatformCommand::Quit,
    }
}

/// Handle to the background Windows tray service.
///
/// Never fails at startup: if the shell notification area is unavailable the
/// service logs at debug level and stays inactive.
pub struct TrayService {
    pending: Arc<Mutex<PendingUpdate>>,
    hwnd: Arc<AtomicUsize>,
    watcher_active: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
    done_rx: Mutex<Option<Receiver<()>>>,
}

struct PendingUpdate {
    state: TrayState,
    dirty: bool,
}

impl TrayService {
    /// Start the tray worker thread with default labels/state.
    pub fn start(commands: Sender<PlatformCommand>) -> Self {
        let pending = Arc::new(Mutex::new(PendingUpdate {
            state: TrayState::default(),
            dirty: true,
        }));
        let hwnd = Arc::new(AtomicUsize::new(0));
        let watcher_active = Arc::new(AtomicBool::new(false));
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<()>(1);

        let thread_pending = pending.clone();
        let thread_hwnd = hwnd.clone();
        let thread_active = watcher_active.clone();
        let thread = thread::Builder::new()
            .name("lumina-win-tray".into())
            .spawn(move || {
                run_tray(commands, thread_pending, thread_hwnd, thread_active);
                let _ = done_tx.send(());
            })
            .ok();

        Self {
            pending,
            hwnd,
            watcher_active,
            thread: Mutex::new(thread),
            done_rx: Mutex::new(Some(done_rx)),
        }
    }

    /// Push new dynamic tray state (non-blocking; Win32 runs on the tray
    /// thread).
    pub fn update(&self, state: TrayState) {
        {
            let mut pending = self
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            pending.state = state;
            pending.dirty = true;
        }
        let hwnd = self.hwnd.load(Ordering::SeqCst);
        if hwnd != 0 {
            // SAFETY: hwnd is a live worker window owned by the tray thread;
            // PostMessageW fails harmlessly if it has been destroyed.
            unsafe {
                PostMessageW(hwnd as HWND, WM_TRAY_UPDATE, 0, 0);
            }
        }
    }

    /// True when the notification-area icon is currently added to the shell.
    pub fn is_watcher_active(&self) -> bool {
        self.watcher_active.load(Ordering::Acquire)
    }

    /// Stop the tray worker and remove the icon/window/class. Waits only
    /// briefly for the worker and detaches it if a shell call outlives the
    /// deadline so UI shutdown never hangs.
    pub fn shutdown(&mut self) {
        let hwnd = self.hwnd.swap(0, Ordering::SeqCst);
        if hwnd != 0 {
            // SAFETY: see `update`; posts the shutdown message to the worker.
            unsafe {
                PostMessageW(hwnd as HWND, tray_logic::WM_TRAY_SHUTDOWN, 0, 0);
            }
        }
        let thread = self
            .thread
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        let done_rx = self
            .done_rx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(thread) = thread {
            let finished = match done_rx {
                Some(rx) => !matches!(
                    rx.recv_timeout(SHUTDOWN_WAIT_TIMEOUT),
                    Err(RecvTimeoutError::Timeout)
                ),
                None => false,
            };
            if finished {
                let _ = thread.join();
            } else {
                tracing::warn!(
                    timeout_ms = SHUTDOWN_WAIT_TIMEOUT.as_millis(),
                    "Windows tray worker did not stop before timeout; detaching"
                );
            }
        }
        self.watcher_active.store(false, Ordering::Release);
    }
}

impl Drop for TrayService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_wide(destination: &mut [u16], source: &[u16]) {
    destination.fill(0);
    for (slot, unit) in destination.iter_mut().zip(source.iter()) {
        *slot = *unit;
    }
}

fn take_pending(pending: &Mutex<PendingUpdate>) -> Option<TrayState> {
    let mut guard = pending
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.dirty {
        guard.dirty = false;
        Some(guard.state.clone())
    } else {
        None
    }
}

struct TrayWindowContext {
    commands: Sender<PlatformCommand>,
    pending: Arc<Mutex<PendingUpdate>>,
    watcher_active: Arc<AtomicBool>,
    state: TrayState,
    hwnd: HWND,
    hicon: HICON,
    taskbar_created: u32,
    icon_added: bool,
    window_alive: bool,
}

fn run_tray(
    commands: Sender<PlatformCommand>,
    pending: Arc<Mutex<PendingUpdate>>,
    hwnd_slot: Arc<AtomicUsize>,
    watcher_active: Arc<AtomicBool>,
) {
    let class_name = wide(&format!(
        "LuminaPlayerTrayWindow_{}_{}",
        std::process::id(),
        NEXT_CLASS_ID.fetch_add(1, Ordering::Relaxed)
    ));
    // SAFETY: null module name requests the current executable's module.
    let module = unsafe { GetModuleHandleW(null()) };
    let app_icon = app_icon::AppIcon::load();
    let hicon = app_icon.handle();
    tracing::debug!(source = ?app_icon.source(), "Windows tray icon loaded");
    let taskbar_created_message = tray_logic::taskbar_created_message_wide();
    // SAFETY: message name is NUL-terminated UTF-16 and lives for the call.
    let taskbar_created = unsafe { RegisterWindowMessageW(taskbar_created_message.as_ptr()) };
    if taskbar_created == 0 {
        tracing::debug!("Windows tray: RegisterWindowMessageW(TaskbarCreated) failed");
    }

    let window_class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(tray_window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: module,
        hIcon: hicon,
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: hicon,
    };
    // SAFETY: window_class and class_name are valid for the call.
    let atom = unsafe { RegisterClassExW(&window_class) };
    if atom == 0 {
        // SAFETY: GetLastError has no preconditions.
        let error = unsafe { GetLastError() };
        if error != ERROR_CLASS_ALREADY_EXISTS {
            tracing::debug!(error, "Windows tray unavailable: RegisterClassExW failed");
            watcher_active.store(false, Ordering::Release);
            return;
        }
    }
    let registered_class = atom != 0;

    let mut context = TrayWindowContext {
        commands,
        pending: pending.clone(),
        watcher_active: watcher_active.clone(),
        state: TrayState::default(),
        hwnd: null_mut(),
        hicon,
        taskbar_created,
        icon_added: false,
        window_alive: false,
    };
    // Hidden top-level window (null parent, no `WS_VISIBLE`, never shown):
    // unlike an `HWND_MESSAGE` message-only window, it receives Explorer's
    // broadcast `TaskbarCreated` message. `context` stays alive on this stack
    // frame until after the window is destroyed and the message loop exits;
    // `app_icon` outlives the window and its icon handle is used by
    // `context.hicon`.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            &context as *const TrayWindowContext as *const c_void,
        )
    };
    if hwnd.is_null() {
        // SAFETY: GetLastError has no preconditions.
        let error = unsafe { GetLastError() };
        tracing::debug!(error, "Windows tray unavailable: CreateWindowExW failed");
        watcher_active.store(false, Ordering::Release);
        if registered_class {
            // SAFETY: class was registered by this thread above.
            unsafe {
                UnregisterClassW(class_name.as_ptr(), module);
            }
        }
        return;
    }

    // Publish the window handle before draining pending state so concurrent
    // `update()` calls either post a message or are observed by the drain.
    hwnd_slot.store(hwnd as usize, Ordering::SeqCst);
    if let Some(state) = take_pending(&pending) {
        apply_state(&mut context, state);
    }

    let mut message = MSG::default();
    loop {
        // SAFETY: message is valid; a null hwnd filter retrieves thread
        // messages for this window.
        let result = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
        if result == 0 {
            break;
        }
        if result == -1 {
            tracing::debug!("Windows tray message loop failed");
            break;
        }
        // SAFETY: message was populated by GetMessageW.
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    if context.icon_added {
        delete_tray_icon(context.hwnd);
        context.icon_added = false;
    }
    if context.window_alive {
        // SAFETY: window handle is owned by this thread and still alive.
        unsafe {
            DestroyWindow(context.hwnd);
        }
    }
    context.watcher_active.store(false, Ordering::Release);
    if registered_class {
        // SAFETY: class was registered by this thread above.
        unsafe {
            UnregisterClassW(class_name.as_ptr(), module);
        }
    }
    hwnd_slot.store(0, Ordering::SeqCst);
}

fn fill_ident_data(hwnd: HWND, hicon: HICON, state: &TrayState) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_MESSAGE | NIF_TIP | if hicon.is_null() { 0 } else { NIF_ICON },
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: hicon,
        ..Default::default()
    };
    let tip = tray_logic::tooltip_wide(state);
    copy_wide(&mut data.szTip, &tip);
    data
}

fn add_tray_icon(context: &TrayWindowContext, state: &TrayState) -> bool {
    let data = fill_ident_data(context.hwnd, context.hicon, state);
    // SAFETY: data is a valid NOTIFYICONDATAW for the lifetime of the call.
    let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &data) != 0 };
    if ok {
        tracing::debug!("Windows tray icon added");
    } else {
        tracing::debug!("Windows tray icon unavailable: Shell_NotifyIconW(NIM_ADD) failed");
    }
    ok
}

fn modify_tray_tooltip(context: &TrayWindowContext, state: &TrayState) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: context.hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_TIP,
        ..Default::default()
    };
    let tip = tray_logic::tooltip_wide(state);
    copy_wide(&mut data.szTip, &tip);
    // SAFETY: data is a valid NOTIFYICONDATAW for the lifetime of the call.
    let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) != 0 };
    if !ok {
        tracing::debug!("Windows tray tooltip update failed: Shell_NotifyIconW(NIM_MODIFY) failed");
    }
    ok
}

fn delete_tray_icon(hwnd: HWND) {
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    // SAFETY: data identifies the icon previously added for this window.
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

fn apply_state(context: &mut TrayWindowContext, next_state: TrayState) {
    let previous = context.icon_added.then_some(&context.state);
    match tray_logic::decide_icon_operation(previous, Some(&next_state)) {
        TrayIconOperation::Add => {
            context.icon_added = add_tray_icon(context, &next_state);
            context
                .watcher_active
                .store(context.icon_added, Ordering::Release);
        }
        TrayIconOperation::Modify => {
            if modify_tray_tooltip(context, &next_state) {
                context.watcher_active.store(true, Ordering::Release);
            } else if add_tray_icon(context, &next_state) {
                // The shell may have restarted; re-adding recovers the icon.
                context.icon_added = true;
                context.watcher_active.store(true, Ordering::Release);
            } else {
                context.icon_added = false;
                context.watcher_active.store(false, Ordering::Release);
            }
        }
        TrayIconOperation::Delete => {
            if context.icon_added {
                delete_tray_icon(context.hwnd);
            }
            context.icon_added = false;
            context.watcher_active.store(false, Ordering::Release);
        }
        TrayIconOperation::None => {
            // Menu-only changes (visibility/playback/labels) are read when the
            // menu is rebuilt on right-click; the tooltip is unchanged.
        }
    }
    context.state = next_state;
}

fn show_context_menu(context: &TrayWindowContext, hwnd: HWND) {
    // SAFETY: creates an empty popup menu owned by this thread.
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    for (menu_id, action) in tray_logic::tray_menu_entries() {
        let label = wide(context.state.action_label(action));
        // SAFETY: menu is valid, label is NUL-terminated UTF-16, and
        // AppendMenuW copies the string.
        unsafe {
            AppendMenuW(menu, MF_STRING, menu_id as usize, label.as_ptr());
        }
    }
    let mut point = POINT::default();
    // SAFETY: point is a valid out-pointer.
    unsafe {
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
    }
    // SAFETY: menu is valid; `TPM_RETURNCMD` makes TrackPopupMenuEx return
    // the selected menu id directly instead of posting WM_COMMAND.
    let selected = unsafe {
        TrackPopupMenuEx(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            point.x,
            point.y,
            hwnd,
            null(),
        )
    };
    // Per MSDN, a null message after TrackPopupMenuEx ensures the menu
    // dismisses correctly when clicking outside it.
    // SAFETY: hwnd is a live window handle and the call only posts a message.
    unsafe {
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
    if selected > 0
        && let Some(action) = tray_logic::tray_action_for_menu_id(selected as u32)
    {
        let _ = context.commands.send(platform_command(action));
    }
}

unsafe extern "system" fn tray_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: GWLP_USERDATA stores a pointer to the stack context in
    // `run_tray`, which outlives this window and its message loop.
    let context_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut TrayWindowContext;
    let mut context = if context_ptr.is_null() {
        None
    } else {
        // SAFETY: pointer is valid for the window's lifetime.
        Some(unsafe { &mut *context_ptr })
    };
    let taskbar_created = context
        .as_deref()
        .map_or(0, |context| context.taskbar_created);

    match tray_logic::dispatch_tray_window_message(msg, taskbar_created) {
        tray_logic::TrayWindowDispatch::TaskbarCreated => {
            if let Some(context) = context.as_deref_mut() {
                // Explorer restarted and dropped every notification-area icon:
                // re-add with the latest state, or the last applied state when
                // no newer one is pending.
                let state = take_pending(&context.pending).unwrap_or_else(|| context.state.clone());
                context.icon_added = false;
                apply_state(context, state);
            }
            0
        }
        tray_logic::TrayWindowDispatch::Create => {
            // SAFETY: lParam is a CREATESTRUCTW pointer for WM_CREATE, and
            // lpCreateParams is the context pointer passed to CreateWindowExW.
            let pointer = unsafe {
                let create = &*(lparam as *const CREATESTRUCTW);
                create.lpCreateParams as *mut TrayWindowContext
            };
            if !pointer.is_null() {
                // SAFETY: pointer is the stack context in `run_tray`, valid
                // for the lifetime of the window.
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, pointer as isize);
                    let context = &mut *pointer;
                    context.hwnd = hwnd;
                    context.window_alive = true;
                }
            }
            0
        }
        tray_logic::TrayWindowDispatch::Update => {
            if let Some(context) = context
                && let Some(state) = take_pending(&context.pending)
            {
                apply_state(context, state);
            }
            0
        }
        tray_logic::TrayWindowDispatch::Callback => {
            if let Some(context) = context
                && wparam as u32 == TRAY_ICON_ID
            {
                match lparam as u32 {
                    WM_LBUTTONUP => {
                        let _ = context
                            .commands
                            .send(platform_command(TrayAction::ShowHide));
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_context_menu(context, hwnd),
                    _ => {}
                }
            }
            0
        }
        tray_logic::TrayWindowDispatch::Shutdown => {
            // Stop the loop; cleanup below removes the icon before destroying
            // the window so NIM_DELETE uses a valid hwnd.
            // SAFETY: PostQuitMessage has no preconditions.
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        tray_logic::TrayWindowDispatch::Destroy => {
            if let Some(context) = context {
                context.window_alive = false;
            }
            // SAFETY: PostQuitMessage has no preconditions.
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        tray_logic::TrayWindowDispatch::Default => {
            // SAFETY: forwards unhandled messages to the default window proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
