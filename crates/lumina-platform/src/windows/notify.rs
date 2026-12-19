//! Windows track-change notifications: gated WinRT toasts with a balloon fallback.
//!
//! Track changes use a classic notification-area balloon (`Shell_NotifyIconW`
//! `NIF_INFO`) by default. A WinRT toast (`Windows.UI.Notifications`,
//! ToastGeneric XML) is attempted only when the worker's COM apartment
//! initialized successfully **and** a Start Menu shortcut in the per-user or
//! all-users Programs folder confirms that `System.AppUserModel.ID` is
//! registered for [`TOAST_APP_ID`] (raw Shell property-store lookup without a
//! new crate feature/dependency). This gating prevents an unpackaged or
//! unregistered build from having Windows silently suppress a toast while the
//! existing balloon click-to-raise path is skipped.
//!
//! The toast XML builder (`notify_logic::toast_xml`) can embed a valid local
//! artwork path as a percent-encoded `file://` image (`appLogoOverride`). The
//! current unsigned packaging skeleton does not set that shortcut
//! AppUserModelID or register a `ToastActivatorCLSID` COM local server, so on
//! portable/unpackaged builds the notifier uses balloons directly and artwork
//! is not displayed; see [`ARTWORK_PATH_SUPPORTED`] and
//! [`TOAST_ARTWORK_XML_SUPPORTED`]. When a registered shortcut allows a toast
//! attempt, both synchronous `Show`/creation errors and an asynchronous
//! `ToastNotification::Failed` event schedule the balloon fallback for the
//! same notification (preserving metadata and balloon click-to-raise); stale
//! failures from a replaced toast are ignored. Cold toast activation still
//! needs a COM notification activator and remains **UNVERIFIED** on Windows
//! 10/11 devices.
//!
//! The balloon is anchored to a dedicated hidden top-level window on its own
//! worker thread. That window is created without `WS_VISIBLE` and is never
//! shown; it uses a null parent instead of `HWND_MESSAGE` because message-only
//! windows do not receive Explorer's broadcast `TaskbarCreated` message. The
//! public contract mirrors the Linux `DesktopNotifier`:
//!
//! * [`DesktopNotifier::start`] spawns the notification worker;
//! * [`DesktopNotifier::notify`] queues a [`TrackNotification`] without
//!   blocking the UI thread;
//! * [`DesktopNotifier::shutdown`] removes the hidden icon, destroys the
//!   window and unregisters the window class.
//!
//! Shell/Explorer failures (`Shell_NotifyIconW` returning false) are treated
//! as best-effort: they are logged at debug level and never panic. The balloon
//! uses a hidden icon (`NIS_HIDDEN`) so the notifier does not add a second
//! visible notification-area icon next to the tray icon.
//!
//! Clicking the balloon/notification icon callback forwards
//! [`PlatformCommand::Raise`] when the notifier was started with a command
//! sender ([`DesktopNotifier::start_with_commands`]); the shared
//! `PlatformBridge` starts it with that sender. The toast path also registers
//! an in-process `Activated` handler for `Raise` best-effort, but unpackaged
//! toast activation depends on OS/COM registration and is device-unverified.
//! The hidden top-level worker window also handles Explorer's `TaskbarCreated`
//! broadcast by forgetting the dropped hidden anchor icon so the next balloon
//! re-adds it on demand; Explorer-restart recovery remains unverified on a
//! real Windows 10/11 device. Pure formatting/truncation/toast-XML/decision
//! logic lives in `crate::windows::notify_logic`.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::Sender;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{
    ToastFailedEventArgs, ToastNotification, ToastNotificationManager, ToastNotifier,
};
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
    NOTIFICATION_TIMEOUT_MS, TOAST_APP_ID, TOAST_ARTWORK_XML_SUPPORTED, TrackNotification,
    format_track_notification, format_track_notification_with_fallback,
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

/// Best-effort WinRT toast presenter. The presenter is disabled unless the
/// COM apartment initialized and Start Menu shortcut registration confirmed
/// [`TOAST_APP_ID`]; otherwise every notification uses the balloon path
/// directly. A failure to create the notifier, load XML or call `Show` falls
/// back to balloons, and an asynchronous `Failed` event schedules a balloon
/// fallback for the same notification while preserving metadata and click
/// handling.
struct ToastPresenter {
    notifier: Option<ToastNotifier>,
    last_toast: Option<ToastNotification>,
    commands: Option<Sender<PlatformCommand>>,
    active_generation: Arc<AtomicU64>,
    next_generation: u64,
    disabled: bool,
}

impl ToastPresenter {
    fn new(
        com_ready: bool,
        app_id_registered: bool,
        commands: Option<Sender<PlatformCommand>>,
    ) -> Self {
        Self {
            notifier: None,
            last_toast: None,
            commands,
            active_generation: Arc::new(AtomicU64::new(0)),
            next_generation: 0,
            disabled: !notify_logic::should_attempt_toast(com_ready, app_id_registered),
        }
    }

    fn try_show(
        &mut self,
        notification: &TrackNotification,
        hwnd: usize,
        failed_notifications: Arc<Mutex<VecDeque<TrackNotification>>>,
    ) -> bool {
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
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        let generation = self.next_generation;
        let active_generation = self.active_generation.clone();
        active_generation.store(generation, Ordering::SeqCst);
        let failed_active_generation = active_generation.clone();
        let failed_notification = notification.clone();
        let failed_handler = windows::Foundation::TypedEventHandler::<
            ToastNotification,
            ToastFailedEventArgs,
        >::new(move |_sender, _args| {
            if notify_logic::should_schedule_failed_fallback(
                generation,
                failed_active_generation.load(Ordering::SeqCst),
            ) {
                tracing::debug!(
                    summary = %failed_notification.summary,
                    "WinRT toast failed asynchronously; scheduling balloon fallback"
                );
                let mut queue = failed_notifications
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if queue.len() >= MAX_PENDING_NOTIFICATIONS {
                    queue.pop_front();
                }
                queue.push_back(failed_notification.clone());
                drop(queue);
                // SAFETY: hwnd is the live notify worker window; if it
                // has been destroyed PostMessageW fails harmlessly.
                unsafe {
                    PostMessageW(hwnd as HWND, notify_logic::WM_NOTIFY_FALLBACK, 0, 0);
                }
            } else {
                tracing::debug!(
                    generation,
                    "Ignoring stale WinRT toast failure for a replaced toast"
                );
            }
            Ok(())
        });
        if let Err(err) = toast.Failed(&failed_handler) {
            tracing::debug!(%err, "WinRT toast Failed handler registration failed");
        }
        match notifier.Show(&toast) {
            Ok(()) => {
                // Keep the latest toast (and its activation/failure handlers)
                // alive until the next toast replaces it.
                self.last_toast = Some(toast);
                tracing::debug!(
                    summary = %notification.summary,
                    "Windows WinRT toast notification sent"
                );
                true
            }
            Err(err) => {
                active_generation.store(0, Ordering::SeqCst);
                tracing::debug!(%err, "WinRT toast Show failed; falling back to balloons");
                false
            }
        }
    }
}

/// Start Menu shortcut AppUserModelID registration probe for toast gating.
///
/// Uses the already-enabled `Win32_UI_Shell`/`Win32_System_Com` bindings plus
/// local raw FFI for `SHGetPropertyStoreFromParsingName`/`PropVariantClear`
/// (no new manifest dependency or feature). Any failure is treated as
/// unregistered so the safe balloon path is used.
mod toast_registration {
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    use windows::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::FOLDERID_CommonPrograms;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Programs, SHGetKnownFolderPath};
    use windows_sys::core::{GUID, PWSTR};

    const PKEY_APP_USER_MODEL_ID: LocalPropertyKey = LocalPropertyKey {
        fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
        pid: 5,
    };
    const IID_I_PROPERTY_STORE: GUID = GUID::from_u128(0x886d8eeb_8cf2_4446_8d02_cdba1dbdcf99);
    const VT_LPWSTR: u16 = 31;
    const MAX_SHORTCUTS: usize = 512;
    const MAX_SCAN_DEPTH: usize = 4;
    const MAX_SCAN_ENTRIES: usize = 4096;

    #[repr(C)]
    struct LocalPropertyKey {
        fmtid: GUID,
        pid: u32,
    }

    #[repr(C)]
    union RawPropVariantData {
        pwsz_val: *mut u16,
        _pad: [u64; 2],
    }

    #[repr(C)]
    struct RawPropVariant {
        vt: u16,
        w_reserved1: u16,
        w_reserved2: u16,
        w_reserved3: u16,
        data: RawPropVariantData,
    }

    impl Default for RawPropVariant {
        fn default() -> Self {
            Self {
                vt: 0,
                w_reserved1: 0,
                w_reserved2: 0,
                w_reserved3: 0,
                data: RawPropVariantData { _pad: [0; 2] },
            }
        }
    }

    type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
    type GetValueFn =
        unsafe extern "system" fn(*mut c_void, *const LocalPropertyKey, *mut RawPropVariant) -> i32;

    #[repr(C)]
    struct IPropertyStoreVtbl {
        _query_interface: usize,
        _add_ref: usize,
        release: ReleaseFn,
        _get_count: usize,
        _get_at: usize,
        get_value: GetValueFn,
        _set_value: usize,
        _commit: usize,
    }

    struct PropertyStore(*mut c_void);

    impl Drop for PropertyStore {
        fn drop(&mut self) {
            if self.0.is_null() {
                return;
            }
            // SAFETY: COM pointer came from SHGetPropertyStoreFromParsingName
            // and has not been released yet; release once.
            unsafe {
                let vtbl_ptr = *(self.0 as *const *const IPropertyStoreVtbl);
                if !vtbl_ptr.is_null() {
                    let release = (*vtbl_ptr).release;
                    let _ = release(self.0);
                }
            }
        }
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetPropertyStoreFromParsingName(
            psz_path: *const u16,
            pbc: *mut c_void,
            flags: i32,
            riid: *const GUID,
            ppv: *mut *mut c_void,
        ) -> i32;
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn PropVariantClear(pvar: *mut c_void) -> i32;
    }

    fn known_folder_path(folder: &GUID) -> Option<PathBuf> {
        let mut path_ptr: PWSTR = std::ptr::null_mut();
        // SAFETY: folder is a valid Known Folder GUID and path_ptr points to a
        // local pointer slot; token is null for the current user.
        let hr = unsafe { SHGetKnownFolderPath(folder, 0, std::ptr::null_mut(), &mut path_ptr) };
        if hr < 0 || path_ptr.is_null() {
            return None;
        }
        // SAFETY: Shell allocated a NUL-terminated UTF-16 path; scan with a
        // fixed bound, copy it, then free with CoTaskMemFree.
        unsafe {
            let mut len = 0usize;
            while len < 32768 && *path_ptr.add(len) != 0 {
                len += 1;
            }
            let units = std::slice::from_raw_parts(path_ptr, len);
            let path = PathBuf::from(OsString::from_wide(units));
            CoTaskMemFree(Some(path_ptr as *const c_void));
            Some(path)
        }
    }

    fn shortcut_app_user_model_id(path: &Path) -> Option<String> {
        let path_wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut store: *mut c_void = std::ptr::null_mut();
        // SAFETY: path_wide is NUL-terminated UTF-16, flags=GPS_DEFAULT (0),
        // and store is a valid out pointer.
        let hr = unsafe {
            SHGetPropertyStoreFromParsingName(
                path_wide.as_ptr(),
                std::ptr::null_mut(),
                0,
                &IID_I_PROPERTY_STORE,
                &mut store,
            )
        };
        if hr < 0 || store.is_null() {
            return None;
        }
        let store = PropertyStore(store);
        // SAFETY: store is a live IPropertyStore COM pointer; read its vtable.
        let vtbl_ptr = unsafe { *(store.0 as *const *const IPropertyStoreVtbl) };
        if vtbl_ptr.is_null() {
            return None;
        }
        // SAFETY: vtable slot 5 is IPropertyStore::GetValue; key and variant
        // pointers are valid for the call.
        let get_value = unsafe { (*vtbl_ptr).get_value };
        let mut variant = RawPropVariant::default();
        // SAFETY: store, PKEY_APP_USER_MODEL_ID and variant are valid.
        let value_hr = unsafe { get_value(store.0, &PKEY_APP_USER_MODEL_ID, &mut variant) };
        let app_id = if value_hr >= 0 && variant.vt == VT_LPWSTR {
            // SAFETY: VT_LPWSTR carries an LPWSTR pointer in the union's first
            // slot; copy bounded UTF-16 before clearing the variant.
            unsafe {
                let ptr = variant.data.pwsz_val;
                if ptr.is_null() {
                    None
                } else {
                    let mut len = 0usize;
                    while len < 1024 && *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let units = std::slice::from_raw_parts(ptr, len);
                    Some(String::from_utf16_lossy(units))
                }
            }
        } else {
            None
        };
        // SAFETY: clear any allocated variant value regardless of parse result.
        unsafe {
            let _ = PropVariantClear(&mut variant as *mut RawPropVariant as *mut c_void);
        }
        app_id
    }

    fn collect_shortcuts(
        root: &Path,
        depth: usize,
        shortcuts: &mut Vec<PathBuf>,
        budget: &mut usize,
    ) {
        if depth > MAX_SCAN_DEPTH || *budget == 0 || shortcuts.len() >= MAX_SHORTCUTS {
            return;
        }
        let Ok(entries) = std::fs::read_dir(root) else {
            return;
        };
        for entry in entries.flatten() {
            if *budget == 0 || shortcuts.len() >= MAX_SHORTCUTS {
                break;
            }
            *budget -= 1;
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if file_type.is_dir() {
                collect_shortcuts(&path, depth + 1, shortcuts, budget);
            } else if file_type.is_file()
                && path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
            {
                shortcuts.push(path);
            }
        }
    }

    /// True only when a Start Menu shortcut advertises the expected toast AUMID.
    pub(super) fn app_id_registered(expected: &str) -> bool {
        let mut shortcuts = Vec::new();
        let mut budget = MAX_SCAN_ENTRIES;
        for folder in [&FOLDERID_Programs, &FOLDERID_CommonPrograms] {
            if let Some(root) = known_folder_path(folder) {
                collect_shortcuts(&root, 0, &mut shortcuts, &mut budget);
            }
        }
        let mut checked = 0usize;
        for shortcut in &shortcuts {
            checked += 1;
            if let Some(app_id) = shortcut_app_user_model_id(shortcut)
                && crate::windows::notify_logic::matches_app_user_model_id(Some(&app_id), expected)
            {
                tracing::debug!(
                    path = %shortcut.display(),
                    "Windows toast AppUserModelID registered by Start Menu shortcut"
                );
                return true;
            }
        }
        tracing::debug!(
            shortcuts_checked = checked,
            "Windows toast AppUserModelID is not registered by a Start Menu shortcut; using balloon notifications"
        );
        false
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
    failed_notifications: Arc<Mutex<VecDeque<TrackNotification>>>,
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
    let com_ready = toast_apartment.is_some();
    let app_id_registered = if com_ready {
        toast_registration::app_id_registered(TOAST_APP_ID)
    } else {
        false
    };
    if !notify_logic::should_attempt_toast(com_ready, app_id_registered) {
        tracing::debug!(
            com_ready,
            app_id_registered,
            "WinRT toast path gated off; balloon notifications will be used"
        );
    }
    let mut context = NotifyWindowContext {
        queue: queue.clone(),
        commands,
        toast: ToastPresenter::new(com_ready, app_id_registered, toast_commands),
        failed_notifications: Arc::new(Mutex::new(VecDeque::new())),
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

fn pop_failed_notification(
    queue: &Mutex<VecDeque<TrackNotification>>,
) -> Option<TrackNotification> {
    queue
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .pop_front()
}

fn present_balloon(context: &mut NotifyWindowContext, notification: &TrackNotification) {
    if !context.icon_added {
        let added = add_balloon_icon(context);
        context.icon_added = added;
        if !added {
            return;
        }
    }
    if modify_balloon(context.hwnd, notification) {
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
    if added && !modify_balloon(context.hwnd, notification) {
        tracing::debug!("Windows balloon notification unavailable: NIM_MODIFY failed");
    }
}

fn show_next_notification(context: &mut NotifyWindowContext) {
    let Some(notification) = pop_pending(&context.queue) else {
        return;
    };
    if context.toast.try_show(
        &notification,
        context.hwnd as usize,
        context.failed_notifications.clone(),
    ) {
        return;
    }
    present_balloon(context, &notification);
}

fn show_failed_fallback(context: &mut NotifyWindowContext) {
    let Some(notification) = pop_failed_notification(&context.failed_notifications) else {
        return;
    };
    present_balloon(context, &notification);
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
        notify_logic::NotifyWindowDispatch::Fallback => {
            if let Some(context) = context {
                show_failed_fallback(context);
                if has_pending(&context.queue) {
                    // SAFETY: hwnd is live; schedule the next queued notification.
                    unsafe {
                        PostMessageW(hwnd, WM_NOTIFY_SHOW, 0, 0);
                    }
                }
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
