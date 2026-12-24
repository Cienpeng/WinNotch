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

/// Parses `(luid, engtype)` from a Windows PDH GPU Engine instance name such as
/// `pid_1234_luid_0x00000000_0x00012345_phys_0_eng_0_engtype_3D`.
///
/// Matching is ASCII case-insensitive for both `luid_` and `engtype_` tokens.
pub(crate) fn parse_gpu_engine_instance(name: &str) -> Option<(AdapterLuid, String)> {
    let lower = name.to_ascii_lowercase();

    let luid_start = lower.find("luid_0x")? + "luid_0x".len();
    let rest = lower.get(luid_start..)?;
    let (high_hex, after_high) = rest.split_once('_')?;
    let low_rest = after_high.strip_prefix("0x")?;
    let low_hex = low_rest.split('_').next()?;

    let high_bits = u32::from_str_radix(high_hex, 16).ok()?;
    let low = u32::from_str_radix(low_hex, 16).ok()?;

    let engtype_start = lower.find("engtype_")? + "engtype_".len();
    let engtype = lower.get(engtype_start..)?.trim();
    if engtype.is_empty() {
        return None;
    }

    Some((AdapterLuid::new(high_bits as i32, low), engtype.to_owned()))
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
pub(crate) fn aggregate_gpu_utilization<'a>(
    physical_luids: &HashSet<AdapterLuid>,
    samples: impl IntoIterator<Item = (&'a str, f64)>,
) -> Option<u8> {
    if physical_luids.is_empty() {
        return None;
    }

    let mut by_engine: HashMap<(AdapterLuid, String), f64> = HashMap::new();
    for (instance_name, value) in samples {
        if !value.is_finite() || value < 0.0 {
            continue;
        }
        let Some((luid, engtype)) = parse_gpu_engine_instance(instance_name) else {
            continue;
        };
        if !physical_luids.contains(&luid) {
            continue;
        }
        *by_engine.entry((luid, engtype)).or_insert(0.0) += value;
    }

    let mut by_adapter: HashMap<AdapterLuid, f64> = HashMap::new();
    for ((luid, _engtype), total) in by_engine {
        let entry = by_adapter.entry(luid).or_insert(0.0);
        if total > *entry {
            *entry = total;
        }
    }

    let peak = by_adapter.values().copied().fold(0.0_f64, f64::max);
    Some(peak.round().clamp(0.0, 100.0) as u8)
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

    use super::{AdapterLuid, aggregate_gpu_utilization};

    const ERROR_SUCCESS: u32 = 0;
    const PDH_NO_DATA: u32 = 0x8000_07D5;
    const MAX_ARRAY_RETRIES: usize = 4;
    const MAX_BUFFER_BYTES: u32 = 16 * 1024 * 1024;

    /// Native DXGI + PDH GPU utilization sampler that never wakes sleeping dGPUs.
    pub(crate) struct GpuSampler {
        physical_luids: HashSet<AdapterLuid>,
        query: Option<PDH_HQUERY>,
        counter: PDH_HCOUNTER,
        buffer: Vec<u64>,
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
                sample_error_logged: false,
            }
        }

        fn disabled() -> Self {
            Self {
                physical_luids: HashSet::new(),
                query: None,
                counter: PDH_HCOUNTER(std::ptr::null_mut()),
                buffer: Vec::new(),
                sample_error_logged: false,
            }
        }

        /// Returns `Some(0)` once initialized and warmed up, or `None` when unsupported.
        pub(crate) fn initial_percent(&self) -> Option<u8> {
            self.query.is_some().then_some(0)
        }

        /// Collects the latest GPU utilization peak across all physical adapters.
        pub(crate) fn sample(&mut self) -> Option<u8> {
            let query = self.query?;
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
                return Some(0);
            }

            let needed_bytes =
                (item_count as usize).saturating_mul(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
            if needed_bytes > self.buffer.len().saturating_mul(size_of::<u64>()) {
                return None;
            }

            let items_ptr = self.buffer.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            // SAFETY: `PdhGetFormattedCounterArrayW` returned `ERROR_SUCCESS` and wrote `item_count`
            // initialized items into `self.buffer` which stays alive for this slice borrow.
            let items = unsafe { std::slice::from_raw_parts(items_ptr, item_count as usize) };

            let mut parsed_samples = Vec::with_capacity(items.len());
            for item in items {
                let cstatus = item.FmtValue.CStatus;
                if cstatus != PDH_CSTATUS_VALID_DATA && cstatus != PDH_CSTATUS_NEW_DATA {
                    continue;
                }
                if item.szName.is_null() {
                    continue;
                }
                // SAFETY: `szName` is guaranteed non-null and null-terminated inside `self.buffer`.
                let Ok(name) = (unsafe { item.szName.to_string() }) else {
                    continue;
                };
                // SAFETY: We requested `PDH_FMT_DOUBLE` and verified `CStatus` is valid/new data.
                let value = unsafe { item.FmtValue.Anonymous.doubleValue };
                parsed_samples.push((name, value));
            }

            aggregate_gpu_utilization(
                &self.physical_luids,
                parsed_samples
                    .iter()
                    .map(|(name, val)| (name.as_str(), *val)),
            )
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
