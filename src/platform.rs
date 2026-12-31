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
    passes: AtomicU32,
    pre_tenths: AtomicU32,
    hardware: Mutex<Hardware>,
    logging: Mutex<bool>,
    log_failed: AtomicBool,
    stop: AtomicBool,
}
impl Shared {
    fn pre_rate(&self) -> Option<f64> {
        let n = self.pre_tenths.load(Relaxed);
        (n > 0).then_some(n as f64 / 10.)
    }
    fn work(&self, dir: PathBuf) {
        let mut sensors = Sensors::discover();
        let mut last = Instant::now();
        let mut sample_start = last;
        while !self.stop.load(Relaxed) {
            let sample = sensors.sample();
            let now = Instant::now();
            let count = self.passes.swap(0, Relaxed);
            let seconds = now.duration_since(sample_start).as_secs_f64();
            if seconds >= 0.1 {
                self.pre_tenths
                    .store((10. * count as f64 / seconds).round() as u32, Relaxed);
            }
            sample_start = now;
            if let Ok(mut h) = self.hardware.lock() {
                *h = sample;
            }
            if last.elapsed() >= Duration::from_secs(5) {
                last = Instant::now();
                let mut r = self.reading.lock().map(|v| *v).unwrap_or_default();
                r.pre_rate = self.pre_rate();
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
    window: AtomicU32,
    mean: AtomicBool,
    scale: AtomicU32,
    opacity: AtomicU32,
    memory_temp: AtomicBool,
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
            window: AtomicU32::new(1024),
            mean: AtomicBool::new(false),
            scale: AtomicU32::new(100),
            opacity: AtomicU32::new(84),
            memory_temp: AtomicBool::new(false),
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
        let n = cfg
            .register_int(
                "ring_length",
                "Ring length",
                "Valid intervals, 512 to 10000. Changing this starts a new window.",
                1024,
                512,
                10000,
                1,
                Some(window_size),
                user,
            )
            .ok_or("ring_length")?;
        window_value(self, cfg.get_int(n));
        let mode = cfg
            .register_choice(
                "low_method",
                "Low calculation",
                "Boundary or inverse mean time of the slowest intervals.",
                &["Percentile", "Slowest mean"],
                0,
                Some(low_mode),
                user,
            )
            .ok_or("low_method")?;
        self.mean.store(cfg.get_choice(mode) == 1, Relaxed);
        let scale = cfg
            .register_int(
                "scale",
                "Panel scale (%)",
                "Fit text within the viewport.",
                100,
                60,
                150,
                5,
                Some(set_scale),
                user,
            )
            .ok_or("scale")?;
        self.scale
            .store(cfg.get_int(scale).clamp(60, 150) as u32, Relaxed);
        let alpha = cfg
            .register_int(
                "opacity",
                "Background opacity (%)",
                "0 = transparent, 100 = opaque.",
                84,
                0,
                100,
                1,
                Some(set_alpha),
                user,
            )
            .ok_or("opacity")?;
        self.opacity
            .store(cfg.get_int(alpha).clamp(0, 100) as u32, Relaxed);
        let mem = cfg
            .register_bool(
                "vram_temp",
                "VRAM temperature",
                "Show MEM when an AMD memory sensor is available.",
                false,
                Some(set_mem),
                user,
            )
            .ok_or("vram_temp")?;
        self.memory_temp.store(cfg.get_bool(mem), Relaxed);
        let pre=cfg.register_bool("probe_upscale","Experimental PRE/s (restart)","Count upscaler passes, not displayed frames. Can change FSR4 processing. Restart game after changing.",false,None,user).ok_or("probe_upscale")?;
        if cfg.get_bool(pre) {
            // The host owns registration lifetime and removes callbacks on unload.
            let _ = host.world().register_pre_upscale(pre_pass, user);
        }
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
        let now = Instant::now();
        let Ok(mut p) = self.probe.lock() else { return };
        p.configure(self.window.load(Relaxed) as usize, self.mean.load(Relaxed));
        if let Some(r) = p.record(frame, now, ready)
            && let Ok(mut last) = self.state.reading.lock()
        {
            *last = r;
        }
    }
    fn overlay(&self, s: &Overlay) {
        if !self.visible.load(Relaxed) {
            return;
        }
        let Ok(mut r) = self.state.reading.try_lock().map(|v| *v) else {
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
        r.pre_rate = self.state.pre_rate();
        hud::draw(
            s,
            r,
            h,
            hud::Style {
                corner: self.corner.load(Relaxed),
                scale: self.scale.load(Relaxed) as f32 / 100.,
                opacity: self.opacity.load(Relaxed) as f32 / 100.,
                memory_temp: self.memory_temp.load(Relaxed),
            },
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
// Same stable SDK user pointer as the action callbacks above. No graphics resources are accessed.
unsafe extern "C" fn pre_pass(user: usize, _frame: *const pengvin_mod::events::PreUpscaleFrame) {
    unsafe { &*(user as *const Pulse) }
        .state
        .passes
        .fetch_add(1, Relaxed);
}
fn window_value(p: &Pulse, v: i64) {
    p.window.store(v.clamp(512, 10000) as u32, Relaxed);
}
unsafe extern "C" fn window_size(user: usize, _: ConfigId, v: i64) {
    window_value(unsafe { &*(user as *const Pulse) }, v);
}
unsafe extern "C" fn low_mode(user: usize, _: ConfigId, v: u32) {
    unsafe { &*(user as *const Pulse) }
        .mean
        .store(v == 1, Relaxed);
}
unsafe extern "C" fn set_scale(user: usize, _: ConfigId, v: i64) {
    unsafe { &*(user as *const Pulse) }
        .scale
        .store(v.clamp(60, 150) as u32, Relaxed);
}
unsafe extern "C" fn set_alpha(user: usize, _: ConfigId, v: i64) {
    unsafe { &*(user as *const Pulse) }
        .opacity
        .store(v.clamp(0, 100) as u32, Relaxed);
}
unsafe extern "C" fn set_mem(user: usize, _: ConfigId, v: bool) {
    unsafe { &*(user as *const Pulse) }
        .memory_temp
        .store(v, Relaxed);
}
