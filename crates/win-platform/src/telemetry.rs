use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tokio::sync::watch;

/// Lightweight polling interval (2.5s) keeping telemetry CPU overhead negligible.
pub const TELEMETRY_POLL_INTERVAL: Duration = Duration::from_millis(2500);

/// Pure system telemetry snapshot produced by native Win32 counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TelemetrySnapshot {
    pub cpu_percent: u8,
    pub mem_percent: u8,
    pub gpu_percent: Option<u8>,
    pub idle_secs: u64,
}

/// Async receiver for latest [`TelemetrySnapshot`] updates (`None` while polling is stopped).
#[derive(Clone)]
pub struct TelemetryReceiver(watch::Receiver<Option<TelemetrySnapshot>>);

impl TelemetryReceiver {
    /// Returns the most recently sampled snapshot, if polling is active.
    pub fn current(&self) -> Option<TelemetrySnapshot> {
        *self.0.borrow()
    }

    /// Waits until a new snapshot (or stop notification) is published.
    pub async fn changed(&mut self) -> bool {
        self.0.changed().await.is_ok()
    }
}

struct WorkerState {
    stop_flag: Arc<(Mutex<bool>, Condvar)>,
    join_handle: Option<JoinHandle<()>>,
}

/// Dynamically startable/stoppable background system telemetry sampler.
///
/// When disabled (or dropped), the polling thread exits immediately and is joined,
/// ensuring zero background CPU wakeups.
pub struct TelemetryService {
    tx: watch::Sender<Option<TelemetrySnapshot>>,
    worker: Option<WorkerState>,
    interval: Duration,
}

impl Default for TelemetryService {
    fn default() -> Self {
        Self::new(false)
    }
}

impl TelemetryService {
    /// Creates a new service, optionally starting the background polling thread immediately.
    pub fn new(initially_enabled: bool) -> Self {
        Self::with_interval(initially_enabled, TELEMETRY_POLL_INTERVAL)
    }

    /// Creates a new service using a custom sampling interval.
    pub fn with_interval(initially_enabled: bool, interval: Duration) -> Self {
        let (tx, _) = watch::channel(None);
        let mut service = Self {
            tx,
            worker: None,
            interval: interval.max(Duration::from_millis(200)),
        };
        if initially_enabled {
            service.set_enabled(true);
        }
        service
    }

    /// Subscribes to telemetry updates over a shared `watch` channel.
    pub fn subscribe(&self) -> TelemetryReceiver {
        TelemetryReceiver(self.tx.subscribe())
    }

    /// Returns the current snapshot without blocking.
    pub fn snapshot(&self) -> Option<TelemetrySnapshot> {
        *self.tx.borrow()
    }

    /// Returns `true` when the background sampling thread is currently running.
    pub fn is_running(&self) -> bool {
        self.worker.is_some()
    }

    /// Starts or genuinely stops the background sampling thread.
    pub fn set_enabled(&mut self, enabled: bool) {
        if enabled {
            if self.worker.is_some() {
                return;
            }
            let stop_flag = Arc::new((Mutex::new(false), Condvar::new()));
            let stop_clone = Arc::clone(&stop_flag);
            let tx = self.tx.clone();
            let interval = self.interval;
            let spawned = thread::Builder::new()
                .name("winnotch-telemetry".to_owned())
                .spawn(move || run_polling_loop(stop_clone, tx, interval));
            match spawned {
                Ok(handle) => {
                    self.worker = Some(WorkerState {
                        stop_flag,
                        join_handle: Some(handle),
                    });
                }
                Err(err) => {
                    tracing::warn!(?err, "[telemetry] failed to spawn sampling thread");
                }
            }
        } else {
            self.stop_worker();
            self.tx.send_if_modified(|slot| {
                if slot.is_some() {
                    *slot = None;
                    true
                } else {
                    false
                }
            });
        }
    }

    fn stop_worker(&mut self) {
        let Some(mut worker) = self.worker.take() else {
            return;
        };
        let (lock, cvar) = &*worker.stop_flag;
        if let Ok(mut stop) = lock.lock() {
            *stop = true;
            cvar.notify_all();
        }
        if let Some(handle) = worker.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for TelemetryService {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct CpuTimes {
    idle: u64,
    kernel: u64,
    user: u64,
}

/// Computes CPU utilization percentage from two cumulative `GetSystemTimes` readings.
///
/// On Windows, `kernel` includes `idle`.
fn compute_cpu_percent(prev: CpuTimes, curr: CpuTimes) -> u8 {
    let idle_delta = curr.idle.saturating_sub(prev.idle);
    let kernel_delta = curr.kernel.saturating_sub(prev.kernel);
    let user_delta = curr.user.saturating_sub(prev.user);
    let total_delta = kernel_delta.saturating_add(user_delta);
    if total_delta == 0 {
        return 0;
    }
    let busy_delta = total_delta.saturating_sub(idle_delta);
    let num = (busy_delta as u128)
        .saturating_mul(100)
        .saturating_add((total_delta / 2) as u128);
    (num / total_delta as u128).min(100) as u8
}

fn run_polling_loop(
    stop_flag: Arc<(Mutex<bool>, Condvar)>,
    tx: watch::Sender<Option<TelemetrySnapshot>>,
    interval: Duration,
) {
    let mut prev_cpu = read_cpu_times();
    let mut gpu_sampler = crate::gpu_telemetry::GpuSampler::new();
    let initial = TelemetrySnapshot {
        cpu_percent: 0,
        mem_percent: read_memory_percent(),
        gpu_percent: gpu_sampler.initial_percent(),
        idle_secs: read_idle_secs(),
    };
    tx.send_replace(Some(initial));

    let (lock, cvar) = &*stop_flag;
    loop {
        let should_stop = match lock.lock() {
            Ok(guard) => {
                if *guard {
                    true
                } else {
                    match cvar.wait_timeout(guard, interval) {
                        Ok((guard, _)) => *guard,
                        Err(_) => true,
                    }
                }
            }
            Err(_) => true,
        };
        if should_stop {
            break;
        }

        let curr_cpu = read_cpu_times();
        let cpu_percent = match (prev_cpu, curr_cpu) {
            (Some(prev), Some(curr)) => compute_cpu_percent(prev, curr),
            _ => 0,
        };
        prev_cpu = curr_cpu;

        let snapshot = TelemetrySnapshot {
            cpu_percent,
            mem_percent: read_memory_percent(),
            gpu_percent: gpu_sampler.sample(),
            idle_secs: read_idle_secs(),
        };
        tx.send_if_modified(|slot| {
            if *slot == Some(snapshot) {
                false
            } else {
                *slot = Some(snapshot);
                true
            }
        });
    }
}

#[cfg(target_os = "windows")]
fn filetime_to_u64(ft: windows::Win32::Foundation::FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

#[cfg(target_os = "windows")]
fn read_cpu_times() -> Option<CpuTimes> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;

    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: Valid stack-allocated output pointers for GetSystemTimes.
    let ok = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) };
    ok.ok().map(|()| CpuTimes {
        idle: filetime_to_u64(idle),
        kernel: filetime_to_u64(kernel),
        user: filetime_to_u64(user),
    })
}

#[cfg(target_os = "windows")]
fn read_memory_percent() -> u8 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `dwLength` is initialized to the exact struct size as required by Win32.
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_ok() {
        status.dwMemoryLoad.min(100) as u8
    } else {
        0
    }
}

#[cfg(target_os = "windows")]
fn read_idle_secs() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `cbSize` is initialized to the exact struct size as required by Win32.
    let ok = unsafe { GetLastInputInfo(&mut info) };
    if ok.as_bool() {
        // SAFETY: `GetTickCount` has no preconditions and returns uptime in ms (wrapping every 49.7d).
        let now_ms = unsafe { GetTickCount() };
        (now_ms.wrapping_sub(info.dwTime) / 1000) as u64
    } else {
        0
    }
}

#[cfg(not(target_os = "windows"))]
fn read_cpu_times() -> Option<CpuTimes> {
    None
}

#[cfg(not(target_os = "windows"))]
fn read_memory_percent() -> u8 {
    0
}

#[cfg(not(target_os = "windows"))]
fn read_idle_secs() -> u64 {
    0
}

#[cfg(test)]
#[path = "../../../tests/win_platform/telemetry_tests.rs"]
mod tests;
