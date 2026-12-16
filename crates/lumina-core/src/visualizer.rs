//! Pure-Rust audio analysis and cover-art palette extraction.
//!
//! * [`AudioAnalysisExchange`] is a lock-light latest-value exchange between
//!   the playback backend and the UI. Producers overwrite the newest frame
//!   instead of queuing; the UI polls generations so no redraws are emitted
//!   when playback is paused, stopped or showing video.
//! * [`AudioAnalyzer`] converts mono/stereo PCM into 32 smoothed logarithmic
//!   spectrum bands and 64 waveform samples using an inline radix-2 FFT.
//! * [`extract_dominant_colors`] derives a dominant and secondary accent pair
//!   from decoded RGBA artwork pixels, clamped dark enough to keep light
//!   foreground text readable.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, TryLockError};

use serde::{Deserialize, Serialize};

/// Number of logarithmic spectrum bands produced by the analyzer.
pub const SPECTRUM_BANDS: usize = 32;
/// Number of waveform samples produced by the analyzer.
pub const WAVEFORM_SAMPLES: usize = 64;
/// Radix-2 FFT window size (power of two).
pub const FFT_SIZE: usize = 2048;
/// Lowest frequency covered by the logarithmic spectrum bands.
pub const SPECTRUM_MIN_HZ: f32 = 30.0;
/// Highest frequency covered by the logarithmic spectrum bands (clamped to
/// Nyquist for low sample rates).
pub const SPECTRUM_MAX_HZ: f32 = 16_000.0;
/// Rise coefficient applied to spectrum bands per analysis frame.
pub const SPECTRUM_ATTACK: f32 = 0.55;
/// Fall coefficient applied to spectrum bands per analysis frame.
pub const SPECTRUM_RELEASE: f32 = 0.16;

/// Real-time audio visualizer rendering mode stored in `[appearance]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisualizerMode {
    /// Do not render a visualizer or poll audio analysis frames.
    Off,
    /// Animated spectrum bars driven by the 32 logarithmic FFT bands.
    #[default]
    SpectrumBars,
    /// Oscilloscope-style waveform driven by the 64 PCM samples.
    Waveform,
}

impl VisualizerMode {
    pub const ALL: [VisualizerMode; 3] = [
        VisualizerMode::Off,
        VisualizerMode::SpectrumBars,
        VisualizerMode::Waveform,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::SpectrumBars => "spectrum_bars",
            Self::Waveform => "waveform",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::SpectrumBars,
            Self::SpectrumBars => Self::Waveform,
            Self::Waveform => Self::Off,
        }
    }
}

/// One analyzed audio frame (32 spectrum bands + 64 waveform samples).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnalysisFrame {
    /// Monotonic generation assigned by [`AudioAnalysisExchange::publish`].
    pub generation: u64,
    /// Smoothed logarithmic spectrum bands in `0.0..=1.0`.
    pub spectrum: [f32; SPECTRUM_BANDS],
    /// Recent waveform samples in `-1.0..=1.0`.
    pub waveform: [f32; WAVEFORM_SAMPLES],
}

impl Default for AnalysisFrame {
    fn default() -> Self {
        Self {
            generation: 0,
            spectrum: [0.0; SPECTRUM_BANDS],
            waveform: [0.0; WAVEFORM_SAMPLES],
        }
    }
}

struct ExchangeInner {
    frame: Mutex<AnalysisFrame>,
    generation: AtomicU64,
    active: AtomicBool,
}

/// Shared latest-value slot for analyzed audio frames.
///
/// Publishing and resetting are O(1) and never block on the UI. Consumers use
/// [`AudioAnalysisExchange::take_if_newer`] with `try_lock`, so a contended
/// read simply skips that frame instead of stalling the render thread.
#[derive(Clone)]
pub struct AudioAnalysisExchange {
    inner: Arc<ExchangeInner>,
}

impl Default for AudioAnalysisExchange {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioAnalysisExchange {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(ExchangeInner {
                frame: Mutex::new(AnalysisFrame::default()),
                generation: AtomicU64::new(0),
                active: AtomicBool::new(false),
            }),
        }
    }

    /// Publish a new spectrum/waveform frame. Values are clamped and sanitized
    /// before being exposed. Returns the new monotonic generation.
    pub fn publish(
        &self,
        spectrum: [f32; SPECTRUM_BANDS],
        waveform: [f32; WAVEFORM_SAMPLES],
    ) -> u64 {
        let generation = self
            .inner
            .generation
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        let mut clean_spectrum = [0.0f32; SPECTRUM_BANDS];
        for (slot, value) in clean_spectrum.iter_mut().zip(spectrum.iter()) {
            *slot = if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
        let mut clean_waveform = [0.0f32; WAVEFORM_SAMPLES];
        for (slot, value) in clean_waveform.iter_mut().zip(waveform.iter()) {
            *slot = if value.is_finite() {
                value.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
        {
            let mut frame = self
                .inner
                .frame
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *frame = AnalysisFrame {
                generation,
                spectrum: clean_spectrum,
                waveform: clean_waveform,
            };
        }
        self.inner.active.store(true, Ordering::Release);
        generation
    }

    /// Publish an [`AnalysisFrame`] produced by [`AudioAnalyzer`].
    pub fn publish_frame(&self, frame: AnalysisFrame) -> u64 {
        self.publish(frame.spectrum, frame.waveform)
    }

    /// Clear the exchange to silence and mark it inactive (used when playback
    /// pauses/stops, switches to video or audio decoding becomes unavailable).
    pub fn reset(&self) {
        self.inner.active.store(false, Ordering::Release);
        let mut frame = self
            .inner
            .frame
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *frame = AnalysisFrame::default();
    }

    /// Current monotonic generation.
    pub fn generation(&self) -> u64 {
        self.inner.generation.load(Ordering::Acquire)
    }

    /// True while frames are actively being published.
    pub fn is_active(&self) -> bool {
        self.inner.active.load(Ordering::Acquire)
    }

    /// Copy the latest frame (zeroed before the first publish or after reset).
    pub fn latest(&self) -> AnalysisFrame {
        *self
            .inner
            .frame
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Return the latest frame only when it is newer than `seen_generation`.
    /// Uses `try_lock` so the render thread never blocks on the producer.
    pub fn take_if_newer(&self, seen_generation: u64) -> Option<AnalysisFrame> {
        match self.inner.frame.try_lock() {
            Ok(frame) if frame.generation > seen_generation => Some(*frame),
            Ok(_) | Err(TryLockError::WouldBlock) | Err(TryLockError::Poisoned(_)) => None,
        }
    }
}

/// Minimal complex number used by the inline radix-2 FFT.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Complex {
    pub re: f32,
    pub im: f32,
}

impl Complex {
    pub const fn new(re: f32, im: f32) -> Self {
        Self { re, im }
    }

    #[inline]
    fn multiply(self, other: Self) -> Self {
        Self {
            re: self.re * other.re - self.im * other.im,
            im: self.re * other.im + self.im * other.re,
        }
    }
}

/// In-place iterative radix-2 FFT. `buffer.len()` must be a power of two.
pub fn radix2_fft(buffer: &mut [Complex]) {
    let n = buffer.len();
    if n <= 1 || !n.is_power_of_two() {
        return;
    }
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buffer.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let angle = -2.0 * std::f32::consts::PI / len as f32;
        let wlen = Complex::new(angle.cos(), angle.sin());
        let mut start = 0usize;
        while start < n {
            let mut w = Complex::new(1.0, 0.0);
            let half = len / 2;
            for k in 0..half {
                let u = buffer[start + k];
                let v = buffer[start + k + half].multiply(w);
                buffer[start + k] = Complex::new(u.re + v.re, u.im + v.im);
                buffer[start + k + half] = Complex::new(u.re - v.re, u.im - v.im);
                w = w.multiply(wlen);
            }
            start += len;
        }
        len <<= 1;
    }
}

/// Symmetric Hann window of `size` samples.
pub fn hann_window(size: usize) -> Vec<f32> {
    if size == 0 {
        return Vec::new();
    }
    if size == 1 {
        return vec![1.0];
    }
    let denom = (size - 1) as f32;
    (0..size)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / denom).cos())
        .collect()
}

/// Map `bands` logarithmically from `SPECTRUM_MIN_HZ` to `SPECTRUM_MAX_HZ`
/// (clamped to Nyquist) onto non-overlapping FFT bin ranges `[start, end)`.
pub fn logarithmic_band_ranges(
    fft_size: usize,
    sample_rate: u32,
    bands: usize,
) -> Vec<(usize, usize)> {
    if bands == 0 || fft_size < 4 {
        return Vec::new();
    }
    let sample_rate = if sample_rate == 0 {
        48_000
    } else {
        sample_rate
    };
    let nyquist = sample_rate as f32 / 2.0;
    let min_hz = SPECTRUM_MIN_HZ.min(nyquist * 0.5).max(1.0);
    let max_hz = SPECTRUM_MAX_HZ.min(nyquist).max(min_hz * 1.01);
    let max_bin = fft_size / 2;
    let ratio = max_hz / min_hz;
    let mut ranges = Vec::with_capacity(bands);
    let mut previous_end = 1usize;
    for band in 0..bands {
        let f0 = min_hz * ratio.powf(band as f32 / bands as f32);
        let f1 = min_hz * ratio.powf((band + 1) as f32 / bands as f32);
        let start = (((f0 * fft_size as f32 / sample_rate as f32).floor()) as usize)
            .max(previous_end)
            .min(max_bin);
        let end = (((f1 * fft_size as f32 / sample_rate as f32).ceil()) as usize)
            .max(start + 1)
            .min(max_bin + 1);
        let end = end.max(start + 1).min(max_bin + 1);
        ranges.push((start, end));
        previous_end = end.max(previous_end);
    }
    ranges
}

/// Smooth a target spectrum into the previous frame using separate rise and
/// fall coefficients. All values stay within `0.0..=1.0`.
pub fn smooth_spectrum(
    previous: &[f32; SPECTRUM_BANDS],
    target: &[f32; SPECTRUM_BANDS],
) -> [f32; SPECTRUM_BANDS] {
    let mut out = [0.0f32; SPECTRUM_BANDS];
    for ((slot, previous_value), target_value) in
        out.iter_mut().zip(previous.iter()).zip(target.iter())
    {
        let prev = if previous_value.is_finite() {
            previous_value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let next = if target_value.is_finite() {
            target_value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let coefficient = if next > prev {
            SPECTRUM_ATTACK
        } else {
            SPECTRUM_RELEASE
        };
        *slot = (prev + (next - prev) * coefficient).clamp(0.0, 1.0);
    }
    out
}

/// Extract 64 signed peak samples from the most recent PCM history.
pub fn extract_waveform(samples: &[f32]) -> [f32; WAVEFORM_SAMPLES] {
    let mut out = [0.0f32; WAVEFORM_SAMPLES];
    if samples.is_empty() {
        return out;
    }
    let take = samples.len().min(FFT_SIZE);
    let slice = &samples[samples.len() - take..];
    for (index, slot) in out.iter_mut().enumerate() {
        let start = index * take / WAVEFORM_SAMPLES;
        let end = ((index + 1) * take / WAVEFORM_SAMPLES)
            .max(start + 1)
            .min(take);
        if start >= end {
            continue;
        }
        let mut peak = 0.0f32;
        let mut chosen = 0.0f32;
        for &sample in &slice[start..end] {
            let value = if sample.is_finite() { sample } else { 0.0 };
            let magnitude = value.abs();
            if magnitude > peak {
                peak = magnitude;
                chosen = value;
            }
        }
        *slot = chosen.clamp(-1.0, 1.0);
    }
    out
}

/// Convert interleaved signed 16-bit little-endian PCM bytes into mono `f32`
/// samples in `-1.0..=1.0`.
pub fn pcm_s16le_to_mono_f32(bytes: &[u8], channels: usize) -> Vec<f32> {
    let channels = channels.max(1);
    let Some(frame_bytes) = channels.checked_mul(2) else {
        return Vec::new();
    };
    let usable = bytes.len() / frame_bytes;
    let mut out = Vec::with_capacity(usable);
    for frame in 0..usable {
        let mut sum = 0.0f32;
        let base = frame * frame_bytes;
        for channel in 0..channels {
            let offset = base + channel * 2;
            let sample = i16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as f32;
            sum += sample / 32768.0;
        }
        out.push((sum / channels as f32).clamp(-1.0, 1.0));
    }
    out
}

/// Stateful PCM analyzer producing smoothed spectrum bands and waveform data.
pub struct AudioAnalyzer {
    sample_rate: u32,
    history: Vec<f32>,
    bands: [f32; SPECTRUM_BANDS],
    fft: Vec<Complex>,
    window: Vec<f32>,
    ranges: Vec<(usize, usize)>,
}

impl AudioAnalyzer {
    pub fn new(sample_rate: u32) -> Self {
        let sample_rate = if sample_rate == 0 {
            48_000
        } else {
            sample_rate
        };
        Self {
            sample_rate,
            history: Vec::with_capacity(FFT_SIZE),
            bands: [0.0; SPECTRUM_BANDS],
            fft: vec![Complex::default(); FFT_SIZE],
            window: hann_window(FFT_SIZE),
            ranges: logarithmic_band_ranges(FFT_SIZE, sample_rate, SPECTRUM_BANDS),
        }
    }

    /// Reset history and smoothing state (seek, track change, pause).
    pub fn reset(&mut self) {
        self.history.clear();
        self.bands = [0.0; SPECTRUM_BANDS];
    }

    fn set_sample_rate(&mut self, sample_rate: u32) {
        let sample_rate = if sample_rate == 0 {
            48_000
        } else {
            sample_rate
        };
        if sample_rate != self.sample_rate {
            self.sample_rate = sample_rate;
            self.ranges = logarithmic_band_ranges(FFT_SIZE, sample_rate, SPECTRUM_BANDS);
        }
    }

    fn push_mono(&mut self, mono: &[f32]) {
        if mono.len() >= FFT_SIZE {
            self.history.clear();
            self.history
                .extend_from_slice(&mono[mono.len() - FFT_SIZE..]);
            return;
        }
        self.history.extend_from_slice(mono);
        if self.history.len() > FFT_SIZE {
            let excess = self.history.len() - FFT_SIZE;
            self.history.drain(..excess);
        }
    }

    /// Analyze a chunk of mono samples and return the smoothed analysis frame.
    pub fn process_mono(&mut self, mono: &[f32], sample_rate: u32) -> AnalysisFrame {
        self.set_sample_rate(sample_rate);
        self.push_mono(mono);

        let offset = FFT_SIZE - self.history.len();
        for (index, slot) in self.fft.iter_mut().enumerate() {
            let sample = if index < offset {
                0.0
            } else {
                let value = self.history[index - offset];
                if value.is_finite() {
                    value.clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            };
            *slot = Complex::new(sample * self.window[index], 0.0);
        }
        radix2_fft(&mut self.fft);

        // Normalize for the Hann coherent gain (0.5) and two-sided spectrum.
        let norm = 2.0 / (FFT_SIZE as f32 * 0.5);
        let mut target = [0.0f32; SPECTRUM_BANDS];
        for (band, &(start, end)) in self.ranges.iter().enumerate() {
            let mut peak = 0.0f32;
            let end = end.min(self.fft.len());
            if start < end {
                for value in &self.fft[start..end] {
                    let magnitude = (value.re * value.re + value.im * value.im).sqrt() * norm;
                    if magnitude > peak {
                        peak = magnitude;
                    }
                }
            }
            let db = 20.0 * peak.max(1.0e-5).log10();
            target[band] = ((db + 72.0) / 72.0).clamp(0.0, 1.0);
        }
        self.bands = smooth_spectrum(&self.bands, &target);
        let waveform = extract_waveform(&self.history);
        AnalysisFrame {
            generation: 0,
            spectrum: self.bands,
            waveform,
        }
    }

    /// Analyze interleaved `f32` PCM samples.
    pub fn process_interleaved_f32(
        &mut self,
        interleaved: &[f32],
        channels: usize,
        sample_rate: u32,
    ) -> AnalysisFrame {
        let channels = channels.max(1);
        let frames = interleaved.len() / channels;
        let mut mono = Vec::with_capacity(frames);
        for frame in 0..frames {
            let base = frame * channels;
            let mut sum = 0.0f32;
            for channel in 0..channels {
                let value = interleaved[base + channel];
                sum += if value.is_finite() { value } else { 0.0 };
            }
            mono.push((sum / channels as f32).clamp(-1.0, 1.0));
        }
        self.process_mono(&mono, sample_rate)
    }

    /// Analyze interleaved signed 16-bit little-endian PCM bytes.
    pub fn process_s16le_bytes(
        &mut self,
        bytes: &[u8],
        channels: usize,
        sample_rate: u32,
    ) -> AnalysisFrame {
        let mono = pcm_s16le_to_mono_f32(bytes, channels);
        self.process_mono(&mono, sample_rate)
    }
}

/// Dominant and secondary colors extracted from decoded artwork pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArtworkColors {
    pub dominant: [u8; 3],
    pub secondary: [u8; 3],
}

impl ArtworkColors {
    /// Convert the dominant color to a `(hue, saturation, lightness)` triple
    /// in `0.0..=1.0` where hue wraps around the color wheel.
    pub fn dominant_hsl(&self) -> (f32, f32, f32) {
        rgb_to_hsl(self.dominant[0], self.dominant[1], self.dominant[2])
    }

    /// Convert the secondary color to a `(hue, saturation, lightness)` triple.
    pub fn secondary_hsl(&self) -> (f32, f32, f32) {
        rgb_to_hsl(self.secondary[0], self.secondary[1], self.secondary[2])
    }
}

/// Minimum saturation of backdrop colors.
pub const BACKDROP_MIN_SATURATION: f32 = 0.30;
/// Maximum saturation of backdrop colors.
pub const BACKDROP_MAX_SATURATION: f32 = 0.80;
/// Minimum lightness of backdrop colors.
pub const BACKDROP_MIN_LIGHTNESS: f32 = 0.04;
/// Maximum lightness of backdrop colors.
pub const BACKDROP_MAX_LIGHTNESS: f32 = 0.18;
/// Minimum WCAG contrast ratio against white foreground text.
pub const MIN_BACKDROP_CONTRAST: f32 = 7.0;

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let r = r as f32 / 255.0;
    let g = g as f32 / 255.0;
    let b = b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    if (max - min).abs() < f32::EPSILON {
        return (0.0, 0.0, l);
    }
    let delta = max - min;
    let s = if l > 0.5 {
        delta / (2.0 - max - min)
    } else {
        delta / (max + min)
    };
    let hue = if max == r {
        ((g - b) / delta) % 6.0
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    ((hue / 6.0).rem_euclid(1.0), s.clamp(0.0, 1.0), l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0);
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    if s <= f32::EPSILON {
        let value = (l * 255.0).round().clamp(0.0, 255.0) as u8;
        return [value, value, value];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let channel = |t: f32| -> u8 {
        let mut t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            t = p + (q - p) * 6.0 * t;
        } else if t < 0.5 {
            t = q;
        } else if t < 2.0 / 3.0 {
            t = p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        } else {
            t = p;
        }
        (t * 255.0).round().clamp(0.0, 255.0) as u8
    };
    [channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0)]
}

fn srgb_channel_to_linear(value: u8) -> f32 {
    let c = value as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG relative luminance of an sRGB color.
pub fn relative_luminance(rgb: [u8; 3]) -> f32 {
    0.2126 * srgb_channel_to_linear(rgb[0])
        + 0.7152 * srgb_channel_to_linear(rgb[1])
        + 0.0722 * srgb_channel_to_linear(rgb[2])
}

/// WCAG contrast ratio between an sRGB color and pure white (`#FFFFFF`).
pub fn contrast_ratio_with_white(rgb: [u8; 3]) -> f32 {
    let luminance = relative_luminance(rgb);
    (1.0 + 0.05) / (luminance + 0.05)
}

fn clamp_backdrop_hsl(hue: f32, saturation: f32, lightness: f32) -> [u8; 3] {
    let hue = if hue.is_finite() {
        hue.rem_euclid(1.0)
    } else {
        0.58
    };
    let saturation = if saturation.is_finite() {
        saturation.clamp(BACKDROP_MIN_SATURATION, BACKDROP_MAX_SATURATION)
    } else {
        0.5
    };
    let mut lightness = if lightness.is_finite() {
        lightness.clamp(BACKDROP_MIN_LIGHTNESS, BACKDROP_MAX_LIGHTNESS)
    } else {
        0.12
    };
    loop {
        let rgb = hsl_to_rgb(hue, saturation, lightness);
        if contrast_ratio_with_white(rgb) >= MIN_BACKDROP_CONTRAST
            || lightness <= BACKDROP_MIN_LIGHTNESS
        {
            return rgb;
        }
        lightness = (lightness - 0.01).max(BACKDROP_MIN_LIGHTNESS);
    }
}

fn circular_hue_distance(a: f32, b: f32) -> f32 {
    let diff = (a - b).abs().rem_euclid(1.0);
    diff.min(1.0 - diff)
}

/// Extract a dominant and secondary backdrop color from RGBA8 pixels.
///
/// Returns `None` when the buffer is empty or has an invalid length. The
/// resulting colors are dark, saturation-clamped accents guaranteed to keep a
/// WCAG contrast ratio of at least [`MIN_BACKDROP_CONTRAST`] against white
/// foreground text.
pub fn extract_dominant_colors(rgba: &[u8], width: u32, height: u32) -> Option<ArtworkColors> {
    if width == 0 || height == 0 {
        return None;
    }
    let pixels = (width as usize).checked_mul(height as usize)?;
    if rgba.len() < pixels.checked_mul(4)? {
        return None;
    }

    const HUE_BUCKETS: usize = 24;
    #[derive(Clone, Copy, Default)]
    struct Bucket {
        weight: f32,
        r: f32,
        g: f32,
        b: f32,
        hue_x: f32,
        hue_y: f32,
        saturation: f32,
        lightness: f32,
    }
    let mut buckets = [Bucket::default(); HUE_BUCKETS];
    let mut total_weight = 0.0f32;
    let mut avg_r = 0.0f32;
    let mut avg_g = 0.0f32;
    let mut avg_b = 0.0f32;

    let stride = (pixels / 4096).max(1);
    let mut index = 0usize;
    while index < pixels {
        let offset = index * 4;
        let alpha = rgba[offset + 3];
        index += stride;
        if alpha < 16 {
            continue;
        }
        let (r, g, b) = (rgba[offset], rgba[offset + 1], rgba[offset + 2]);
        let (hue, saturation, lightness) = rgb_to_hsl(r, g, b);
        let midness = 1.0 - (2.0 * lightness - 1.0).abs();
        let weight = 0.04 + saturation * (0.35 + 0.65 * midness);
        total_weight += weight;
        avg_r += r as f32 * weight;
        avg_g += g as f32 * weight;
        avg_b += b as f32 * weight;

        if saturation >= 0.05 {
            let bucket_index = ((hue * HUE_BUCKETS as f32).floor() as usize) % HUE_BUCKETS;
            let angle = hue * std::f32::consts::TAU;
            let bucket = &mut buckets[bucket_index];
            bucket.weight += weight;
            bucket.r += r as f32 * weight;
            bucket.g += g as f32 * weight;
            bucket.b += b as f32 * weight;
            bucket.hue_x += angle.cos() * weight;
            bucket.hue_y += angle.sin() * weight;
            bucket.saturation += saturation * weight;
            bucket.lightness += lightness * weight;
        }
    }
    if total_weight <= 0.0 {
        return None;
    }

    let dominant_index = buckets
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.weight.total_cmp(&b.weight))
        .map(|(index, _)| index)
        .unwrap_or(0);
    let dominant = buckets[dominant_index];
    let dominant_hue = dominant
        .hue_y
        .atan2(dominant.hue_x)
        .rem_euclid(std::f32::consts::TAU)
        / std::f32::consts::TAU;
    let dominant_l = if dominant.weight > 0.0 {
        dominant.lightness / dominant.weight
    } else {
        0.12
    };
    let dominant_s = if dominant.weight > 0.0 {
        dominant.saturation / dominant.weight
    } else {
        0.0
    };

    let mut secondary_hue = (dominant_hue + 0.14).rem_euclid(1.0);
    let mut secondary_s = dominant_s;
    let mut secondary_l = dominant_l + 0.03;
    let mut secondary_weight = -1.0f32;
    for (index, bucket) in buckets.iter().enumerate() {
        if index == dominant_index || bucket.weight <= 0.0 {
            continue;
        }
        let hue = bucket
            .hue_y
            .atan2(bucket.hue_x)
            .rem_euclid(std::f32::consts::TAU)
            / std::f32::consts::TAU;
        if circular_hue_distance(hue, dominant_hue) < 0.12 {
            continue;
        }
        if bucket.weight > secondary_weight {
            secondary_weight = bucket.weight;
            secondary_hue = hue;
            secondary_s = bucket.saturation / bucket.weight;
            secondary_l = bucket.lightness / bucket.weight;
        }
    }

    // Nearly neutral artwork: derive a coherent dark pair from average tone.
    if dominant.weight <= 0.0 || (dominant_s < 0.08 && secondary_weight < 0.0) {
        let average = [
            (avg_r / total_weight).round().clamp(0.0, 255.0) as u8,
            (avg_g / total_weight).round().clamp(0.0, 255.0) as u8,
            (avg_b / total_weight).round().clamp(0.0, 255.0) as u8,
        ];
        let (hue, sat, light) = rgb_to_hsl(average[0], average[1], average[2]);
        let base_hue = if sat < 0.05 || (hue == 0.0 && light < 0.02) {
            0.58
        } else {
            hue
        };
        return Some(ArtworkColors {
            dominant: clamp_backdrop_hsl(base_hue, 0.34, light.min(0.10)),
            secondary: clamp_backdrop_hsl((base_hue + 0.16).rem_euclid(1.0), 0.40, 0.14),
        });
    }

    Some(ArtworkColors {
        dominant: clamp_backdrop_hsl(dominant_hue, dominant_s, dominant_l),
        secondary: clamp_backdrop_hsl(secondary_hue, secondary_s, secondary_l),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radix2_fft_detects_impulse_constant_and_sine_bins() {
        let mut impulse = vec![Complex::default(); 16];
        impulse[0] = Complex::new(1.0, 0.0);
        radix2_fft(&mut impulse);
        for bin in &impulse {
            assert!((bin.re - 1.0).abs() < 1e-4);
            assert!(bin.im.abs() < 1e-4);
        }

        let mut constant = vec![Complex::new(1.0, 0.0); 16];
        radix2_fft(&mut constant);
        assert!((constant[0].re - 16.0).abs() < 1e-3);
        for bin in &constant[1..] {
            assert!(bin.re.abs() < 1e-3 && bin.im.abs() < 1e-3);
        }

        let n = 64usize;
        let target_bin = 5usize;
        let mut sine: Vec<Complex> = (0..n)
            .map(|i| {
                Complex::new(
                    (2.0 * std::f32::consts::PI * target_bin as f32 * i as f32 / n as f32).sin(),
                    0.0,
                )
            })
            .collect();
        radix2_fft(&mut sine);
        let mag = |c: Complex| (c.re * c.re + c.im * c.im).sqrt();
        let peak_bin = (1..n / 2)
            .max_by(|a, b| mag(sine[*a]).total_cmp(&mag(sine[*b])))
            .unwrap();
        assert_eq!(peak_bin, target_bin);
        assert!((mag(sine[target_bin]) - n as f32 / 2.0).abs() < 0.5);
        assert!((mag(sine[n - target_bin]) - n as f32 / 2.0).abs() < 0.5);
    }

    #[test]
    fn homogeneous_fft_input_and_invalid_length_are_safe() {
        let mut tiny = vec![Complex::new(2.0, 0.0)];
        radix2_fft(&mut tiny);
        assert_eq!(tiny[0], Complex::new(2.0, 0.0));
        let mut non_power_two = vec![Complex::default(); 6];
        radix2_fft(&mut non_power_two);
        assert!(non_power_two.iter().all(|bin| *bin == Complex::default()));
    }

    #[test]
    fn logarithmic_band_ranges_are_monotonic_and_cover_audible_range() {
        let ranges = logarithmic_band_ranges(FFT_SIZE, 48_000, SPECTRUM_BANDS);
        assert_eq!(ranges.len(), SPECTRUM_BANDS);
        let mut previous_end = 0usize;
        for &(start, end) in &ranges {
            assert!(start >= previous_end, "bands must not overlap");
            assert!(end > start);
            assert!(end <= FFT_SIZE / 2 + 1);
            previous_end = end;
        }
        assert_eq!(ranges[0].0, 1);
        let last_freq_limit = ranges.last().unwrap().1 as f32 * 48_000.0 / FFT_SIZE as f32;
        assert!(last_freq_limit > 15_000.0);
        // Low bands are narrower in Hz than high bands (logarithmic spacing).
        let low_width = ranges[1].1 - ranges[1].0;
        let high_width = ranges[SPECTRUM_BANDS - 2].1 - ranges[SPECTRUM_BANDS - 2].0;
        assert!(high_width > low_width);

        let low_rate = logarithmic_band_ranges(FFT_SIZE, 8_000, SPECTRUM_BANDS);
        assert_eq!(low_rate.len(), SPECTRUM_BANDS);
        assert!(low_rate.iter().all(|(start, end)| end > start));
    }

    #[test]
    fn analyzer_maps_sine_to_expected_log_band_and_smooths() {
        let sample_rate = 48_000u32;
        let tone_hz = 1_000.0f32;
        let mut analyzer = AudioAnalyzer::new(sample_rate);
        let samples: Vec<f32> = (0..FFT_SIZE)
            .map(|i| {
                0.6 * (2.0 * std::f32::consts::PI * tone_hz * i as f32 / sample_rate as f32).sin()
            })
            .collect();
        let frame = analyzer.process_mono(&samples, sample_rate);
        assert!(
            frame
                .spectrum
                .iter()
                .all(|value| (0.0..=1.0).contains(value))
        );
        let peak_band = frame
            .spectrum
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(index, _)| index)
            .unwrap();
        let ranges = logarithmic_band_ranges(FFT_SIZE, sample_rate, SPECTRUM_BANDS);
        let bin = (tone_hz * FFT_SIZE as f32 / sample_rate as f32).round() as usize;
        let expected_band = ranges
            .iter()
            .position(|&(start, end)| bin >= start && bin < end)
            .expect("bin belongs to a band");
        assert_eq!(peak_band, expected_band);
        // The first frame rises from silence with SPECTRUM_ATTACK, so it is
        // below the raw target but clearly above the noise floor.
        assert!(frame.spectrum[peak_band] > 0.4);
        assert!(
            frame
                .waveform
                .iter()
                .all(|sample| (-1.0..=1.0).contains(sample))
        );
        assert!(frame.waveform.iter().any(|sample| sample.abs() > 0.1));

        // A second frame must stay smoothed between the prior and new target.
        let previous = frame.spectrum;
        let target = [0.0f32; SPECTRUM_BANDS];
        let decayed = smooth_spectrum(&previous, &target);
        for (&value, &prior) in decayed.iter().zip(previous.iter()) {
            assert!(value <= prior);
            if prior > 1e-6 {
                assert!(value < prior);
            }
            assert!(value >= prior * (1.0 - SPECTRUM_RELEASE) - 1e-6);
        }
        let rising = smooth_spectrum(&target, &previous);
        for (&value, &prior) in rising.iter().zip(previous.iter()) {
            assert!(value <= prior + 1e-6);
            assert!(value > 0.0 || prior <= 1e-6);
        }
    }

    #[test]
    fn s16le_pcm_conversion_and_waveform_extraction() {
        let bytes: Vec<u8> = [i16::MAX, i16::MAX, i16::MIN, i16::MIN]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        let mono = pcm_s16le_to_mono_f32(&bytes, 2);
        assert_eq!(mono.len(), 2);
        assert!(mono[0] > 0.49);
        assert!(mono[1] < -0.99);
        assert!(pcm_s16le_to_mono_f32(&[1], 2).is_empty());

        let samples: Vec<f32> = (0..FFT_SIZE).map(|i| (i as f32 * 0.05).sin()).collect();
        let waveform = extract_waveform(&samples);
        assert_eq!(waveform.len(), WAVEFORM_SAMPLES);
        assert!(waveform.iter().any(|value| value.abs() > 0.5));
        let silence = extract_waveform(&[]);
        assert!(silence.iter().all(|value| *value == 0.0));
    }

    #[test]
    fn analysis_exchange_publishes_clamps_and_resets() {
        let exchange = AudioAnalysisExchange::new();
        assert!(!exchange.is_active());
        assert_eq!(exchange.generation(), 0);
        let mut spectrum = [2.0f32; SPECTRUM_BANDS];
        spectrum[0] = f32::NAN;
        spectrum[1] = -5.0;
        let waveform = [3.0f32; WAVEFORM_SAMPLES];
        let generation = exchange.publish(spectrum, waveform);
        assert_eq!(generation, 1);
        assert!(exchange.is_active());
        let frame = exchange.take_if_newer(0).expect("new frame");
        assert_eq!(frame.generation, 1);
        assert_eq!(frame.spectrum[0], 0.0);
        assert_eq!(frame.spectrum[1], 0.0);
        assert_eq!(frame.spectrum[2], 1.0);
        assert!(frame.waveform.iter().all(|sample| *sample == 1.0));
        assert!(exchange.take_if_newer(1).is_none());

        exchange.reset();
        assert!(!exchange.is_active());
        assert_eq!(exchange.generation(), 1);
        assert_eq!(exchange.latest().spectrum, [0.0; SPECTRUM_BANDS]);
        assert!(exchange.take_if_newer(0).is_none());
        assert_eq!(exchange.publish_frame(AnalysisFrame::default()), 2);
        assert!(exchange.take_if_newer(1).is_some());
    }

    fn solid_rgba(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            pixels.extend_from_slice(&color);
        }
        pixels
    }

    #[test]
    fn dominant_colors_extract_primary_and_secondary_accents() {
        // Left half red, right half blue with a small green corner.
        let width = 32u32;
        let height = 16u32;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let color = if x < 16 {
                    [220, 40, 40, 255]
                } else if y < 4 && x > 26 {
                    [40, 200, 60, 255]
                } else {
                    [40, 70, 220, 255]
                };
                pixels.extend_from_slice(&color);
            }
        }
        let colors = extract_dominant_colors(&pixels, width, height).expect("colors");
        for rgb in [colors.dominant, colors.secondary] {
            let luminance = relative_luminance(rgb);
            assert!(
                contrast_ratio_with_white(rgb) >= MIN_BACKDROP_CONTRAST - 0.05,
                "contrast too low for {rgb:?}: luminance {luminance}"
            );
        }
        let (dom_h, dom_s, dom_l) = colors.dominant_hsl();
        let (sec_h, sec_s, sec_l) = colors.secondary_hsl();
        let saturation_bounds = (BACKDROP_MIN_SATURATION - 0.01)..=(BACKDROP_MAX_SATURATION + 0.01);
        let lightness_bounds = (BACKDROP_MIN_LIGHTNESS - 0.01)..=(BACKDROP_MAX_LIGHTNESS + 0.01);
        assert!(saturation_bounds.contains(&dom_s));
        assert!(saturation_bounds.contains(&sec_s));
        assert!(lightness_bounds.contains(&dom_l));
        assert!(lightness_bounds.contains(&sec_l));
        // Dominant is red-ish and secondary is distinct in hue.
        let red_distance = circular_hue_distance(dom_h, 0.0);
        assert!(red_distance < 0.08, "dominant hue {dom_h} not red");
        assert!(circular_hue_distance(dom_h, sec_h) > 0.10);
    }

    #[test]
    fn artwork_colors_handle_light_dark_neutral_and_invalid_inputs() {
        assert!(extract_dominant_colors(&[], 0, 0).is_none());
        assert!(extract_dominant_colors(&[0u8; 4], 2, 2).is_none());
        for color in [
            [255u8, 255, 255, 255],
            [0, 0, 0, 255],
            [255, 230, 0, 255],
            [0, 255, 0, 255],
            [30, 30, 30, 255],
        ] {
            let pixels = solid_rgba(4, 4, color);
            let colors = extract_dominant_colors(&pixels, 4, 4).expect("colors");
            for rgb in [colors.dominant, colors.secondary] {
                assert!(
                    contrast_ratio_with_white(rgb) >= MIN_BACKDROP_CONTRAST - 0.05,
                    "low contrast for source {color:?} -> {rgb:?}"
                );
            }
        }
    }
    #[test]
    fn neutral_artwork_uses_blue_neutral_fallback_not_red() {
        for color in [
            [128u8, 128, 128, 255],
            [255, 255, 255, 255],
            [30, 30, 30, 255],
        ] {
            let pixels = solid_rgba(4, 4, color);
            let colors = extract_dominant_colors(&pixels, 4, 4).expect("colors");
            let (hue, _, _) = colors.dominant_hsl();
            assert!(
                circular_hue_distance(hue, 0.58) < 0.12,
                "neutral {color:?} should use blue fallback, got hue {hue}"
            );
        }
        // Mostly gray with a small muted blue patch should not become red.
        let width = 16u32;
        let height = 16u32;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let color = if x < 1 && y < 1 {
                    [80, 100, 130, 255]
                } else {
                    [128, 128, 128, 255]
                };
                pixels.extend_from_slice(&color);
            }
        }
        let colors = extract_dominant_colors(&pixels, width, height).expect("colors");
        let (hue, _, _) = colors.dominant_hsl();
        assert!(
            circular_hue_distance(hue, 0.0) > 0.15,
            "hue {hue} unexpectedly red"
        );
    }

    #[test]
    fn pcm_conversion_rejects_overflowing_channel_count() {
        assert!(pcm_s16le_to_mono_f32(&[0, 0], (usize::MAX / 2) + 1).is_empty());
    }
}
