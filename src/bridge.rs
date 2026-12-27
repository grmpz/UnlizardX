//! Thread layout:
//!   supervisor - watches for Steam and for newly attached devices
//!   per slot   - input thread: blocking HID read -> virtual pad, nothing else
//!              - lizard thread: keeps lizard mode off, on its own device handle
//!                because each command blocks for 2-3 ms

use crate::protocol::{self, Report};
use hidapi::{HidApi, HidDevice};
use std::ffi::CString;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, RecvTimeoutError, Sender},
    Arc,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
use vigem_client::{Client, TargetId, Xbox360Wired};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};

const SUPERVISOR_INTERVAL: Duration = Duration::from_millis(500);
const DEVICE_SCAN_INTERVAL: Duration = Duration::from_secs(2);
/// A connected controller streams constantly, even when idle.
const SILENCE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BridgeStatus {
    NoDriver,
    Waiting,
    Active(usize),
    Yielded,
}

struct Slot {
    path: CString,
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

fn is_steam_running(sys: &mut System) -> bool {
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing(),
    );
    sys.processes()
        .values()
        .any(|p| p.name().eq_ignore_ascii_case("steam.exe"))
}

pub fn supervise(running: &AtomicBool, status_tx: &Sender<BridgeStatus>) {
    let (Ok(mut sys), Ok(mut api)) = (System::new(), HidApi::new()) else {
        return;
    };
    let mut slots: Vec<Slot> = Vec::new();
    let mut last_scan: Option<Instant> = None;
    let mut last_status = BridgeStatus::Waiting;

    while running.load(Ordering::Relaxed) {
        let status = if is_steam_running(&mut sys) {
            // Only stop talking to the controller. Sending "lizard mode on" here
            // could land after Steam has already configured it.
            stop_all(&mut slots);
            last_scan = None;
            BridgeStatus::Yielded
        } else if slots.is_empty() && Client::connect().is_err() {
            BridgeStatus::NoDriver
        } else {
            slots.retain(|s| !s.thread.is_finished());
            if last_scan.is_none_or(|t| t.elapsed() >= DEVICE_SCAN_INTERVAL) {
                attach_new(&mut api, &mut slots);
                last_scan = Some(Instant::now());
            }
            match slots.iter().filter(|s| s.active.load(Ordering::Relaxed)).count() {
                0 => BridgeStatus::Waiting,
                n => BridgeStatus::Active(n),
            }
        };

        if status != last_status {
            last_status = status;
            let _ = status_tx.send(status);
        }
        thread::sleep(SUPERVISOR_INTERVAL);
    }

    // The controller's own watchdog restores lizard mode once we go quiet.
    stop_all(&mut slots);
}

fn stop_all(slots: &mut Vec<Slot>) {
    for slot in slots.iter() {
        slot.stop.store(true, Ordering::Relaxed);
    }
    for slot in slots.drain(..) {
        let _ = slot.thread.join();
    }
}

fn attach_new(api: &mut HidApi, slots: &mut Vec<Slot>) {
    // Scanning only Valve devices skips slow string queries to everything else.
    if api.reset_devices().is_err() || api.add_devices(protocol::VALVE_VID, 0).is_err() {
        return;
    }
    for info in api.device_list().filter(|d| protocol::is_controller_interface(d)) {
        if slots.iter().any(|s| s.path.as_c_str() == info.path()) {
            continue;
        }
        let (Ok(input), Ok(control)) = (info.open_device(api), info.open_device(api)) else {
            continue; // retried on the next scan
        };
        let stop = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicBool::new(false));
        let (thread_stop, thread_active) = (Arc::clone(&stop), Arc::clone(&active));
        slots.push(Slot {
            path: info.path().to_owned(),
            stop,
            active,
            thread: thread::spawn(move || run_slot(&input, control, &thread_stop, &thread_active)),
        });
    }
}

/// Returns when asked to stop or when the device disappears.
fn run_slot(input: &HidDevice, control: HidDevice, stop: &AtomicBool, active: &AtomicBool) {
    let (connected_tx, connected_rx) = mpsc::channel();
    let lizard = thread::spawn(move || keep_lizard_off(&control, &connected_rx));

    forward_input(input, stop, active, &connected_tx);

    active.store(false, Ordering::Relaxed);
    drop(connected_tx); // ends the lizard thread
    let _ = lizard.join();
}

fn forward_input(
    input: &HidDevice,
    stop: &AtomicBool,
    active: &AtomicBool,
    connected_tx: &Sender<bool>,
) {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }

    // Dropping the pad unplugs it.
    let mut pad: Option<Xbox360Wired<Client>> = None;
    let mut connected = false;
    let mut last_state = Instant::now();
    let mut next_plug_attempt = Instant::now();
    let mut buf = [0u8; 64];

    while !stop.load(Ordering::Relaxed) {
        // Wakes as soon as a report arrives; the timeout only bounds shutdown.
        let Ok(len) = input.read_timeout(&mut buf, 100) else {
            return;
        };

        match protocol::parse_report(&buf[..len]) {
            Report::State(gamepad) => {
                last_state = Instant::now();
                if !connected {
                    connected = true;
                    let _ = connected_tx.send(true);
                }
                if pad.is_none() && Instant::now() >= next_plug_attempt {
                    pad = plug_in_pad();
                    active.store(pad.is_some(), Ordering::Relaxed);
                    next_plug_attempt = Instant::now() + Duration::from_secs(2);
                }
                if pad.as_mut().is_some_and(|p| p.update(&gamepad).is_err()) {
                    pad = None;
                    active.store(false, Ordering::Relaxed);
                }
                continue;
            }
            Report::Other if last_state.elapsed() < SILENCE_TIMEOUT => continue,
            Report::Other | Report::Disconnected => {}
        }

        if connected {
            connected = false;
            let _ = connected_tx.send(false);
            pad = None;
            active.store(false, Ordering::Relaxed);
        }
    }
}

fn plug_in_pad() -> Option<Xbox360Wired<Client>> {
    let mut pad = Xbox360Wired::new(Client::connect().ok()?, TargetId::XBOX360_WIRED);
    pad.plugin().ok()?;
    pad.wait_ready().ok()?;
    Some(pad)
}

/// Repeats the lizard-off command while the controller is connected: rapidly just
/// after it connects, since it may still be booting, then often enough to stay
/// ahead of its watchdog (SDL uses 3 s).
fn keep_lizard_off(control: &HidDevice, connected_rx: &Receiver<bool>) {
    const SETTLE_TIME: Duration = Duration::from_secs(2);
    const FAST: Duration = Duration::from_millis(100);
    const STEADY: Duration = Duration::from_secs(2);

    let mut connected_at: Option<Instant> = None;
    loop {
        let message = match connected_at {
            None => connected_rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(since) => {
                let sent = protocol::disable_lizard_mode(control).is_ok();
                let settled = sent && since.elapsed() >= SETTLE_TIME;
                connected_rx.recv_timeout(if settled { STEADY } else { FAST })
            }
        };
        match message {
            Ok(connected) => connected_at = connected.then(Instant::now),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
