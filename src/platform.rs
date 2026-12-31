use crate::{
    hud, logbook,
    metrics::{Probe, Reading},
    sensors::{Hardware, Sensors},
};
use pengvin_mod::{
    Host, NativeMod,
    actions::{ActionId, KeyChord},
    config::ConfigId,
    input::{MOD_CTRL, VK_F8, VK_F9},
    overlay::Overlay,
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Shared {
    reading: Mutex<Reading>,
    hardware: Mutex<Hardware>,
    logging: Mutex<bool>,
    log_failed: AtomicBool,
    stop: AtomicBool,
}
impl Shared {
    fn work(&self, dir: PathBuf) {
        let mut sensors = Sensors::discover();
        let mut last = Instant::now();
        while !self.stop.load(Relaxed) {
            let sample = sensors.sample();
            if let Ok(mut h) = self.hardware.lock() {
                *h = sample;
            }
            if last.elapsed() >= Duration::from_secs(5) {
                last = Instant::now();
                let r = self.reading.lock().map(|v| *v).unwrap_or_default();
                if let Ok(on) = self.logging.lock() {
                    self.log_failed
                        .store(logbook::append(&dir, r, *on).is_err(), Relaxed);
                }
            }
            thread::park_timeout(Duration::from_millis(500));
        }
    }
}
pub struct Pulse {
    probe: Mutex<Probe>,
    state: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
    visible: AtomicBool,
    debug: AtomicBool,
    corner: AtomicU32,
    logging: AtomicBool,
}
impl Pulse {
    fn set_logging(&self, value: bool) {
        if let Ok(mut on) = self.state.logging.lock() {
            *on = value;
            self.logging.store(value, Relaxed);
            self.state.log_failed.store(false, Relaxed);
        }
    }
    fn stop(&self) {
        self.state.stop.store(true, Relaxed);
        if let Ok(mut slot) = self.worker.lock()
            && let Some(t) = slot.take()
        {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}
impl Drop for Pulse {
    fn drop(&mut self) {
        self.stop();
    }
}
impl NativeMod for Pulse {
    const HAS_OVERLAY: bool = true;
    fn init(_: Host) -> Result<Self, String> {
        Ok(Self {
            probe: Mutex::default(),
            state: Arc::default(),
            worker: Mutex::default(),
            visible: AtomicBool::new(true),
            debug: AtomicBool::new(false),
            corner: AtomicU32::new(0),
            logging: AtomicBool::new(false),
        })
    }
    fn register(&self, host: Host) -> Result<(), String> {
        let user = std::ptr::from_ref(self) as usize;
        let cfg = host.config();
        let c = cfg
            .register_choice(
                "corner",
                "Panel position",
                "Change corner to avoid overlap with F3.",
                &["Top left", "Top right", "Bottom left", "Bottom right"],
                0,
                Some(position),
                user,
            )
            .ok_or("position")?;
        self.corner.store(cfg.get_choice(c), Relaxed);
        let d = cfg
            .register_bool(
                "diagnostics",
                "Diagnostics",
                "Show sample counts, coverage, gaps and reset reason.",
                false,
                Some(diagnostics),
                user,
            )
            .ok_or("diagnostics")?;
        self.debug.store(cfg.get_bool(d), Relaxed);
        let l = cfg
            .register_bool(
                "logging",
                "Local diagnostic log",
                "Local timing summary every 5 s. Two 512 KiB files, no uploads.",
                true,
                Some(logging),
                user,
            )
            .ok_or("logging")?;
        self.set_logging(cfg.get_bool(l));
        host.actions()
            .action("toggle_pulse", "Toggle Pulse")
            .description("Show or hide the HUD")
            .default_key(KeyChord::new(VK_F8, MOD_CTRL))
            .on_trigger(toggle, user)
            .ok_or("toggle")?;
        host.actions()
            .action("reset_stats", "Reset timing")
            .description("Clear the tick history and diagnostics")
            .default_key(KeyChord::new(VK_F9, MOD_CTRL))
            .on_trigger(reset, user)
            .ok_or("reset")?;
        let state = Arc::clone(&self.state);
        let dir = PathBuf::from(host.data_dir());
        let mut slot = self.worker.lock().map_err(|_| "worker")?;
        *slot = Some(
            thread::Builder::new()
                .name("pulse-sensors".into())
                .spawn(move || state.work(dir))
                .map_err(|e| e.to_string())?,
        );
        Ok(())
    }
    fn tick(&self, frame: u32, _dt: f64, ready: bool) {
        if let Ok(mut p) = self.probe.lock()
            && let Some(r) = p.record(frame, Instant::now(), ready)
            && let Ok(mut last) = self.state.reading.lock()
        {
            *last = r;
        }
    }
    fn overlay(&self, s: &Overlay) {
        if !self.visible.load(Relaxed) {
            return;
        }
        let Ok(r) = self.state.reading.try_lock().map(|v| *v) else {
            return;
        };
        let Ok(h) = self.state.hardware.try_lock().map(|v| *v) else {
            return;
        };
        let status = if !self.logging.load(Relaxed) {
            "OFF"
        } else if self.state.log_failed.load(Relaxed) {
            "ERR"
        } else {
            "ON"
        };
        hud::draw(
            s,
            r,
            h,
            self.corner.load(Relaxed),
            self.debug.load(Relaxed).then_some(status),
        );
    }
    fn shutdown(&self) {
        self.stop();
    }
}
// SAFETY: each registration uses the pinned Pulse address. SDK callbacks end before shutdown.
unsafe extern "C" fn toggle(user: usize, _: ActionId) {
    unsafe { &*(user as *const Pulse) }
        .visible
        .fetch_xor(true, Relaxed);
}
unsafe extern "C" fn reset(user: usize, _: ActionId) {
    let p = unsafe { &*(user as *const Pulse) };
    if let Ok(mut probe) = p.probe.lock()
        && let Ok(mut r) = p.state.reading.lock()
    {
        *r = probe.manual();
    }
}
unsafe extern "C" fn diagnostics(user: usize, _: ConfigId, v: bool) {
    unsafe { &*(user as *const Pulse) }.debug.store(v, Relaxed);
}
unsafe extern "C" fn position(user: usize, _: ConfigId, v: u32) {
    unsafe { &*(user as *const Pulse) }
        .corner
        .store(v.min(3), Relaxed);
}
unsafe extern "C" fn logging(user: usize, _: ConfigId, v: bool) {
    unsafe { &*(user as *const Pulse) }.set_logging(v);
}
