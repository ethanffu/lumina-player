//! Windows track-change notifications: WinRT toasts with a balloon fallback.
//!
//! Track changes are attempted first through a WinRT toast
//! (`Windows.UI.Notifications`, ToastGeneric XML) built from the existing
//! `windows` crate features (`UI_Notifications`, `Data_Xml_Dom`,
//! `Win32_System_Com`) without adding Windows App SDK or a new dependency.
//! The toast XML embeds a valid local artwork path as a percent-encoded
//! `file://` image (`appLogoOverride`); see [`notify_logic::toast_xml`].
//! When toast creation or `Show` fails, the notifier falls back to a classic
//! notification-area balloon (`Shell_NotifyIconW` `NIF_INFO`) anchored to a
//! dedicated hidden top-level window on its own worker thread. That window is
//! created without `WS_VISIBLE` and is never shown; it uses a null parent
//! instead of `HWND_MESSAGE` because message-only windows do not receive
//! Explorer's broadcast `TaskbarCreated` message. The public contract mirrors
//! the Linux `DesktopNotifier`:
//!
//! * [`DesktopNotifier::start`] spawns the notification worker;
//! * [`DesktopNotifier::notify`] queues a [`TrackNotification`] without
//!   blocking the UI thread;
//! * [`DesktopNotifier::shutdown`] removes the hidden icon, destroys the
//!   window and unregisters the window class.
//!
//! WinRT toasts are created with an explicit AppUserModelID
//! ([`TOAST_APP_ID`]). For an unpackaged Win32 executable, Windows requires an
//! identity registration for reliable toast delivery (normally a Start Menu
//! shortcut carrying `System.AppUserModel.ID`, plus a `ToastActivatorCLSID`
//! COM local server for notification activation when the app is not running).
//! The current unsigned packaging skeleton does not register that AppUserModelID
//! or COM activator yet, so on portable/unpackaged builds `CreateToastNotifierWithId`
//! or `Show` may fail (or the OS may suppress the toast); the notifier then
//! uses the balloon fallback. Balloons do not display `image_path` artwork,
//! so artwork is best-effort and actual display remains **UNVERIFIED** on a
//! Windows 10/11 device. See `docs/WINDOWS.md` for the tracked identity/COM
//! follow-up.
//!
//! Shell/Explorer failures (`Shell_NotifyIconW` returning false) are treated
//! as best-effort: they are logged at debug level and never panic. The balloon
//! uses a hidden icon (`NIS_HIDDEN`) so the notifier does not add a second
//! visible notification-area icon next to the tray icon.
//!
//! Clicking the balloon/notification icon callback forwards
//! [`PlatformCommand::Raise`] when the notifier was started with a command
//! sender ([`DesktopNotifier::start_with_commands`]); the shared
//! `PlatformBridge` now starts it with that sender. The toast path also
//! registers an in-process `Activated` handler for `Raise` best-effort, but
//! unpackaged toast activation still depends on OS/COM registration and is
//! device-unverified. The hidden top-level worker window also handles
//! Explorer's `TaskbarCreated` broadcast by forgetting the dropped hidden
//! anchor icon so the next balloon re-adds it on demand; Explorer-restart
//! recovery remains unverified on a real Windows 10/11 device.
//! Pure formatting/truncation/toast-XML logic lives in
//! `crate::windows::notify_logic`.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::Sender;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager, ToastNotifier};
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::core::{HSTRING, IInspectable};
use windows_sys::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_STATE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIS_HIDDEN, NOTIFYICONDATAW, NOTIFYICONDATAW_0, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetMessageW, GetWindowLongPtrW, HICON, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetWindowLongPtrW, TranslateMessage, UnregisterClassW, WM_CLOSE,
    WNDCLASSEXW,
};

use crate::PlatformCommand;
use crate::windows::app_icon;
use crate::windows::notify_logic::{self, WM_NOTIFY_CALLBACK, WM_NOTIFY_SHOW};
pub use crate::windows::notify_logic::{
    APP_ICON, APP_NAME, ARTWORK_PATH_SUPPORTED, BALLOON_ARTWORK_PATH_SUPPORTED,
    NOTIFICATION_TIMEOUT_MS, TOAST_APP_ID, TrackNotification, format_track_notification,
    format_track_notification_with_fallback,
};
use crate::windows::tray_logic;

const SHUTDOWN_WAIT_TIMEOUT: Duration = Duration::from_millis(500);
const NOTIFY_ICON_ID: u32 = 1;
const MAX_PENDING_NOTIFICATIONS: usize = 32;

static NEXT_CLASS_ID: AtomicU32 = AtomicU32::new(0);

/// Owns a successful `CoInitializeEx` call on the notifier worker thread so
/// WinRT toast activation runs on an initialized apartment and is balanced
/// before the thread exits.
struct ToastApartment {
    uninitialize: bool,
}

impl ToastApartment {
    fn acquire() -> windows::core::Result<Self> {
        // SAFETY: CoInitializeEx has no other preconditions; every successful
        // call (S_OK or S_FALSE) is balanced by CoUninitialize in Drop.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Ok(Self { uninitialize: true })
        } else if hr == RPC_E_CHANGED_MODE {
            // COM was already initialized on this thread in another apartment
            // by the host; continue without balancing this call.
            Ok(Self {
                uninitialize: false,
            })
        } else {
            Err(hr.into())
        }
    }
}

impl Drop for ToastApartment {
    fn drop(&mut self) {
        if self.uninitialize {
            // SAFETY: pairs the successful CoInitializeEx call on this thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Best-effort WinRT toast presenter. A failure to create the notifier or to
/// show a toast falls back to the balloon path; the notifier is disabled after
/// creation fails so an unpackaged/missing-identity host does not retry on
/// every track change.
struct ToastPresenter {
    notifier: Option<ToastNotifier>,
    last_toast: Option<ToastNotification>,
    commands: Option<Sender<PlatformCommand>>,
    disabled: bool,
}

impl ToastPresenter {
    fn new(com_ready: bool, commands: Option<Sender<PlatformCommand>>) -> Self {
        Self {
            notifier: None,
            last_toast: None,
            commands,
            disabled: !com_ready,
        }
    }

    fn try_show(&mut self, notification: &TrackNotification) -> bool {
        if self.disabled {
            return false;
        }
        if self.notifier.is_none() {
            let app_id = HSTRING::from(TOAST_APP_ID);
            match ToastNotificationManager::CreateToastNotifierWithId(&app_id) {
                Ok(notifier) => self.notifier = Some(notifier),
                Err(err) => {
                    tracing::debug!(
                        %err,
                        "WinRT toast notifier unavailable; falling back to balloon notifications"
                    );
                    self.disabled = true;
                    return false;
                }
            }
        }
        let Some(notifier) = self.notifier.as_ref() else {
            return false;
        };
        let xml = notify_logic::toast_xml(notification);
        let toast = match build_toast(&xml) {
            Ok(toast) => toast,
            Err(err) => {
                tracing::debug!(%err, "WinRT toast XML could not be loaded; falling back to balloons");
                return false;
            }
        };
        if let Some(commands) = self.commands.clone() {
            let handler =
                windows::Foundation::TypedEventHandler::<ToastNotification, IInspectable>::new(
                    move |_sender, _args| {
                        let _ = commands.send(PlatformCommand::Raise);
                        Ok(())
                    },
                );
            if let Err(err) = toast.Activated(&handler) {
                tracing::debug!(%err, "WinRT toast activation handler registration failed");
            }
        }
        match notifier.Show(&toast) {
            Ok(()) => {
                // Keep the latest toast (and its activation handler) alive
                // until the next toast replaces it.
                self.last_toast = Some(toast);
                tracing::debug!(
                    summary = %notification.summary,
                    "Windows WinRT toast notification sent"
                );
                true
            }
            Err(err) => {
                tracing::debug!(%err, "WinRT toast Show failed; falling back to balloons");
                false
            }
        }
    }
}

fn build_toast(xml: &str) -> windows::core::Result<ToastNotification> {
    let document = XmlDocument::new()?;
    document.LoadXml(&HSTRING::from(xml))?;
    ToastNotification::CreateToastNotification(&document)
}

/// Background Windows track-change notification worker. Never fails at
/// startup.
pub struct DesktopNotifier {
    queue: Arc<Mutex<VecDeque<TrackNotification>>>,
    hwnd: Arc<AtomicUsize>,
    thread: Mutex<Option<JoinHandle<()>>>,
    done_rx: Mutex<Option<Receiver<()>>>,
}

impl DesktopNotifier {
    /// Spawn the notification worker thread without a UI command sender.
    pub fn start() -> Self {
        Self::start_internal(None)
    }

    /// Spawn the notification worker thread with the shared UI command sender
    /// so clicking a balloon/notification forwards [`PlatformCommand::Raise`].
    pub fn start_with_commands(commands: Sender<PlatformCommand>) -> Self {
        Self::start_internal(Some(commands))
    }

    fn start_internal(commands: Option<Sender<PlatformCommand>>) -> Self {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let hwnd = Arc::new(AtomicUsize::new(0));
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<()>(1);

        let worker_queue = queue.clone();
        let worker_hwnd = hwnd.clone();
        let thread = thread::Builder::new()
            .name("lumina-win-notify".into())
            .spawn(move || {
                run_notifier(worker_queue, worker_hwnd, commands);
                let _ = done_tx.send(());
            })
            .ok();

        Self {
            queue,
            hwnd,
            thread: Mutex::new(thread),
            done_rx: Mutex::new(Some(done_rx)),
        }
    }

    /// Queue a notification (non-blocking; WinRT toast and Win32 shell calls
    /// happen off the UI thread).
    pub fn notify(&self, notification: TrackNotification) {
        {
            let mut queue = self
                .queue
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if queue.len() >= MAX_PENDING_NOTIFICATIONS {
                queue.pop_front();
            }
            queue.push_back(notification);
        }
        let hwnd = self.hwnd.load(Ordering::SeqCst);
        if hwnd != 0 {
            // SAFETY: hwnd is a live worker window owned by the notify thread;
            // PostMessageW fails harmlessly if it has been destroyed.
            unsafe {
                PostMessageW(hwnd as HWND, WM_NOTIFY_SHOW, 0, 0);
            }
        }
    }

    /// Stop the worker and wait briefly for it to exit, detaching it if a
    /// stuck shell call outlives the shutdown deadline.
    pub fn shutdown(&mut self) {
        let hwnd = self.hwnd.swap(0, Ordering::SeqCst);
        if hwnd != 0 {
            // SAFETY: see `notify`.
            unsafe {
                PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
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
                    "Windows notification worker did not stop before timeout; detaching"
                );
            }
        }
        self.queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }
}

impl Drop for DesktopNotifier {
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

fn pop_pending(queue: &Mutex<VecDeque<TrackNotification>>) -> Option<TrackNotification> {
    queue
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .pop_front()
}

fn has_pending(queue: &Mutex<VecDeque<TrackNotification>>) -> bool {
    !queue
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .is_empty()
}

struct NotifyWindowContext {
    queue: Arc<Mutex<VecDeque<TrackNotification>>>,
    commands: Option<Sender<PlatformCommand>>,
    toast: ToastPresenter,
    hwnd: HWND,
    hicon: HICON,
    taskbar_created: u32,
    icon_added: bool,
    window_alive: bool,
}

fn run_notifier(
    queue: Arc<Mutex<VecDeque<TrackNotification>>>,
    hwnd_slot: Arc<AtomicUsize>,
    commands: Option<Sender<PlatformCommand>>,
) {
    let class_name = wide(&format!(
        "LuminaPlayerNotifyWindow_{}_{}",
        std::process::id(),
        NEXT_CLASS_ID.fetch_add(1, Ordering::Relaxed)
    ));
    // WinRT toast activation needs an initialized COM apartment on this
    // worker thread; keep the guard alive until the message loop and window
    // cleanup finish. If initialization fails, toast attempts are skipped and
    // balloons remain the fallback.
    let toast_apartment = match ToastApartment::acquire() {
        Ok(apartment) => Some(apartment),
        Err(err) => {
            tracing::debug!(%err, "COM initialization failed; WinRT toasts disabled");
            None
        }
    };
    // SAFETY: null module name requests the current executable's module.
    let module = unsafe { GetModuleHandleW(null()) };
    let app_icon = app_icon::AppIcon::load();
    let hicon = app_icon.handle();
    let taskbar_created_message = tray_logic::taskbar_created_message_wide();
    // SAFETY: message name is NUL-terminated UTF-16 and lives for the call.
    let taskbar_created = unsafe { RegisterWindowMessageW(taskbar_created_message.as_ptr()) };

    let window_class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(notify_window_proc),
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
            tracing::debug!(
                error,
                "Windows notifications unavailable: RegisterClassExW failed"
            );
            return;
        }
    }
    let registered_class = atom != 0;

    let toast_commands = commands.clone();
    let mut context = NotifyWindowContext {
        queue: queue.clone(),
        commands,
        toast: ToastPresenter::new(toast_apartment.is_some(), toast_commands),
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
            &context as *const NotifyWindowContext as *const c_void,
        )
    };
    if hwnd.is_null() {
        // SAFETY: GetLastError has no preconditions.
        let error = unsafe { GetLastError() };
        tracing::debug!(
            error,
            "Windows notifications unavailable: CreateWindowExW failed"
        );
        if registered_class {
            // SAFETY: class was registered by this thread above.
            unsafe {
                UnregisterClassW(class_name.as_ptr(), module);
            }
        }
        return;
    }

    // Publish the handle before checking the queue so a concurrent `notify()`
    // either posts a message or is observed here.
    hwnd_slot.store(hwnd as usize, Ordering::SeqCst);
    if has_pending(&queue) {
        // SAFETY: hwnd is live; posts a message to this thread's window.
        unsafe {
            PostMessageW(hwnd, WM_NOTIFY_SHOW, 0, 0);
        }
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
            tracing::debug!("Windows notification message loop failed");
            break;
        }
        // SAFETY: message was populated by GetMessageW.
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    if context.icon_added {
        delete_balloon_icon(context.hwnd);
        context.icon_added = false;
    }
    if context.window_alive {
        // SAFETY: window handle is owned by this thread and still alive.
        unsafe {
            DestroyWindow(context.hwnd);
        }
    }
    if registered_class {
        // SAFETY: class was registered by this thread above.
        unsafe {
            UnregisterClassW(class_name.as_ptr(), module);
        }
    }
    hwnd_slot.store(0, Ordering::SeqCst);
}

fn add_balloon_icon(context: &NotifyWindowContext) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: context.hwnd,
        uID: NOTIFY_ICON_ID,
        uFlags: NIF_MESSAGE
            | NIF_TIP
            | NIF_STATE
            | if context.hicon.is_null() { 0 } else { NIF_ICON },
        uCallbackMessage: WM_NOTIFY_CALLBACK,
        hIcon: context.hicon,
        dwState: NIS_HIDDEN,
        dwStateMask: NIS_HIDDEN,
        ..Default::default()
    };
    let tip = wide(APP_NAME);
    copy_wide(&mut data.szTip, &tip);
    // SAFETY: data is a valid NOTIFYICONDATAW for the lifetime of the call.
    let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &data) != 0 };
    if !ok {
        tracing::debug!("Windows notification anchor icon unavailable: NIM_ADD failed");
    }
    ok
}

fn delete_balloon_icon(hwnd: HWND) {
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: NOTIFY_ICON_ID,
        ..Default::default()
    };
    // SAFETY: data identifies the hidden icon previously added for this hwnd.
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

fn modify_balloon(hwnd: HWND, notification: &TrackNotification) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: NOTIFY_ICON_ID,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO,
        Anonymous: NOTIFYICONDATAW_0 {
            uTimeout: notification.timeout_ms.max(0) as u32,
        },
        ..Default::default()
    };
    let title = notify_logic::balloon_title_wide(notification);
    copy_wide(&mut data.szInfoTitle, &title);
    let body = notify_logic::balloon_body_wide(notification);
    copy_wide(&mut data.szInfo, &body);
    // SAFETY: data is a valid NOTIFYICONDATAW for the lifetime of the call.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) != 0 }
}

fn show_next_notification(context: &mut NotifyWindowContext) {
    let Some(notification) = pop_pending(&context.queue) else {
        return;
    };
    if context.toast.try_show(&notification) {
        return;
    }
    if !context.icon_added {
        let added = add_balloon_icon(context);
        context.icon_added = added;
        if !added {
            return;
        }
    }
    if modify_balloon(context.hwnd, &notification) {
        tracing::debug!(
            summary = %notification.summary,
            "Windows balloon notification sent"
        );
        return;
    }
    // The shell may have restarted and dropped the icon; re-add once and
    // retry best-effort.
    let added = add_balloon_icon(context);
    context.icon_added = added;
    if added && !modify_balloon(context.hwnd, &notification) {
        tracing::debug!("Windows balloon notification unavailable: NIM_MODIFY failed");
    }
}

unsafe extern "system" fn notify_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: GWLP_USERDATA stores a pointer to the stack context in
    // `run_notifier`, which outlives this window and its message loop.
    let context_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut NotifyWindowContext;
    let mut context = if context_ptr.is_null() {
        None
    } else {
        // SAFETY: pointer is valid for the window's lifetime.
        Some(unsafe { &mut *context_ptr })
    };
    let taskbar_created = context
        .as_deref()
        .map_or(0, |context| context.taskbar_created);

    match notify_logic::dispatch_notify_window_message(msg, taskbar_created) {
        notify_logic::NotifyWindowDispatch::TaskbarCreated => {
            if let Some(context) = context.as_deref_mut() {
                // Explorer restarted and dropped the hidden anchor icon;
                // forget it and let the next balloon re-add it on demand.
                context.icon_added = false;
                if has_pending(&context.queue) {
                    // SAFETY: hwnd is live; schedule the next queued balloon.
                    unsafe {
                        PostMessageW(hwnd, WM_NOTIFY_SHOW, 0, 0);
                    }
                }
            }
            0
        }
        notify_logic::NotifyWindowDispatch::Create => {
            // SAFETY: lParam is a CREATESTRUCTW pointer for WM_CREATE, and
            // lpCreateParams is the context pointer passed to CreateWindowExW.
            let pointer = unsafe {
                let create = &*(lparam as *const CREATESTRUCTW);
                create.lpCreateParams as *mut NotifyWindowContext
            };
            if !pointer.is_null() {
                // SAFETY: pointer is the stack context in `run_notifier`,
                // valid for the lifetime of the window.
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, pointer as isize);
                    let context = &mut *pointer;
                    context.hwnd = hwnd;
                    context.window_alive = true;
                }
            }
            0
        }
        notify_logic::NotifyWindowDispatch::Show => {
            if let Some(context) = context {
                show_next_notification(context);
                if has_pending(&context.queue) {
                    // SAFETY: hwnd is live; schedule the next queued balloon.
                    unsafe {
                        PostMessageW(hwnd, WM_NOTIFY_SHOW, 0, 0);
                    }
                }
            }
            0
        }
        notify_logic::NotifyWindowDispatch::Callback => {
            if let Some(context) = context
                && wparam as u32 == NOTIFY_ICON_ID
                && notify_logic::is_balloon_click_lparam(lparam as u32)
                && let Some(commands) = &context.commands
            {
                let _ = commands.send(PlatformCommand::Raise);
            }
            0
        }
        notify_logic::NotifyWindowDispatch::Close => {
            // Stop the loop; cleanup below removes the icon before destroying
            // the window so NIM_DELETE uses a valid hwnd.
            // SAFETY: PostQuitMessage has no preconditions.
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        notify_logic::NotifyWindowDispatch::Destroy => {
            if let Some(context) = context {
                context.window_alive = false;
            }
            // SAFETY: PostQuitMessage has no preconditions.
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        notify_logic::NotifyWindowDispatch::Default => {
            // SAFETY: forwards unhandled messages to the default window proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
