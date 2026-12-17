//! Library poster grid, watched-state / tag filter controls and bounded
//! cached thumbnail rendering.
//!
//! All Grid-specific UI lives here; `sidebar.rs` only delegates to the
//! controls and grid content helpers. Thumbnails are decoded on a background
//! worker, cached on disk under `$XDG_DATA_HOME/lumina-player/thumb-cache/`
//! and retained in a bounded LRU of `RenderImage`s that strictly calls
//! `window.drop_image` on eviction, view switch and shutdown.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError, unbounded};
use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, RenderImage,
    StatefulInteractiveElement, Styled, Window, div, hsla, img, px, relative, uniform_list,
};
use gpui_component::Sizable;
use gpui_component::input::Input;
use gpui_kit_assets::IconName;
use lumina_backend_mpv::{ThumbnailFrame, ThumbnailService};
use lumina_core::{
    LibraryItem, MediaKind, MediaSource, extract_artwork, format_duration, normalize_media_tag,
    thumb_cache_dir,
};
use smallvec::SmallVec;

use crate::i18n::{self, Key, Locale};
use crate::player::PlayerView;
use crate::sidebar::SidebarPalette;

/// Maximum number of `RenderImage` poster thumbnails retained in memory.
pub const GRID_THUMBNAIL_LRU_CAPACITY: usize = 24;
/// Maximum number of visible library items queued for grid thumbnail
/// decoding. Matches the in-memory LRU capacity so decoding later rows can
/// never evict the visible top of the grid.
pub const MAX_GRID_THUMBNAIL_REQUESTS: usize = GRID_THUMBNAIL_LRU_CAPACITY;
/// Maximum files kept in the on-disk thumbnail cache.
pub const GRID_THUMBNAIL_DISK_CACHE_LIMIT: usize = 512;
/// Extra rows above and below the visible viewport whose thumbnails are
/// prefetched within `MAX_GRID_THUMBNAIL_REQUESTS`.
pub const GRID_THUMBNAIL_PREFETCH_ROWS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibraryViewMode {
    #[default]
    List,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibraryWatchedFilter {
    #[default]
    All,
    Unwatched,
    Watched,
}

/// Apply the active tag and watched/unwatched filters in memory while
/// preserving the library sort order.
pub fn filter_library_items(
    items: &[LibraryItem],
    watched_filter: LibraryWatchedFilter,
    selected_tag: Option<&str>,
    item_tags: &HashMap<String, Vec<String>>,
    watched_uris: &HashSet<String>,
) -> Vec<LibraryItem> {
    let selected_tag = selected_tag.map(|tag| normalize_media_tag(tag).to_lowercase());
    items
        .iter()
        .filter(|item| {
            if let Some(tag) = selected_tag.as_deref() {
                let tagged = !tag.is_empty()
                    && item_tags.get(&item.uri).is_some_and(|tags| {
                        tags.iter().any(|candidate| {
                            normalize_media_tag(candidate).to_lowercase().as_str() == tag
                        })
                    });
                if !tagged {
                    return false;
                }
            }
            match watched_filter {
                LibraryWatchedFilter::All => true,
                LibraryWatchedFilter::Watched => watched_uris.contains(&item.uri),
                LibraryWatchedFilter::Unwatched => !watched_uris.contains(&item.uri),
            }
        })
        .cloned()
        .collect()
}

fn fnv1a64(parts: &[&[u8]]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for part in parts.iter().copied() {
        for &byte in part {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

/// Stable cache key for a media URI + optional file modification timestamp.
pub fn thumbnail_cache_key(uri: &str, modified_at: Option<i64>) -> String {
    let modified = modified_at.unwrap_or(0).to_string();
    format!(
        "{:016x}",
        fnv1a64(&[uri.as_bytes(), b"\0", modified.as_bytes()])
    )
}

pub fn thumbnail_cache_path(cache_dir: &Path, key: &str) -> PathBuf {
    cache_dir.join(format!("{key}.png"))
}

#[derive(Debug, Clone)]
struct ThumbnailPixels {
    width: u32,
    height: u32,
    /// BGRA8 pixels as expected by GPUI `RenderImage`.
    bgra: Vec<u8>,
}

fn rgba_bytes_to_bgra(mut rgba: Vec<u8>) -> Vec<u8> {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    rgba
}

fn decode_cached_png(bytes: &[u8]) -> Option<ThumbnailPixels> {
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    Some(ThumbnailPixels {
        width,
        height,
        bgra: rgba_bytes_to_bgra(image.into_raw()),
    })
}

fn encode_png(pixels: &ThumbnailPixels) -> Option<Vec<u8>> {
    let rgba = rgba_bytes_to_bgra(pixels.bgra.clone());
    let image = image::RgbaImage::from_raw(pixels.width, pixels.height, rgba)?;
    let mut cursor = Cursor::new(Vec::new());
    image.write_to(&mut cursor, image::ImageFormat::Png).ok()?;
    Some(cursor.into_inner())
}

fn prune_disk_cache(dir: &Path, keep: &Path, max_files: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            let modified = entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            Some((modified, path))
        })
        .collect();
    if files.len() <= max_files {
        return;
    }
    files.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    if let Some(index) = files.iter().position(|(_, path)| path == keep) {
        let entry = files.remove(index);
        files.push(entry);
    }
    let excess = files.len().saturating_sub(max_files);
    for (_, path) in files.into_iter().take(excess) {
        let _ = std::fs::remove_file(path);
    }
}

fn store_disk_thumbnail(cache_dir: &Path, key: &str, pixels: &ThumbnailPixels) -> Option<PathBuf> {
    std::fs::create_dir_all(cache_dir).ok()?;
    let bytes = encode_png(pixels)?;
    let target = thumbnail_cache_path(cache_dir, key);
    let temp = cache_dir.join(format!(".{key}.{}.tmp", std::process::id()));
    std::fs::write(&temp, &bytes).ok()?;
    if std::fs::rename(&temp, &target).is_err() {
        let _ = std::fs::remove_file(&temp);
        std::fs::write(&target, &bytes).ok()?;
    }
    prune_disk_cache(cache_dir, &target, GRID_THUMBNAIL_DISK_CACHE_LIMIT);
    Some(target)
}

struct ThumbRequest {
    uri: String,
    path: PathBuf,
    cache_key: String,
    is_audio: bool,
    generation: u64,
}

struct GridThumbnailResult {
    uri: String,
    pixels: Option<ThumbnailPixels>,
    generation: u64,
}

const GRID_THUMBNAIL_FRAME_TIMEOUT: Duration = Duration::from_secs(15);
const GRID_THUMBNAIL_POLL_INTERVAL: Duration = Duration::from_millis(50);

struct GridThumbnailWorker {
    cancel: Arc<AtomicBool>,
    requests: StdMutex<Option<Sender<ThumbRequest>>>,
    results: Receiver<GridThumbnailResult>,
    thread: StdMutex<Option<JoinHandle<()>>>,
}

impl GridThumbnailWorker {
    fn start(current_generation: Arc<AtomicU64>) -> Self {
        let (request_tx, request_rx) = unbounded::<ThumbRequest>();
        let (result_tx, result_rx) = unbounded::<GridThumbnailResult>();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let thread = thread::Builder::new()
            .name("lumina-grid-thumbs".into())
            .spawn(move || {
                thumbnail_worker(request_rx, result_tx, worker_cancel, current_generation)
            })
            .ok();
        Self {
            cancel,
            requests: StdMutex::new(Some(request_tx)),
            results: result_rx,
            thread: StdMutex::new(thread),
        }
    }

    fn send(&self, request: ThumbRequest) {
        if let Ok(guard) = self.requests.lock()
            && let Some(tx) = guard.as_ref()
        {
            let _ = tx.send(request);
        }
    }

    fn try_recv(&self) -> Option<GridThumbnailResult> {
        match self.results.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => None,
        }
    }

    fn shutdown(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.requests.lock() {
            guard.take();
        }
        let handle = self.thread.lock().ok().and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Drop for GridThumbnailWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

enum ThumbnailProcessing {
    Cancelled,
    Ready(Option<ThumbnailPixels>),
}

struct ThumbnailTaskCancel<'a> {
    cancel: &'a AtomicBool,
    current_generation: &'a AtomicU64,
    generation: u64,
}

impl<'a> ThumbnailTaskCancel<'a> {
    fn new(cancel: &'a AtomicBool, current_generation: &'a AtomicU64, generation: u64) -> Self {
        Self {
            cancel,
            current_generation,
            generation,
        }
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
            || self.generation != self.current_generation.load(Ordering::SeqCst)
    }
}

fn run_thumbnail_loop(
    rx: Receiver<ThumbRequest>,
    cancel: &AtomicBool,
    current_generation: &AtomicU64,
    mut process: impl FnMut(&ThumbRequest) -> ThumbnailProcessing,
    mut send_result: impl FnMut(GridThumbnailResult) -> bool,
) {
    while let Ok(request) = rx.recv() {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        if request.generation != current_generation.load(Ordering::SeqCst) {
            continue;
        }
        let ThumbnailProcessing::Ready(pixels) = process(&request) else {
            if cancel.load(Ordering::SeqCst) {
                break;
            }
            continue;
        };
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        if request.generation != current_generation.load(Ordering::SeqCst) {
            continue;
        }
        let result = GridThumbnailResult {
            uri: request.uri,
            pixels,
            generation: request.generation,
        };
        if !send_result(result) {
            break;
        }
    }
}

fn wait_for_thumbnail_frame_impl<N, R>(
    expected_uri: &str,
    deadline: Instant,
    mut is_cancelled: impl FnMut() -> bool,
    poll_interval: Duration,
    mut now: N,
    mut recv_timeout: R,
) -> Option<ThumbnailFrame>
where
    N: FnMut() -> Instant,
    R: FnMut(Duration) -> Option<ThumbnailFrame>,
{
    loop {
        if is_cancelled() {
            return None;
        }
        let remaining = deadline.saturating_duration_since(now());
        if remaining.is_zero() {
            return None;
        }
        let wait = remaining.min(poll_interval);
        if let Some(frame) = recv_timeout(wait)
            && frame.uri == expected_uri
        {
            return Some(frame);
        }
    }
}

fn wait_for_thumbnail_frame(
    expected_uri: &str,
    deadline: Instant,
    cancel: &ThumbnailTaskCancel<'_>,
    recv_timeout: impl FnMut(Duration) -> Option<ThumbnailFrame>,
) -> Option<ThumbnailFrame> {
    wait_for_thumbnail_frame_impl(
        expected_uri,
        deadline,
        || cancel.is_cancelled(),
        GRID_THUMBNAIL_POLL_INTERVAL,
        Instant::now,
        recv_timeout,
    )
}

fn process_thumbnail_request(
    request: &ThumbRequest,
    cache_dir: &Path,
    video_service: &mut Option<ThumbnailService>,
    cancel: &ThumbnailTaskCancel<'_>,
) -> ThumbnailProcessing {
    if cancel.is_cancelled() {
        return ThumbnailProcessing::Cancelled;
    }
    let cache_path = thumbnail_cache_path(cache_dir, &request.cache_key);
    let cached = std::fs::read(&cache_path).ok().and_then(|bytes| {
        if cancel.is_cancelled() {
            None
        } else {
            decode_cached_png(&bytes)
        }
    });
    if cancel.is_cancelled() {
        return ThumbnailProcessing::Cancelled;
    }
    let cache_hit = cached.is_some();
    let pixels = if let Some(cached) = cached {
        Some(cached)
    } else if request.is_audio {
        extract_artwork(&request.path)
            .ok()
            .flatten()
            .and_then(|artwork| {
                if cancel.is_cancelled() {
                    return None;
                }
                let image = image::load_from_memory(&artwork.data).ok()?;
                let thumbnail = image.thumbnail(320, 180).to_rgba8();
                let (width, height) = thumbnail.dimensions();
                if width == 0 || height == 0 {
                    return None;
                }
                Some(ThumbnailPixels {
                    width,
                    height,
                    bgra: rgba_bytes_to_bgra(thumbnail.into_raw()),
                })
            })
    } else {
        if cancel.is_cancelled() {
            return ThumbnailProcessing::Cancelled;
        }
        let service = video_service.get_or_insert_with(ThumbnailService::new);
        // Drop any late frame left over from an earlier timed-out request.
        while service.try_recv().is_some() {}
        let source = MediaSource::LocalPath(request.path.clone());
        let expected_uri = source.storage_uri();
        let deadline = Instant::now() + GRID_THUMBNAIL_FRAME_TIMEOUT;
        let frame = service.request(&source, 0.0, 0.0).or_else(|| {
            wait_for_thumbnail_frame(&expected_uri, deadline, cancel, |wait| {
                service.recv_timeout(wait)
            })
        });
        if cancel.is_cancelled() {
            return ThumbnailProcessing::Cancelled;
        }
        frame.and_then(|frame| {
            if frame.uri != expected_uri || frame.width == 0 || frame.height == 0 {
                return None;
            }
            Some(ThumbnailPixels {
                width: frame.width,
                height: frame.height,
                bgra: frame.pixels,
            })
        })
    };
    if cancel.is_cancelled() {
        return ThumbnailProcessing::Cancelled;
    }
    if !cache_hit && let Some(pixels) = &pixels {
        store_disk_thumbnail(cache_dir, &request.cache_key, pixels);
    }
    if cancel.is_cancelled() {
        return ThumbnailProcessing::Cancelled;
    }
    ThumbnailProcessing::Ready(pixels)
}

fn thumbnail_worker(
    rx: Receiver<ThumbRequest>,
    tx: Sender<GridThumbnailResult>,
    cancel: Arc<AtomicBool>,
    current_generation: Arc<AtomicU64>,
) {
    let cache_dir = thumb_cache_dir();
    let mut video_service: Option<ThumbnailService> = None;
    run_thumbnail_loop(
        rx,
        &cancel,
        &current_generation,
        |request| {
            let task_cancel =
                ThumbnailTaskCancel::new(&cancel, &current_generation, request.generation);
            process_thumbnail_request(request, &cache_dir, &mut video_service, &task_cancel)
        },
        |result| tx.send(result).is_ok(),
    );
    if let Some(service) = video_service {
        service.shutdown();
    }
}

/// Bounded LRU of poster `RenderImage`s. Evicted images are returned so the
/// caller can pass every one to `window.drop_image`.
struct ThumbnailLru {
    capacity: usize,
    entries: VecDeque<(String, Arc<RenderImage>)>,
}

impl ThumbnailLru {
    fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &str) -> Option<Arc<RenderImage>> {
        let index = self
            .entries
            .iter()
            .position(|(candidate, _)| candidate == key)?;
        let entry = self.entries.remove(index)?;
        let image = entry.1.clone();
        self.entries.push_back(entry);
        Some(image)
    }

    fn contains(&self, key: &str) -> bool {
        self.entries.iter().any(|(candidate, _)| candidate == key)
    }

    fn insert(&mut self, key: String, image: Arc<RenderImage>) -> Vec<Arc<RenderImage>> {
        let mut evicted = Vec::new();
        if let Some(index) = self
            .entries
            .iter()
            .position(|(candidate, _)| candidate == &key)
            && let Some((_, previous)) = self.entries.remove(index)
        {
            evicted.push(previous);
        }
        self.entries.push_back((key, image));
        while self.entries.len() > self.capacity {
            if let Some((_, image)) = self.entries.pop_front() {
                evicted.push(image);
            }
        }
        evicted
    }

    fn remove(&mut self, key: &str) -> Option<Arc<RenderImage>> {
        let index = self
            .entries
            .iter()
            .position(|(candidate, _)| candidate == key)?;
        self.entries.remove(index).map(|(_, image)| image)
    }

    fn clear(&mut self) -> Vec<Arc<RenderImage>> {
        self.entries.drain(..).map(|(_, image)| image).collect()
    }
}

fn grid_row_count(item_count: usize) -> usize {
    item_count.div_ceil(2)
}

/// Ordered item indices to request for a grid viewport. Visible rows come
/// first, followed by up to `GRID_THUMBNAIL_PREFETCH_ROWS` rows above/below
/// (nearest rows first), with the total capped at
/// `MAX_GRID_THUMBNAIL_REQUESTS`.
fn grid_request_indices(item_count: usize, visible_rows: Range<usize>) -> Vec<usize> {
    if item_count == 0 {
        return Vec::new();
    }
    let row_count = grid_row_count(item_count);
    let mut row_start = visible_rows.start.min(row_count);
    let mut row_end = visible_rows.end.min(row_count);
    if row_start >= row_end {
        row_start = 0;
        row_end = 1.min(row_count);
    }

    let mut indices = Vec::with_capacity(MAX_GRID_THUMBNAIL_REQUESTS);
    let visible_item_start = row_start * 2;
    let visible_item_end = (row_end * 2).min(item_count);
    for index in visible_item_start..visible_item_end {
        if indices.len() >= MAX_GRID_THUMBNAIL_REQUESTS {
            return indices;
        }
        indices.push(index);
    }

    let above_start = row_start.saturating_sub(GRID_THUMBNAIL_PREFETCH_ROWS);
    for row in (above_start..row_start).rev() {
        for index in row * 2..((row + 1) * 2).min(item_count) {
            if indices.len() >= MAX_GRID_THUMBNAIL_REQUESTS {
                return indices;
            }
            indices.push(index);
        }
    }

    let below_end = (row_end + GRID_THUMBNAIL_PREFETCH_ROWS).min(row_count);
    for row in row_end..below_end {
        for index in row * 2..((row + 1) * 2).min(item_count) {
            if indices.len() >= MAX_GRID_THUMBNAIL_REQUESTS {
                return indices;
            }
            indices.push(index);
        }
    }
    indices
}

/// Per-player library grid view state.
pub struct LibraryGridState {
    pub mode: LibraryViewMode,
    pub watched_filter: LibraryWatchedFilter,
    pub selected_tag: Option<String>,
    pub tag_popover_uri: Option<String>,
    thumbnails: RefCell<ThumbnailLru>,
    requested: RefCell<HashSet<String>>,
    failed: RefCell<HashSet<String>>,
    generation: Arc<AtomicU64>,
    visible_rows: Cell<(usize, usize)>,
    visible_window_anchor: Cell<Option<usize>>,
    worker: GridThumbnailWorker,
}

impl Default for LibraryGridState {
    fn default() -> Self {
        Self::new()
    }
}

impl LibraryGridState {
    pub fn new() -> Self {
        let generation = Arc::new(AtomicU64::new(0));
        let worker = GridThumbnailWorker::start(generation.clone());
        Self {
            mode: LibraryViewMode::List,
            watched_filter: LibraryWatchedFilter::All,
            selected_tag: None,
            tag_popover_uri: None,
            thumbnails: RefCell::new(ThumbnailLru::new(GRID_THUMBNAIL_LRU_CAPACITY)),
            requested: RefCell::new(HashSet::new()),
            failed: RefCell::new(HashSet::new()),
            generation,
            visible_rows: Cell::new((0, 0)),
            visible_window_anchor: Cell::new(None),
            worker,
        }
    }

    pub fn thumbnail(&self, uri: &str) -> Option<Arc<RenderImage>> {
        self.thumbnails.borrow_mut().get(uri)
    }

    pub(crate) fn set_visible_rows(&self, rows: Range<usize>) {
        self.visible_rows.set((rows.start, rows.end));
    }

    pub(crate) fn note_filter_changed(&self) {
        self.bump_generation();
    }

    fn bump_generation(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.requested.borrow_mut().clear();
        self.visible_window_anchor.set(None);
    }

    #[cfg(test)]
    fn request_generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Build the ordered list of missing thumbnail requests for the current
    /// viewport without sending them to the worker. Visible items come first,
    /// followed by prefetched rows, and the total window stays bounded by
    /// `MAX_GRID_THUMBNAIL_REQUESTS`.
    fn prepare_missing_requests(&self, items: &[LibraryItem]) -> Vec<ThumbRequest> {
        if items.is_empty() {
            return Vec::new();
        }
        let (start_row, end_row) = self.visible_rows.get();
        let visible_rows = start_row..end_row;
        let row_count = grid_row_count(items.len());
        let effective_start = start_row.min(row_count);
        match self.visible_window_anchor.get() {
            Some(anchor) if effective_start.abs_diff(anchor) > GRID_THUMBNAIL_PREFETCH_ROWS => {
                self.bump_generation();
                self.visible_window_anchor.set(Some(effective_start));
            }
            Some(_) => {}
            None => self.visible_window_anchor.set(Some(effective_start)),
        }

        let indices = grid_request_indices(items.len(), visible_rows);
        let allowed_uris: HashSet<&str> = indices
            .iter()
            .filter_map(|&index| items.get(index))
            .map(|item| item.uri.as_str())
            .collect();
        let mut requested = self.requested.borrow_mut();
        let failed = self.failed.borrow();
        let thumbnails = self.thumbnails.borrow();
        requested.retain(|uri| allowed_uris.contains(uri.as_str()));
        let generation = self.generation.load(Ordering::SeqCst);
        let mut requests = Vec::with_capacity(indices.len());
        for index in indices {
            let Some(item) = items.get(index) else {
                continue;
            };
            if requested.contains(&item.uri)
                || failed.contains(&item.uri)
                || thumbnails.contains(&item.uri)
            {
                continue;
            }
            let Some(path) = item.source().local_path().map(Path::to_path_buf) else {
                continue;
            };
            requested.insert(item.uri.clone());
            let cache_key = thumbnail_cache_key(&item.uri, item.modified_at);
            requests.push(ThumbRequest {
                uri: item.uri.clone(),
                path,
                cache_key,
                is_audio: item.media_kind == MediaKind::Audio,
                generation,
            });
        }
        requests
    }

    /// Queue async thumbnail work for the visible viewport (plus a small
    /// prefetch margin), prioritizing visible items first. The request window
    /// is capped at `MAX_GRID_THUMBNAIL_REQUESTS` and stale in-flight
    /// bookkeeping is released when the window shifts significantly.
    pub fn request_missing(&self, items: &[LibraryItem]) -> bool {
        let requests = self.prepare_missing_requests(items);
        let changed = !requests.is_empty();
        for request in requests {
            self.worker.send(request);
        }
        changed
    }

    /// Drain completed grid thumbnail results, inserting into the bounded LRU
    /// and returning evicted images for `window.drop_image`.
    pub fn drain_results(&self, window: &mut Window) -> bool {
        let mut changed = false;
        let generation = self.generation.load(Ordering::SeqCst);
        while let Some(result) = self.worker.try_recv() {
            if result.generation != generation {
                continue;
            }
            if !self.requested.borrow().contains(&result.uri) {
                continue;
            }
            self.requested.borrow_mut().remove(&result.uri);
            changed = true;
            let Some(pixels) = result.pixels else {
                self.failed.borrow_mut().insert(result.uri);
                continue;
            };
            let Some(buffer) = image::RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra)
            else {
                self.failed.borrow_mut().insert(result.uri);
                continue;
            };
            let image = Arc::new(RenderImage::new(SmallVec::from_elem(
                image::Frame::new(buffer),
                1,
            )));
            let evicted = self.thumbnails.borrow_mut().insert(result.uri, image);
            for previous in evicted {
                let _ = window.drop_image(previous);
            }
        }
        changed
    }

    /// Drop every cached `RenderImage` (must be called on view switch/reset).
    pub fn clear_thumbnails(&self, window: &mut Window) {
        self.bump_generation();
        let images = self.thumbnails.borrow_mut().clear();
        for image in images {
            let _ = window.drop_image(image);
        }
        // Allow a subsequent Grid switch to reload from the disk cache.
        self.requested.borrow_mut().clear();
        self.failed.borrow_mut().clear();
        self.visible_rows.set((0, 0));
    }

    /// Drop cached in-memory/on-disk thumbnail state for an edited media URI.
    pub fn invalidate_uri(&self, window: &mut Window, uri: &str, modified_ats: &[Option<i64>]) {
        self.bump_generation();
        if let Some(previous) = self.thumbnails.borrow_mut().remove(uri) {
            let _ = window.drop_image(previous);
        }
        self.requested.borrow_mut().clear();
        self.failed.borrow_mut().clear();
        self.visible_rows.set((0, 0));
        let cache_dir = thumb_cache_dir();
        let mut keys = HashSet::new();
        for modified_at in modified_ats {
            keys.insert(thumbnail_cache_key(uri, *modified_at));
        }
        if keys.is_empty() {
            keys.insert(thumbnail_cache_key(uri, None));
        }
        for key in keys {
            let _ = std::fs::remove_file(thumbnail_cache_path(&cache_dir, &key));
        }
    }

    pub fn shutdown(&self, window: Option<&mut Window>) {
        self.worker.shutdown();
        if let Some(window) = window {
            self.clear_thumbnails(window);
        }
    }
}

impl Drop for LibraryGridState {
    fn drop(&mut self) {
        self.worker.shutdown();
    }
}

fn chip(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    active: bool,
    colors: &SidebarPalette,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(23.))
        .px(px(8.))
        .rounded_md()
        .border_1()
        .border_color(if active { colors.accent } else { colors.border })
        .when(active, |el| el.bg(colors.accent_soft))
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if active { colors.accent } else { colors.fg })
        .cursor_pointer()
        .hover(move |s| s.bg(colors.hover))
        .child(label.into())
}

/// Render the Library tab's List/Grid toggle, watched-state filter pills and
/// tag filter chips.
pub(crate) fn render_library_filter_controls(
    view: &PlayerView,
    colors: &SidebarPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let mode = view.library_grid.mode;
    let watched_filter = view.library_grid.watched_filter;

    let mode_buttons = [
        (
            LibraryViewMode::List,
            Key::LibraryViewList,
            IconName::LayoutList,
            "library-view-list",
        ),
        (
            LibraryViewMode::Grid,
            Key::LibraryViewGrid,
            IconName::LayoutGrid,
            "library-view-grid",
        ),
    ]
    .into_iter()
    .map(|(target, key, icon, id)| {
        let active = mode == target;
        div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .h(px(23.))
            .px(px(8.))
            .rounded_md()
            .border_1()
            .border_color(if active { colors.accent } else { colors.border })
            .when(active, |el| el.bg(colors.accent_soft))
            .text_size(px(10.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if active { colors.accent } else { colors.fg })
            .cursor_pointer()
            .hover(move |s| s.bg(colors.hover))
            .child(div().text_size(px(12.)).child(icon))
            .child(i18n::translate(locale, key))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                if this.library_grid.mode != target {
                    this.library_grid.mode = target;
                    if target == LibraryViewMode::Grid {
                        this.library_grouping = crate::library_groups::LibraryGrouping::Items;
                        this.expanded_library_group = None;
                    } else {
                        this.clear_library_thumbnails(window);
                    }
                    cx.notify();
                }
            }))
            .into_any_element()
    })
    .collect::<Vec<_>>();

    let watched_pills = [
        (LibraryWatchedFilter::All, Key::LibraryWatchedAll),
        (LibraryWatchedFilter::Unwatched, Key::LibraryUnwatched),
        (LibraryWatchedFilter::Watched, Key::LibraryWatched),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (filter, key))| {
        let active = watched_filter == filter;
        chip(
            ("library-watched-filter", index),
            i18n::translate(locale, key),
            active,
            colors,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.library_grid.watched_filter = filter;
            this.reload_library(cx);
            cx.notify();
        }))
        .into_any_element()
    })
    .collect::<Vec<_>>();

    let tag_filters = if view.library_tags.is_empty() {
        Vec::new()
    } else {
        let selected = view.library_grid.selected_tag.clone();
        let mut rows = vec![
            chip(
                "library-tag-filter-all",
                i18n::translate(locale, Key::AllTags),
                selected.is_none(),
                colors,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.library_grid.selected_tag = None;
                this.reload_library(cx);
                cx.notify();
            }))
            .into_any_element(),
        ];
        for (index, tag) in view.library_tags.iter().enumerate() {
            let tag_value = tag.clone();
            let active = selected.as_deref() == Some(tag.as_str());
            rows.push(
                chip(
                    ("library-tag-filter", index),
                    format!("#{tag}"),
                    active,
                    colors,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    let next =
                        if this.library_grid.selected_tag.as_deref() == Some(tag_value.as_str()) {
                            None
                        } else {
                            Some(tag_value.clone())
                        };
                    this.library_grid.selected_tag = next;
                    this.reload_library(cx);
                    cx.notify();
                }))
                .into_any_element(),
            );
        }
        rows
    };

    let mut container = div().flex().flex_col().gap(px(5.)).child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .flex_wrap()
            .gap(px(4.))
            .children(mode_buttons)
            .children(watched_pills),
    );
    if !tag_filters.is_empty() {
        container = container.child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(4.))
                .children(tag_filters),
        );
    }
    container.into_any_element()
}

fn render_tag_popover(
    view: &PlayerView,
    item: &LibraryItem,
    colors: &SidebarPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let uri = item.uri.clone();
    let tags = view
        .library_item_tags
        .get(&item.uri)
        .cloned()
        .unwrap_or_default();
    let tag_rows = tags
        .into_iter()
        .enumerate()
        .map(|(index, tag)| {
            let remove_uri = uri.clone();
            let remove_tag = tag.clone();
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(4.))
                .px(px(4.))
                .py(px(1.))
                .rounded_sm()
                .bg(colors.subtle)
                .text_size(px(9.5))
                .text_color(colors.fg)
                .child(format!("#{tag}"))
                .child(
                    div()
                        .id(("library-tag-remove", index))
                        .cursor_pointer()
                        .text_color(colors.muted_fg)
                        .hover(move |s| s.text_color(colors.fg))
                        .child("×")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            let _ = this.controller.db().remove_tag(&remove_uri, &remove_tag);
                            this.library_dirty = true;
                            this.reload_library(cx);
                            cx.notify();
                        })),
                )
                .into_any_element()
        })
        .collect::<Vec<_>>();
    div()
        .id(("library-tag-popover", item.id as usize))
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(5.))
        .rounded_md()
        .bg(colors.menu_bg)
        .border_1()
        .border_color(colors.border)
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.stop_propagation()))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(Input::new(&view.library_tag_input).small().cleanable(false)),
                )
                .child(
                    div()
                        .id(("library-tag-add", item.id as usize))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(22.))
                        .rounded_md()
                        .bg(colors.accent_soft)
                        .text_size(px(12.))
                        .text_color(colors.accent)
                        .cursor_pointer()
                        .child(IconName::Plus)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.submit_library_tag(window, cx);
                        })),
                ),
        )
        .when(!tag_rows.is_empty(), |el| {
            el.child(div().flex().flex_col().gap(px(2.)).children(tag_rows))
        })
        .into_any_element()
}

fn normalized_tag_input(raw: &str) -> Option<String> {
    let tag = raw.trim();
    (!tag.is_empty()).then(|| tag.to_string())
}

impl PlayerView {
    /// Submit the Library tag popover input (Enter or the add button).
    pub(crate) fn submit_library_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.library_tag_input.read(cx).value().to_string();
        let submission = self
            .library_grid
            .tag_popover_uri
            .clone()
            .zip(normalized_tag_input(&raw));
        if let Some((uri, tag)) = submission {
            if let Err(err) = self.controller.db().add_tag(&uri, &tag) {
                tracing::warn!(%err, "failed to add media tag");
            }
            self.library_dirty = true;
            self.reload_library(cx);
        }
        self.library_tag_input.update(cx, |state, cx| {
            state.set_value(String::new(), window, cx);
        });
        cx.notify();
    }
}

fn render_grid_card(
    view: &PlayerView,
    item: &LibraryItem,
    index: usize,
    colors: &SidebarPalette,
    locale: Locale,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let title = if item.title.trim().is_empty() {
        item.source().display_name()
    } else {
        item.title.clone()
    };
    let subtitle = match (&item.artist, &item.album) {
        (Some(artist), Some(album)) => format!("{artist} · {album}"),
        (Some(artist), None) => artist.clone(),
        (None, Some(album)) => album.clone(),
        (None, None) => match item.duration_secs {
            Some(duration) => format_duration(duration),
            None => match item.media_kind {
                MediaKind::Video => i18n::translate(locale, Key::Video).to_string(),
                MediaKind::Audio => i18n::translate(locale, Key::Audio).to_string(),
            },
        },
    };
    let watched = view.library_watched_uris.contains(&item.uri);
    let progress = view
        .library_progress
        .get(&item.uri)
        .copied()
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    let tags = view
        .library_item_tags
        .get(&item.uri)
        .cloned()
        .unwrap_or_default();
    let popover_open = view.library_grid.tag_popover_uri.as_deref() == Some(item.uri.as_str());
    let source = item.source();
    let tag_uri = item.uri.clone();

    let mut thumb = div()
        .w_full()
        .h(px(82.))
        .rounded_t_lg()
        .overflow_hidden()
        .bg(colors.subtle)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(20.))
        .text_color(colors.muted_fg);
    if let Some(image) = view.library_grid.thumbnail(&item.uri) {
        thumb = thumb.child(img(image).size_full().object_fit(gpui::ObjectFit::Cover));
    } else {
        thumb = thumb.child(match item.media_kind {
            MediaKind::Video => IconName::Film,
            MediaKind::Audio => IconName::Music,
        });
    }
    if watched {
        thumb = thumb.child(
            div()
                .absolute()
                .top(px(4.))
                .right(px(4.))
                .flex()
                .items_center()
                .justify_center()
                .size(px(17.))
                .rounded_full()
                .bg(colors.accent)
                .text_size(px(10.))
                .text_color(colors.accent_fg)
                .child("✓"),
        );
    }
    if progress > 0.0 {
        thumb = thumb.child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(px(3.))
                .bg(hsla(0.0, 0.0, 0.0, 0.35))
                .child(
                    div()
                        .h_full()
                        .w(relative(progress.max(0.02)))
                        .bg(colors.accent),
                ),
        );
    }

    let mut card = div()
        .id(("library-grid-card", index))
        .flex()
        .flex_col()
        .min_w(px(0.))
        .rounded_lg()
        .overflow_hidden()
        .border_1()
        .border_color(colors.border)
        .bg(colors.subtle)
        .cursor_pointer()
        .hover(move |s| s.border_color(colors.accent))
        .child(thumb)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .px(px(5.))
                .py(px(4.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.fg)
                        .child(title),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(3.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(9.5))
                                .text_color(colors.muted_fg)
                                .child(subtitle),
                        )
                        .child(
                            div()
                                .id(("library-grid-tag", index))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(18.))
                                .rounded_sm()
                                .text_size(px(10.))
                                .text_color(if popover_open {
                                    colors.accent
                                } else {
                                    colors.muted_fg
                                })
                                .cursor_pointer()
                                .hover(move |s| s.bg(colors.hover))
                                .child(IconName::Tag)
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    let next = if this.library_grid.tag_popover_uri.as_deref()
                                        == Some(tag_uri.as_str())
                                    {
                                        None
                                    } else {
                                        Some(tag_uri.clone())
                                    };
                                    this.library_grid.tag_popover_uri = next;
                                    if this.library_grid.tag_popover_uri.is_some() {
                                        this.library_tag_input.update(cx, |state, cx| {
                                            state.set_value(String::new(), window, cx);
                                        });
                                    }
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    // Reserve a consistent tag row height so every uniform_list
                    // row has the same intrinsic height even without tags.
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(2.))
                        .h(px(12.))
                        .children(tags.iter().take(3).map(|tag| {
                            div()
                                .px(px(3.))
                                .rounded_sm()
                                .bg(colors.accent_soft)
                                .text_size(px(8.5))
                                .text_color(colors.accent)
                                .child(format!("#{tag}"))
                                .into_any_element()
                        })),
                ),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            cx.stop_propagation();
            let events = this.controller.open_source(source.clone());
            this.apply_and_show(events, cx);
        }));

    if popover_open {
        card = card.child(render_tag_popover(view, item, colors, cx));
    }
    card.into_any_element()
}

fn grid_row_spacer_needed(row_len: usize) -> bool {
    row_len == 1
}

/// Render the 2-column poster grid content for the Library tab using a
/// virtualized `uniform_list` over rows of two cards each.
pub(crate) fn render_library_grid(
    view: &PlayerView,
    colors: &SidebarPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let colors = *colors;
    let row_count = grid_row_count(view.library_items.len());
    uniform_list(
        "library-grid-rows",
        row_count,
        cx.processor(move |this, range: Range<usize>, _window, cx| {
            this.library_grid.set_visible_rows(range.clone());
            let item_count = this.library_items.len();
            let mut rows = Vec::with_capacity(range.end.saturating_sub(range.start));
            for row_index in range {
                let start = row_index * 2;
                if start >= item_count {
                    break;
                }
                let row_len = (item_count - start).min(2);
                let mut cells = Vec::with_capacity(2);
                for column in 0..row_len {
                    let index = start + column;
                    let item = &this.library_items[index];
                    cells.push(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(render_grid_card(this, item, index, &colors, locale, cx))
                            .into_any_element(),
                    );
                }
                if grid_row_spacer_needed(row_len) {
                    cells.push(div().flex_1().min_w(px(0.)).into_any_element());
                }
                rows.push(
                    div()
                        .id(("library-grid-row", row_index))
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(6.))
                        .px(px(8.))
                        .pb(px(6.))
                        .children(cells)
                        .into_any_element(),
                );
            }
            rows
        }),
    )
    .flex_1()
    .min_h(px(0.))
    .into_any_element()
}

impl PlayerView {
    /// Drain background thumbnail results and queue missing grid thumbnails.
    pub(crate) fn pump_library_grid(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut dirty = self.library_grid.drain_results(window);
        let grid_visible = self.sidebar_visible
            && self.sidebar_tab == crate::sidebar::SidebarTab::Library
            && self.library_grid.mode == LibraryViewMode::Grid;
        if grid_visible && self.library_grid.request_missing(&self.library_items) {
            dirty = true;
        }
        if dirty {
            cx.notify();
        }
    }

    /// Drop all poster grid `RenderImage`s (view switch / sidebar close / shutdown).
    pub(crate) fn clear_library_thumbnails(&mut self, window: &mut Window) {
        self.library_grid.clear_thumbnails(window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_core::LibraryItem;

    fn item(id: i64, uri: &str, kind: MediaKind) -> LibraryItem {
        LibraryItem {
            id,
            folder_id: 1,
            uri: uri.to_string(),
            title: format!("Item {id}"),
            artist: None,
            album: None,
            media_kind: kind,
            duration_secs: Some(60.0),
            video_width: None,
            video_height: None,
            file_size: None,
            modified_at: Some(100),
            scanned_at: 1,
        }
    }

    #[test]
    fn filters_combine_tag_and_watched_state() {
        let items = vec![
            item(1, "/a.mp4", MediaKind::Video),
            item(2, "/b.flac", MediaKind::Audio),
            item(3, "/c.mp4", MediaKind::Video),
        ];
        let mut tags = HashMap::new();
        tags.insert("/a.mp4".to_string(), vec!["fav".to_string()]);
        tags.insert("/c.mp4".to_string(), vec!["fav".to_string()]);
        let mut watched = HashSet::new();
        watched.insert("/a.mp4".to_string());

        let all = filter_library_items(&items, LibraryWatchedFilter::All, None, &tags, &watched);
        assert_eq!(all.len(), 3);

        let watched_only =
            filter_library_items(&items, LibraryWatchedFilter::Watched, None, &tags, &watched);
        assert_eq!(watched_only.len(), 1);
        assert_eq!(watched_only[0].uri, "/a.mp4");

        let unwatched = filter_library_items(
            &items,
            LibraryWatchedFilter::Unwatched,
            Some("fav"),
            &tags,
            &watched,
        );
        assert_eq!(unwatched.len(), 1);
        assert_eq!(unwatched[0].uri, "/c.mp4");
    }

    #[test]
    fn tag_filtering_is_case_insensitive_for_mixed_case_tags() {
        let items = vec![
            item(1, "/upper.mp4", MediaKind::Video),
            item(2, "/lower.mp4", MediaKind::Video),
            item(3, "/other.mp4", MediaKind::Video),
        ];
        let mut tags = HashMap::new();
        tags.insert("/upper.mp4".to_string(), vec!["Road".to_string()]);
        tags.insert("/lower.mp4".to_string(), vec!["road".to_string()]);
        tags.insert("/other.mp4".to_string(), vec!["Chill".to_string()]);
        let watched = HashSet::new();

        for selected in ["road", "Road", "ROAD", "#road"] {
            let filtered = filter_library_items(
                &items,
                LibraryWatchedFilter::All,
                Some(selected),
                &tags,
                &watched,
            );
            assert_eq!(
                filtered
                    .iter()
                    .map(|item| item.uri.as_str())
                    .collect::<Vec<_>>(),
                vec!["/upper.mp4", "/lower.mp4"],
                "selected tag {selected:?}"
            );
        }
    }

    #[test]
    fn tag_input_submission_trims_and_rejects_blank() {
        assert_eq!(normalized_tag_input("  action "), Some("action".into()));
        assert_eq!(normalized_tag_input("   "), None);
        assert_eq!(normalized_tag_input(""), None);
    }

    #[test]
    fn only_odd_grid_rows_get_a_flexible_spacer() {
        assert!(grid_row_spacer_needed(1));
        assert!(!grid_row_spacer_needed(2));
        assert!(!grid_row_spacer_needed(0));
    }

    #[test]
    fn thumbnail_cache_keys_are_stable_and_include_mtime() {
        let first = thumbnail_cache_key("/library/a.mp4", Some(123));
        let second = thumbnail_cache_key("/library/a.mp4", Some(123));
        let changed = thumbnail_cache_key("/library/a.mp4", Some(124));
        let other = thumbnail_cache_key("/library/b.mp4", Some(123));
        assert_eq!(first, second);
        assert_ne!(first, changed);
        assert_ne!(first, other);
        assert_eq!(first.len(), 16);
        assert!(
            thumbnail_cache_path(Path::new("/tmp/cache"), &first).ends_with(format!("{first}.png"))
        );
    }

    #[test]
    fn thumbnail_lru_evicts_least_recently_used() {
        let mut lru = ThumbnailLru::new(2);
        let image = || {
            let buffer = image::RgbaImage::new(1, 1);
            Arc::new(RenderImage::new(SmallVec::from_elem(
                image::Frame::new(buffer),
                1,
            )))
        };
        assert!(lru.insert("a".into(), image()).is_empty());
        assert!(lru.insert("b".into(), image()).is_empty());
        assert!(lru.get("a").is_some());
        let evicted = lru.insert("c".into(), image());
        assert_eq!(evicted.len(), 1);
        assert!(lru.get("b").is_none());
        assert!(lru.get("a").is_some());
        assert!(lru.get("c").is_some());
        assert_eq!(lru.clear().len(), 2);
    }

    #[test]
    fn thumbnail_lru_replacement_evicts_replaced_image() {
        let mut lru = ThumbnailLru::new(2);
        let image = || {
            let buffer = image::RgbaImage::new(1, 1);
            Arc::new(RenderImage::new(SmallVec::from_elem(
                image::Frame::new(buffer),
                1,
            )))
        };
        let first = image();
        let first_clone = first.clone();
        assert!(lru.insert("a".into(), first).is_empty());
        let evicted = lru.insert("a".into(), image());
        assert_eq!(evicted.len(), 1);
        assert!(Arc::ptr_eq(&evicted[0], &first_clone));
        assert_eq!(lru.entries.len(), 1);
        assert!(lru.contains("a"));
        assert_eq!(lru.clear().len(), 1);
    }

    #[test]
    fn grid_request_window_matches_lru_capacity() {
        assert_eq!(MAX_GRID_THUMBNAIL_REQUESTS, GRID_THUMBNAIL_LRU_CAPACITY);
    }

    fn request(index: usize) -> ThumbRequest {
        ThumbRequest {
            uri: format!("/library/{index}.mp4"),
            path: PathBuf::from(format!("/library/{index}.mp4")),
            cache_key: format!("key-{index}"),
            is_audio: false,
            generation: 1,
        }
    }

    fn frame(uri: &str) -> ThumbnailFrame {
        ThumbnailFrame {
            uri: uri.to_string(),
            bucket_secs: 0,
            timestamp_secs: 0.0,
            width: 2,
            height: 2,
            pixels: vec![0; 16],
        }
    }

    #[test]
    fn frame_wait_exits_promptly_on_cancellation() {
        let base = Instant::now();
        let deadline = base + Duration::from_secs(15);
        let poll = Duration::from_millis(50);

        let cancelled = AtomicBool::new(true);
        let mut pre_cancelled_polls = 0;
        let result = wait_for_thumbnail_frame_impl(
            "/library/a.mp4",
            deadline,
            || cancelled.load(Ordering::SeqCst),
            poll,
            || base,
            |_| {
                pre_cancelled_polls += 1;
                Some(frame("/library/a.mp4"))
            },
        );
        assert!(result.is_none());
        assert_eq!(pre_cancelled_polls, 0);

        let cancel = AtomicBool::new(false);
        let now = Cell::new(base);
        let mut waits = Vec::new();
        let result = wait_for_thumbnail_frame_impl(
            "/library/a.mp4",
            deadline,
            || cancel.load(Ordering::SeqCst),
            poll,
            || now.get(),
            |wait| {
                waits.push(wait);
                now.set(now.get() + wait);
                cancel.store(true, Ordering::SeqCst);
                None
            },
        );
        assert!(result.is_none());
        assert_eq!(waits, vec![poll]);
    }

    #[test]
    fn cancelled_loop_skips_queued_requests() {
        let (tx, rx) = unbounded::<ThumbRequest>();
        for index in 0..3 {
            tx.send(request(index)).unwrap();
        }
        drop(tx);
        let cancelled = AtomicBool::new(true);
        let current_generation = AtomicU64::new(1);
        let mut processed = 0;
        let mut sent = 0;
        run_thumbnail_loop(
            rx,
            &cancelled,
            &current_generation,
            |_| {
                processed += 1;
                ThumbnailProcessing::Ready(None)
            },
            |_| {
                sent += 1;
                true
            },
        );
        assert_eq!(processed, 0);
        assert_eq!(sent, 0);

        let (tx, rx) = unbounded::<ThumbRequest>();
        for index in 0..3 {
            tx.send(request(index)).unwrap();
        }
        drop(tx);
        let cancel = AtomicBool::new(false);
        let mut processed = Vec::new();
        let mut sent = 0;
        run_thumbnail_loop(
            rx,
            &cancel,
            &current_generation,
            |request| {
                processed.push(request.uri.clone());
                cancel.store(true, Ordering::SeqCst);
                ThumbnailProcessing::Ready(None)
            },
            |_| {
                sent += 1;
                true
            },
        );
        assert_eq!(processed, vec!["/library/0.mp4"]);
        assert_eq!(sent, 0);
    }

    #[test]
    fn stale_generation_requests_are_skipped_and_results_dropped() {
        let (tx, rx) = unbounded::<ThumbRequest>();
        let mut stale = request(0);
        stale.generation = 1;
        let mut fresh = request(1);
        fresh.generation = 2;
        tx.send(stale).unwrap();
        tx.send(fresh).unwrap();
        drop(tx);
        let cancel = AtomicBool::new(false);
        let current_generation = AtomicU64::new(2);
        let mut processed = Vec::new();
        let mut sent = Vec::new();
        run_thumbnail_loop(
            rx,
            &cancel,
            &current_generation,
            |request| {
                processed.push(request.uri.clone());
                ThumbnailProcessing::Ready(None)
            },
            |result| {
                sent.push(result.generation);
                true
            },
        );
        assert_eq!(processed, vec!["/library/1.mp4"]);
        assert_eq!(sent, vec![2]);

        let (tx, rx) = unbounded::<ThumbRequest>();
        let mut request = request(0);
        request.generation = 5;
        tx.send(request).unwrap();
        drop(tx);
        let current_generation = AtomicU64::new(5);
        let mut sent = 0;
        run_thumbnail_loop(
            rx,
            &cancel,
            &current_generation,
            |_| {
                current_generation.store(6, Ordering::SeqCst);
                ThumbnailProcessing::Ready(None)
            },
            |_| {
                sent += 1;
                true
            },
        );
        assert_eq!(sent, 0);
    }

    #[test]
    fn worker_shutdown_is_repeatable_and_sets_cancel_flag() {
        let worker = GridThumbnailWorker::start(Arc::new(AtomicU64::new(0)));
        let cancel = worker.cancel.clone();
        assert!(!cancel.load(Ordering::SeqCst));
        worker.shutdown();
        worker.shutdown();
        assert!(cancel.load(Ordering::SeqCst));
        drop(worker);
        assert!(cancel.load(Ordering::SeqCst));
    }

    #[test]
    fn grid_scroll_requests_visible_window_past_24_and_bumps_generation() {
        let state = LibraryGridState::new();
        let items: Vec<_> = (0..60)
            .map(|index| {
                item(
                    index as i64,
                    &format!("/library/{index}.mp4"),
                    MediaKind::Video,
                )
            })
            .collect();

        // 8 visible rows (16 items) + 2 prefetch rows above/below = 24 items
        // spanning indices 24..48.
        state.set_visible_rows(14..22);
        let requests = state.prepare_missing_requests(&items);
        assert_eq!(requests.len(), MAX_GRID_THUMBNAIL_REQUESTS);
        let requested_indices: std::collections::BTreeSet<usize> = requests
            .iter()
            .filter_map(|request| {
                request
                    .uri
                    .strip_prefix("/library/")?
                    .strip_suffix(".mp4")?
                    .parse()
                    .ok()
            })
            .collect();
        assert_eq!(requested_indices, (24..48).collect());
        assert_eq!(requests[0].uri, "/library/28.mp4");
        let generation = state.request_generation();

        // A one-row scroll stays within the prefetch threshold and keeps the
        // generation stable while only newly exposed items are requested.
        state.set_visible_rows(15..23);
        let requests = state.prepare_missing_requests(&items);
        assert_eq!(state.request_generation(), generation);
        let newly_requested: Vec<_> = requests.iter().map(|r| r.uri.as_str()).collect();
        assert_eq!(newly_requested, vec!["/library/48.mp4", "/library/49.mp4"]);

        // A larger viewport shift invalidates stale requests.
        state.set_visible_rows(20..28);
        let requests = state.prepare_missing_requests(&items);
        assert_eq!(state.request_generation(), generation + 1);
        assert_eq!(requests.len(), MAX_GRID_THUMBNAIL_REQUESTS);
        assert!(requests.iter().all(|r| r.generation == generation + 1));

        // Filter changes also invalidate in-flight requests.
        state.note_filter_changed();
        assert_eq!(state.request_generation(), generation + 2);
        assert!(state.requested.borrow().is_empty());

        // Small libraries with an odd final row still return valid indices.
        assert_eq!(grid_request_indices(3, 1..2), vec![2, 0, 1]);
        assert!(grid_request_indices(0, 0..0).is_empty());
    }

    #[test]
    fn grid_requests_last_odd_row_and_skips_failed_thumbnails_beyond_24() {
        let state = LibraryGridState::new();
        let items: Vec<_> = (0..53)
            .map(|index| {
                item(
                    index as i64,
                    &format!("/library/{index}.mp4"),
                    MediaKind::Video,
                )
            })
            .collect();

        // Last row (row 26, item 52) is an odd single-card row far beyond the
        // first 24 items. Prefetch reaches above it without overrunning.
        state.set_visible_rows(25..27);
        let requests = state.prepare_missing_requests(&items);
        let uris: Vec<&str> = requests.iter().map(|r| r.uri.as_str()).collect();
        assert_eq!(
            uris,
            vec![
                "/library/50.mp4",
                "/library/51.mp4",
                "/library/52.mp4",
                "/library/48.mp4",
                "/library/49.mp4",
                "/library/46.mp4",
                "/library/47.mp4",
            ]
        );
        assert!(requests.len() <= MAX_GRID_THUMBNAIL_REQUESTS);
        let generation = state.request_generation();
        assert!(requests.iter().all(|r| r.generation == generation));

        // Failed thumbnails stay skipped on the next prepare pass.
        state
            .failed
            .borrow_mut()
            .insert("/library/52.mp4".to_string());
        state.note_filter_changed();
        let requests = state.prepare_missing_requests(&items);
        assert!(!requests.iter().any(|r| r.uri == "/library/52.mp4"));
        assert!(
            requests
                .iter()
                .all(|r| r.generation == state.request_generation())
        );
    }

    #[test]
    fn thumbnail_lru_stays_bounded_at_24_for_48_inserts() {
        let mut lru = ThumbnailLru::new(GRID_THUMBNAIL_LRU_CAPACITY);
        let image = || {
            let buffer = image::RgbaImage::new(1, 1);
            Arc::new(RenderImage::new(SmallVec::from_elem(
                image::Frame::new(buffer),
                1,
            )))
        };
        let mut evicted = 0;
        for index in 0..48 {
            let removed = lru.insert(format!("k{index}"), image());
            evicted += removed.len();
            assert!(lru.entries.len() <= GRID_THUMBNAIL_LRU_CAPACITY);
        }
        assert_eq!(lru.entries.len(), GRID_THUMBNAIL_LRU_CAPACITY);
        assert_eq!(evicted, 24);
        assert!(!lru.contains("k0"));
        assert!(!lru.contains("k23"));
        assert!(lru.contains("k24"));
        assert!(lru.contains("k47"));
        assert_eq!(lru.clear().len(), GRID_THUMBNAIL_LRU_CAPACITY);
    }

    #[test]
    fn frame_wait_uses_single_deadline_across_timeout_stale_and_valid() {
        let base = Instant::now();
        let deadline = base + Duration::from_millis(120);
        let poll = Duration::from_millis(50);
        let cancel = AtomicBool::new(false);
        let now = Cell::new(base);
        let mut waits = Vec::new();
        let mut responses: VecDeque<Option<ThumbnailFrame>> = VecDeque::from([
            None,
            Some(frame("/library/stale.mp4")),
            Some(frame("/library/a.mp4")),
        ]);
        let result = wait_for_thumbnail_frame_impl(
            "/library/a.mp4",
            deadline,
            || cancel.load(Ordering::SeqCst),
            poll,
            || now.get(),
            |wait| {
                waits.push(wait);
                now.set(now.get() + wait);
                responses.pop_front().flatten()
            },
        );
        let result = result.expect("valid frame should be returned within deadline");
        assert_eq!(result.uri, "/library/a.mp4");
        assert_eq!(
            waits,
            vec![
                Duration::from_millis(50),
                Duration::from_millis(50),
                Duration::from_millis(20),
            ]
        );
    }
}
