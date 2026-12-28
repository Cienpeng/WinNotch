use std::collections::{HashMap, HashSet};

/// Identifies a physical GPU adapter matching DXGI `LUID` and PDH instance strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct AdapterLuid {
    pub(crate) high: i32,
    pub(crate) low: u32,
}

impl AdapterLuid {
    pub(crate) const fn new(high: i32, low: u32) -> Self {
        Self { high, low }
    }
}

/// Inline-allocated ASCII-lowercased GPU engine type key (avoids heap allocations in PDH hot loops).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum EngineTypeKey {
    Inline { buf: [u8; 48], len: u8 },
    Heap(String),
}

impl EngineTypeKey {
    fn from_utf16_trimmed(units: &[u16]) -> Option<Self> {
        let start = units
            .iter()
            .position(|&u| !matches!(u, 0x09..=0x0D | 0x20))?;
        let end = units
            .iter()
            .rposition(|&u| !matches!(u, 0x09..=0x0D | 0x20))
            .map_or(start, |i| i + 1);
        let trimmed = &units[start..end];
        if trimmed.is_empty() {
            return None;
        }
        if trimmed.len() <= 48 && trimmed.iter().all(|&u| u <= 0x7F) {
            let mut buf = [0_u8; 48];
            for (dst, &u) in buf.iter_mut().zip(trimmed.iter()) {
                *dst = (u as u8).to_ascii_lowercase();
            }
            return Some(Self::Inline {
                buf,
                len: trimmed.len() as u8,
            });
        }
        let mut s = String::from_utf16_lossy(trimmed);
        s.make_ascii_lowercase();
        Some(Self::Heap(s))
    }

    fn from_str_trimmed(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if trimmed.len() <= 48 && trimmed.is_ascii() {
            let mut buf = [0_u8; 48];
            for (dst, b) in buf.iter_mut().zip(trimmed.bytes()) {
                *dst = b.to_ascii_lowercase();
            }
            return Some(Self::Inline {
                buf,
                len: trimmed.len() as u8,
            });
        }
        Some(Self::Heap(trimmed.to_ascii_lowercase()))
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::Inline { buf, len } => {
                // SAFETY: `buf[..len]` is verified ASCII in constructors.
                unsafe { core::str::from_utf8_unchecked(&buf[..usize::from(*len)]) }
            }
            Self::Heap(s) => s.as_str(),
        }
    }
}

/// Reusable scratch maps eliminating per-tick `HashMap` allocations during PDH polling.
#[derive(Default)]
pub(crate) struct GpuAggregationScratch {
    by_engine: HashMap<(AdapterLuid, EngineTypeKey), f64>,
    by_adapter: HashMap<AdapterLuid, f64>,
}

impl GpuAggregationScratch {
    pub(crate) fn reset(&mut self) {
        self.by_engine.clear();
        self.by_adapter.clear();
    }

    pub(crate) fn record(&mut self, luid: AdapterLuid, engtype: EngineTypeKey, value: f64) {
        *self.by_engine.entry((luid, engtype)).or_insert(0.0) += value;
    }

    pub(crate) fn finish_peak(&mut self) -> u8 {
        self.by_adapter.clear();
        for ((luid, _), &total) in &self.by_engine {
            let entry = self.by_adapter.entry(*luid).or_insert(0.0);
            if total > *entry {
                *entry = total;
            }
        }
        let peak = self.by_adapter.values().copied().fold(0.0_f64, f64::max);
        peak.round().clamp(0.0, 100.0) as u8
    }
}

fn find_ascii_ci_u16(haystack: &[u16], needle_lower_ascii: &[u8]) -> Option<usize> {
    if needle_lower_ascii.is_empty() || haystack.len() < needle_lower_ascii.len() {
        return None;
    }
    haystack
        .windows(needle_lower_ascii.len())
        .position(|window| {
            window
                .iter()
                .zip(needle_lower_ascii.iter())
                .all(|(&u, &b)| u <= 0x7F && (u as u8).to_ascii_lowercase() == b)
        })
}

fn parse_hex_u32_u16(units: &[u16]) -> Option<u32> {
    if units.is_empty() || units.len() > 8 {
        return None;
    }
    let mut acc: u32 = 0;
    for &u in units {
        let digit = match u {
            0x30..=0x39 => (u - 0x30) as u32,
            0x41..=0x46 => (u - 0x41 + 10) as u32,
            0x61..=0x66 => (u - 0x61 + 10) as u32,
            _ => return None,
        };
        acc = (acc << 4) | digit;
    }
    Some(acc)
}

/// Zero-allocation parser for a UTF-16 Windows PDH GPU Engine instance name such as
/// `pid_1234_luid_0x00000000_0x00012345_phys_0_eng_0_engtype_3D`.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn parse_gpu_engine_instance_utf16(
    units: &[u16],
) -> Option<(AdapterLuid, EngineTypeKey)> {
    const LUID_PREFIX: &[u8] = b"luid_0x";
    const ENGTYPE_PREFIX: &[u8] = b"engtype_";

    let luid_start = find_ascii_ci_u16(units, LUID_PREFIX)? + LUID_PREFIX.len();
    let rest = units.get(luid_start..)?;
    let underscore_pos = rest.iter().position(|&u| u == u16::from(b'_'))?;
    let high_hex = &rest[..underscore_pos];
    let after_high = rest.get(underscore_pos + 1..)?;
    if after_high.len() < 2
        || after_high[0] != u16::from(b'0')
        || (after_high[1] != u16::from(b'x') && after_high[1] != u16::from(b'X'))
    {
        return None;
    }
    let low_rest = &after_high[2..];
    let low_end = low_rest
        .iter()
        .position(|&u| u == u16::from(b'_'))
        .unwrap_or(low_rest.len());
    let low_hex = &low_rest[..low_end];

    let high_bits = parse_hex_u32_u16(high_hex)?;
    let low = parse_hex_u32_u16(low_hex)?;

    let engtype_start = find_ascii_ci_u16(units, ENGTYPE_PREFIX)? + ENGTYPE_PREFIX.len();
    let engtype = EngineTypeKey::from_utf16_trimmed(units.get(engtype_start..)?)?;

    Some((AdapterLuid::new(high_bits as i32, low), engtype))
}

fn find_ascii_ci_bytes(haystack: &[u8], needle_lower_ascii: &[u8]) -> Option<usize> {
    if needle_lower_ascii.is_empty() || haystack.len() < needle_lower_ascii.len() {
        return None;
    }
    haystack
        .windows(needle_lower_ascii.len())
        .position(|window| {
            window
                .iter()
                .zip(needle_lower_ascii.iter())
                .all(|(&a, &b)| a.to_ascii_lowercase() == b)
        })
}

fn parse_gpu_engine_instance_key(name: &str) -> Option<(AdapterLuid, EngineTypeKey)> {
    const LUID_PREFIX: &[u8] = b"luid_0x";
    const ENGTYPE_PREFIX: &[u8] = b"engtype_";
    let bytes = name.as_bytes();

    let luid_start = find_ascii_ci_bytes(bytes, LUID_PREFIX)? + LUID_PREFIX.len();
    let rest = name.get(luid_start..)?;
    let (high_hex, after_high) = rest.split_once('_')?;
    let low_rest = after_high
        .strip_prefix("0x")
        .or_else(|| after_high.strip_prefix("0X"))?;
    let low_hex = low_rest.split('_').next()?;

    let high_bits = u32::from_str_radix(high_hex, 16).ok()?;
    let low = u32::from_str_radix(low_hex, 16).ok()?;

    let engtype_start = find_ascii_ci_bytes(bytes, ENGTYPE_PREFIX)? + ENGTYPE_PREFIX.len();
    let engtype = EngineTypeKey::from_str_trimmed(name.get(engtype_start..)?)?;

    Some((AdapterLuid::new(high_bits as i32, low), engtype))
}

/// Parses `(luid, engtype)` from a Windows PDH GPU Engine instance name such as
/// `pid_1234_luid_0x00000000_0x00012345_phys_0_eng_0_engtype_3D`.
///
/// Matching is ASCII case-insensitive for both `luid_` and `engtype_` tokens.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn parse_gpu_engine_instance(name: &str) -> Option<(AdapterLuid, String)> {
    let (luid, key) = parse_gpu_engine_instance_key(name)?;
    Some((luid, key.as_str().to_owned()))
}

/// Aggregates PDH `\GPU Engine(*)\Utilization Percentage` samples to match Task Manager:
///
/// 1. Discard non-finite/negative values and software/unknown LUIDs.
/// 2. Sum utilization across processes per `(luid, engtype)`.
/// 3. Take the maximum across engine types for each physical adapter.
/// 4. Take the maximum across all physical adapters and clamp to `0..=100`.
///
/// Returns `None` when no physical adapters exist; returns `Some(0)` when physical adapters
/// exist but have no active engine instances at the sampling instant.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn aggregate_gpu_utilization<'a>(
    physical_luids: &HashSet<AdapterLuid>,
    samples: impl IntoIterator<Item = (&'a str, f64)>,
) -> Option<u8> {
    if physical_luids.is_empty() {
        return None;
    }

    let mut scratch = GpuAggregationScratch::default();
    for (instance_name, value) in samples {
        if !value.is_finite() || value < 0.0 {
            continue;
        }
        let Some((luid, engtype)) = parse_gpu_engine_instance_key(instance_name) else {
            continue;
        };
        if !physical_luids.contains(&luid) {
            continue;
        }
        scratch.record(luid, engtype, value);
    }
    Some(scratch.finish_peak())
}

#[cfg(target_os = "windows")]
mod platform {
    use std::collections::HashSet;
    use std::mem::size_of;

    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
    };
    use windows::Win32::System::Performance::{
        PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
        PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
        PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    };
    use windows::core::w;

    use super::{AdapterLuid, GpuAggregationScratch, parse_gpu_engine_instance_utf16};

    const ERROR_SUCCESS: u32 = 0;
    const PDH_NO_DATA: u32 = 0x8000_07D5;
    const MAX_ARRAY_RETRIES: usize = 4;
    const MAX_BUFFER_BYTES: u32 = 16 * 1024 * 1024;
    /// Shrink `buffer` back down when it exceeds 64 KiB and less than 25% is actually used.
    const SHRINK_THRESHOLD_WORDS: usize = 8 * 1024;
    const MIN_SHRUNK_WORDS: usize = 2 * 1024;

    /// Native DXGI + PDH GPU utilization sampler that never wakes sleeping dGPUs.
    pub(crate) struct GpuSampler {
        physical_luids: HashSet<AdapterLuid>,
        query: Option<PDH_HQUERY>,
        counter: PDH_HCOUNTER,
        buffer: Vec<u64>,
        scratch: GpuAggregationScratch,
        sample_error_logged: bool,
    }

    impl GpuSampler {
        /// Initializes DXGI adapter discovery and warms up the PDH English counter query.
        ///
        /// Gracefully degrades to a no-op sampler returning `None` if hardware/counters are unavailable.
        pub(crate) fn new() -> Self {
            let physical_luids = enumerate_physical_adapter_luids();
            if physical_luids.is_empty() {
                tracing::debug!("[telemetry] no physical DXGI GPU adapters detected");
                return Self::disabled();
            }

            let mut query = PDH_HQUERY::default();
            // SAFETY: Valid stack pointer for output PDH query handle; local machine data source (`None`).
            let status = unsafe { PdhOpenQueryW(None, 0, &mut query) };
            if status != ERROR_SUCCESS {
                tracing::warn!(
                    status,
                    "[telemetry] PdhOpenQueryW failed; disabling GPU sampler"
                );
                return Self::disabled();
            }

            let mut counter = PDH_HCOUNTER::default();
            // SAFETY: `query` is a valid open handle, path is a static null-terminated wide literal,
            // and `counter` points to valid stack storage.
            let status = unsafe {
                PdhAddEnglishCounterW(
                    query,
                    w!(r"\GPU Engine(*)\Utilization Percentage"),
                    0,
                    &mut counter,
                )
            };
            if status != ERROR_SUCCESS {
                tracing::warn!(
                    status,
                    "[telemetry] PdhAddEnglishCounterW failed; disabling GPU sampler"
                );
                // SAFETY: `query` was opened successfully above and is closed exactly once.
                unsafe {
                    let _ = PdhCloseQuery(query);
                }
                return Self::disabled();
            }

            // Warm up baseline timestamps so the next polling tick produces valid deltas.
            // SAFETY: `query` is valid and has one registered counter.
            let _ = unsafe { PdhCollectQueryData(query) };

            Self {
                physical_luids,
                query: Some(query),
                counter,
                buffer: Vec::new(),
                scratch: GpuAggregationScratch::default(),
                sample_error_logged: false,
            }
        }

        fn disabled() -> Self {
            Self {
                physical_luids: HashSet::new(),
                query: None,
                counter: PDH_HCOUNTER(std::ptr::null_mut()),
                buffer: Vec::new(),
                scratch: GpuAggregationScratch::default(),
                sample_error_logged: false,
            }
        }

        /// Returns `Some(0)` once initialized and warmed up, or `None` when unsupported.
        pub(crate) fn initial_percent(&self) -> Option<u8> {
            self.query.is_some().then_some(0)
        }

        /// Collects the latest GPU utilization peak across all physical adapters without steady-state heap allocations.
        pub(crate) fn sample(&mut self) -> Option<u8> {
            let query = self.query?;
            if self.physical_luids.is_empty() {
                return None;
            }
            // SAFETY: `query` is valid and owned exclusively by `self`.
            let collect_status = unsafe { PdhCollectQueryData(query) };
            if collect_status != ERROR_SUCCESS {
                if collect_status == PDH_NO_DATA {
                    return Some(0);
                }
                self.log_sample_failure("PdhCollectQueryData", collect_status);
                return None;
            }

            let mut item_count: u32 = 0;
            let mut status = PDH_MORE_DATA;
            for _ in 0..MAX_ARRAY_RETRIES {
                let mut buffer_bytes = (self.buffer.len() * size_of::<u64>()) as u32;
                let ptr = if self.buffer.is_empty() {
                    None
                } else {
                    Some(
                        self.buffer
                            .as_mut_ptr()
                            .cast::<PDH_FMT_COUNTERVALUE_ITEM_W>(),
                    )
                };
                // SAFETY: `self.counter` belongs to the live `self.query`, and `ptr` (when `Some`)
                // points to `buffer_bytes` writable bytes with 8-byte alignment covering `PDH_FMT_COUNTERVALUE_ITEM_W`.
                status = unsafe {
                    PdhGetFormattedCounterArrayW(
                        self.counter,
                        PDH_FMT_DOUBLE,
                        &mut buffer_bytes,
                        &mut item_count,
                        ptr,
                    )
                };
                if status == PDH_MORE_DATA {
                    if buffer_bytes == 0 || buffer_bytes > MAX_BUFFER_BYTES {
                        self.log_sample_failure("buffer_limit", buffer_bytes);
                        return None;
                    }
                    let words = (buffer_bytes as usize).div_ceil(size_of::<u64>());
                    if self.buffer.len() < words {
                        self.buffer.resize(words, 0);
                    }
                    continue;
                }
                break;
            }

            if status == PDH_NO_DATA {
                return Some(0);
            }
            if status != ERROR_SUCCESS {
                self.log_sample_failure("PdhGetFormattedCounterArrayW", status);
                return None;
            }
            if item_count == 0 {
                self.maybe_shrink_buffer(0);
                return Some(0);
            }

            let buf_byte_len = self.buffer.len().saturating_mul(size_of::<u64>());
            let needed_bytes =
                (item_count as usize).saturating_mul(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
            if needed_bytes > buf_byte_len {
                return None;
            }

            let buf_start = self.buffer.as_ptr() as usize;
            let buf_end = buf_start.saturating_add(buf_byte_len);
            let mut actual_used_bytes = needed_bytes;

            self.scratch.reset();
            let items_ptr = self.buffer.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            // SAFETY: `PdhGetFormattedCounterArrayW` returned `ERROR_SUCCESS` and wrote `item_count`
            // initialized items into `self.buffer` which stays alive for this slice borrow.
            let items = unsafe { std::slice::from_raw_parts(items_ptr, item_count as usize) };

            for item in items {
                if item.szName.is_null() {
                    continue;
                }
                // SAFETY: `szName` is guaranteed non-null and null-terminated inside `self.buffer`.
                let units = unsafe { item.szName.as_wide() };
                let name_addr = item.szName.0 as usize;
                if name_addr >= buf_start && name_addr < buf_end {
                    let end_offset = (name_addr - buf_start)
                        .saturating_add((units.len() + 1).saturating_mul(size_of::<u16>()));
                    actual_used_bytes = actual_used_bytes.max(end_offset);
                }

                let cstatus = item.FmtValue.CStatus;
                if cstatus != PDH_CSTATUS_VALID_DATA && cstatus != PDH_CSTATUS_NEW_DATA {
                    continue;
                }
                // SAFETY: We requested `PDH_FMT_DOUBLE` and verified `CStatus` is valid/new data.
                let value = unsafe { item.FmtValue.Anonymous.doubleValue };
                if !value.is_finite() || value < 0.0 {
                    continue;
                }
                let Some((luid, engtype)) = parse_gpu_engine_instance_utf16(units) else {
                    continue;
                };
                if !self.physical_luids.contains(&luid) {
                    continue;
                }
                self.scratch.record(luid, engtype, value);
            }

            let peak = self.scratch.finish_peak();
            self.maybe_shrink_buffer(actual_used_bytes);
            Some(peak)
        }

        fn maybe_shrink_buffer(&mut self, actual_used_bytes: usize) {
            if self.buffer.len() <= SHRINK_THRESHOLD_WORDS {
                return;
            }
            let used_words = actual_used_bytes.div_ceil(size_of::<u64>());
            if used_words.saturating_mul(4) < self.buffer.len() {
                let target_words = used_words.saturating_mul(2).max(MIN_SHRUNK_WORDS);
                self.buffer.truncate(target_words);
                self.buffer.shrink_to_fit();
            }
        }

        fn log_sample_failure(&mut self, stage: &'static str, status: u32) {
            if !self.sample_error_logged {
                self.sample_error_logged = true;
                tracing::debug!(stage, status, "[telemetry] GPU PDH sampling degraded");
            }
        }
    }

    impl Drop for GpuSampler {
        fn drop(&mut self) {
            if let Some(query) = self.query.take() {
                // SAFETY: `query` is valid and closed exactly once on drop.
                unsafe {
                    let _ = PdhCloseQuery(query);
                }
            }
        }
    }

    fn enumerate_physical_adapter_luids() -> HashSet<AdapterLuid> {
        let mut luids = HashSet::new();
        // SAFETY: `CreateDXGIFactory1` has no preconditions and returns an owned COM pointer.
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
            return luids;
        };

        let mut index = 0u32;
        loop {
            // SAFETY: Standard DXGI adapter enumeration loop terminated when `EnumAdapters1` returns `Err`.
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
                break;
            };
            index = index.saturating_add(1);
            // SAFETY: `adapter` is a valid COM interface returned by `EnumAdapters1`.
            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            luids.insert(AdapterLuid::new(
                desc.AdapterLuid.HighPart,
                desc.AdapterLuid.LowPart,
            ));
        }

        luids
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    pub(crate) struct GpuSampler;

    impl GpuSampler {
        pub(crate) fn new() -> Self {
            Self
        }

        pub(crate) fn initial_percent(&self) -> Option<u8> {
            None
        }

        pub(crate) fn sample(&mut self) -> Option<u8> {
            None
        }
    }
}

pub(crate) use platform::GpuSampler;

#[cfg(test)]
#[path = "../../../tests/win_platform/gpu_telemetry_tests.rs"]
mod tests;
