use super::*;

#[test]
fn cpu_percent_calculates_delta_accurately() {
    let prev = CpuTimes {
        idle: 100,
        kernel: 200,
        user: 100,
    };
    let curr = CpuTimes {
        idle: 150,
        kernel: 275,
        user: 125,
    };
    // total = 75 + 25 = 100, idle = 50 -> busy = 50%
    assert_eq!(compute_cpu_percent(prev, curr), 50);

    // Zero delta stays at 0%
    assert_eq!(compute_cpu_percent(curr, curr), 0);

    // Full load reaches 100%
    let full = CpuTimes {
        idle: 150,
        kernel: 325,
        user: 175,
    };
    assert_eq!(compute_cpu_percent(curr, full), 100);
}

#[test]
fn service_starts_and_stops_cleanly() {
    let mut svc = TelemetryService::new(false);
    assert!(!svc.is_running());
    assert_eq!(svc.snapshot(), None);

    svc.set_enabled(true);
    assert!(svc.is_running());
    // Wait up to 2s for the worker thread to publish its initial sample.
    let mut received = false;
    for _ in 0..200 {
        if svc.snapshot().is_some() {
            received = true;
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(received, "expected initial telemetry snapshot");

    svc.set_enabled(false);
    assert!(!svc.is_running());
    assert_eq!(svc.snapshot(), None);
}
