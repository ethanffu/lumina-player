//! Bounded candidate traversal state for background video metadata probes.
//!
//! The storage query returns a fixed-size ordered page of library videos
//! missing duration/dimensions. This queue keeps a keyset cursor so a full
//! page of corrupt, unsupported or already-failed files never starves later
//! candidates, and tracks per-URI expected `modified_at` values so probes of
//! replaced files cannot overwrite newer metadata.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;

use lumina_backend_mpv::VideoProbeRequest;
use lumina_core::{LibraryItem, VideoMetadataProbeCursor};

struct InFlightProbe {
    expected_modified_at: Option<i64>,
    generation: u64,
}

pub(crate) struct VideoProbeQueue {
    requested: HashMap<String, VecDeque<InFlightProbe>>,
    failed: HashSet<String>,
    completed: HashSet<String>,
    cursor: Option<VideoMetadataProbeCursor>,
    generation: u64,
    needs_refill: bool,
    exhausted: bool,
}

impl VideoProbeQueue {
    pub(crate) fn new() -> Self {
        Self {
            requested: HashMap::new(),
            failed: HashSet::new(),
            completed: HashSet::new(),
            cursor: None,
            generation: 0,
            needs_refill: true,
            exhausted: false,
        }
    }

    /// External library refresh: restart bounded traversal and retry failed
    /// files while keeping partial probes that completed successfully.
    pub(crate) fn reset_for_library_change(&mut self) {
        self.cursor = None;
        self.generation = self.generation.wrapping_add(1);
        self.needs_refill = true;
        self.exhausted = false;
        self.failed.clear();
    }

    fn has_current_request(&self, uri: &str) -> bool {
        self.requested.get(uri).is_some_and(|in_flight| {
            in_flight
                .iter()
                .any(|entry| entry.generation == self.generation)
        })
    }

    fn current_in_flight_count(&self) -> usize {
        self.requested
            .values()
            .flatten()
            .filter(|entry| entry.generation == self.generation)
            .count()
    }

    /// True when the foreground pump should fetch one bounded candidate page.
    pub(crate) fn should_fetch_candidates(&self, refill_threshold: usize) -> bool {
        self.needs_refill || (!self.exhausted && self.current_in_flight_count() < refill_threshold)
    }

    pub(crate) fn cursor(&self) -> Option<VideoMetadataProbeCursor> {
        self.cursor
    }

    /// Register one candidate page and return probe requests for entries not
    /// already in flight, failed or partially completed. Always advances the
    /// cursor past the page so skipped failures cannot block later rows.
    pub(crate) fn enqueue_page(
        &mut self,
        page: &[LibraryItem],
        page_limit: usize,
    ) -> Vec<VideoProbeRequest> {
        let mut requests = Vec::new();
        for item in page {
            if self.has_current_request(&item.uri)
                || self.failed.contains(&item.uri)
                || self.completed.contains(&item.uri)
            {
                continue;
            }
            let Some(path) = item.source().local_path().map(PathBuf::from) else {
                continue;
            };
            self.requested
                .entry(item.uri.clone())
                .or_default()
                .push_back(InFlightProbe {
                    expected_modified_at: item.modified_at,
                    generation: self.generation,
                });
            requests.push(VideoProbeRequest {
                uri: item.uri.clone(),
                path,
            });
        }
        if let Some(last) = page.last() {
            self.cursor = Some(VideoMetadataProbeCursor::after(last));
        }
        self.needs_refill = false;
        self.exhausted = page.len() < page_limit.max(1);
        requests
    }

    /// Remove a completed request and return the `modified_at` observed when
    /// it was queued (if it was still tracked).
    #[cfg(test)]
    pub(crate) fn take_in_flight(&mut self, uri: &str) -> Option<Option<i64>> {
        self.take_in_flight_status(uri)
            .map(|(expected, _)| expected)
    }

    /// Remove the oldest in-flight request for `uri`, returning the expected
    /// `modified_at` and whether it predates the latest library refresh. The
    /// worker processes requests FIFO, so a post-refresh probe queued behind
    /// an older one is still correlated with its own `modified_at` value.
    pub(crate) fn take_in_flight_status(&mut self, uri: &str) -> Option<(Option<i64>, bool)> {
        let (entry, empty) = {
            let in_flight = self.requested.get_mut(uri)?;
            let entry = in_flight.pop_front()?;
            (entry, in_flight.is_empty())
        };
        if empty {
            self.requested.remove(uri);
        }
        Some((
            entry.expected_modified_at,
            entry.generation != self.generation,
        ))
    }

    pub(crate) fn mark_failed(&mut self, uri: &str) {
        self.failed.insert(uri.to_string());
    }

    pub(crate) fn mark_partial_completed(&mut self, uri: &str) {
        self.completed.insert(uri.to_string());
    }

    /// The database row changed or vanished while probing; restart traversal
    /// without marking the URI complete so its replacement is probed fresh.
    pub(crate) fn mark_stale(&mut self) {
        self.cursor = None;
        self.needs_refill = true;
        self.exhausted = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_core::MediaKind;

    fn item(id: i64, uri: &str) -> LibraryItem {
        LibraryItem {
            id,
            folder_id: 1,
            uri: uri.to_string(),
            title: format!("Clip {id}"),
            artist: None,
            album: None,
            media_kind: MediaKind::Video,
            duration_secs: None,
            video_width: None,
            video_height: None,
            file_size: Some(1),
            modified_at: Some(100 + id),
            scanned_at: 1,
        }
    }

    #[test]
    fn failed_first_batch_does_not_starve_later_candidates_or_retry_forever() {
        let items: Vec<LibraryItem> = (0..6)
            .map(|index| item(index, &format!("/media/clip{index}.mp4")))
            .collect();
        let mut queue = VideoProbeQueue::new();
        assert!(queue.should_fetch_candidates(2));

        let first = queue.enqueue_page(&items[..4], 4);
        assert_eq!(first.len(), 4);
        assert_eq!(
            queue.cursor(),
            Some(VideoMetadataProbeCursor::after(&items[3]))
        );
        assert!(!queue.should_fetch_candidates(2));

        // Every file in the first page fails (for example corrupt/unsupported).
        for request in first {
            assert!(queue.take_in_flight(&request.uri).is_some());
            queue.mark_failed(&request.uri);
        }
        assert!(
            queue.should_fetch_candidates(2),
            "full page of failures must advance traversal"
        );

        let second = queue.enqueue_page(&items[4..], 4);
        let second_uris: Vec<&str> = second.iter().map(|request| request.uri.as_str()).collect();
        assert_eq!(second_uris, vec!["/media/clip4.mp4", "/media/clip5.mp4"]);
        for (offset, request) in second.into_iter().enumerate() {
            let expected_modified_at = Some(100 + 4 + offset as i64);
            assert_eq!(
                queue.take_in_flight(&request.uri),
                Some(expected_modified_at)
            );
        }
        assert!(
            !queue.should_fetch_candidates(2),
            "exhausted traversal must not retry the failed batch"
        );

        // An explicit library refresh retries failed entries from the start.
        queue.reset_for_library_change();
        assert!(queue.should_fetch_candidates(2));
        assert_eq!(queue.cursor(), None);
        let retried = queue.enqueue_page(&items[..1], 4);
        assert_eq!(retried.len(), 1);
        assert_eq!(retried[0].uri, "/media/clip0.mp4");
    }

    #[test]
    fn skipped_items_on_a_full_page_still_advance_the_cursor() {
        let items: Vec<LibraryItem> = (0..5)
            .map(|index| item(index, &format!("/media/skip{index}.mp4")))
            .collect();
        let mut queue = VideoProbeQueue::new();
        queue.mark_failed(&items[0].uri);
        queue.mark_failed(&items[1].uri);
        queue.mark_partial_completed(&items[2].uri);

        let requests = queue.enqueue_page(&items[..4], 4);
        let uris: Vec<&str> = requests
            .iter()
            .map(|request| request.uri.as_str())
            .collect();
        assert_eq!(uris, vec!["/media/skip3.mp4"]);
        assert_eq!(
            queue.cursor(),
            Some(VideoMetadataProbeCursor::after(&items[3]))
        );
        assert!(
            queue.should_fetch_candidates(2),
            "a full page with skipped entries must keep traversing"
        );

        let tail = queue.enqueue_page(&items[4..], 4);
        assert_eq!(tail.len(), 1);
        assert!(!queue.should_fetch_candidates(2));
    }

    #[test]
    fn stale_write_restarts_traversal_for_replaced_file() {
        let original = item(1, "/media/replace.mp4");
        let mut queue = VideoProbeQueue::new();
        let requests = queue.enqueue_page(std::slice::from_ref(&original), 4);
        assert_eq!(requests.len(), 1);
        assert_eq!(
            queue.take_in_flight(&original.uri),
            Some(original.modified_at)
        );

        queue.mark_stale();
        assert_eq!(queue.cursor(), None);
        assert!(queue.should_fetch_candidates(2));

        let mut replacement = original.clone();
        replacement.modified_at = Some(999);
        let requests = queue.enqueue_page(std::slice::from_ref(&replacement), 4);
        assert_eq!(requests.len(), 1);
        assert_eq!(queue.take_in_flight(&replacement.uri), Some(Some(999)));
    }

    #[test]
    fn library_refresh_ignores_old_in_flight_results_and_reprobes_fresh() {
        let original = item(1, "/media/replace.mp4");
        let mut queue = VideoProbeQueue::new();
        assert_eq!(
            queue.enqueue_page(std::slice::from_ref(&original), 4).len(),
            1
        );

        // A rescan happens while the old probe is still in flight. The new
        // traversal queues a probe for the current row version behind it.
        queue.reset_for_library_change();
        assert!(queue.should_fetch_candidates(2));
        let mut replacement = original.clone();
        replacement.modified_at = Some(999);
        let requests = queue.enqueue_page(std::slice::from_ref(&replacement), 4);
        assert_eq!(requests.len(), 1);

        // The worker is FIFO: the old result is discarded as stale even if it
        // reports an error, and the fresh result keeps the new modified_at.
        assert_eq!(
            queue.take_in_flight_status(&original.uri),
            Some((Some(100 + 1), true))
        );
        assert_eq!(
            queue.take_in_flight_status(&replacement.uri),
            Some((Some(999), false))
        );
        assert!(!queue.should_fetch_candidates(2));
    }

    #[test]
    fn library_refresh_retries_failures_but_skips_partial_completions() {
        let items: Vec<LibraryItem> = (0..2)
            .map(|index| item(index, &format!("/media/mix{index}.mp4")))
            .collect();
        let mut queue = VideoProbeQueue::new();
        let requests = queue.enqueue_page(&items, 4);
        assert_eq!(requests.len(), 2);
        assert!(queue.take_in_flight(&items[0].uri).is_some());
        queue.mark_failed(&items[0].uri);
        assert!(queue.take_in_flight(&items[1].uri).is_some());
        queue.mark_partial_completed(&items[1].uri);

        queue.reset_for_library_change();
        let retried: Vec<String> = queue
            .enqueue_page(&items, 4)
            .into_iter()
            .map(|request| request.uri)
            .collect();
        assert_eq!(retried, vec!["/media/mix0.mp4"]);
        assert_eq!(
            queue.take_in_flight_status(&items[0].uri),
            Some((Some(100), false))
        );
    }
}
