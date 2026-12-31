use crate::{
    hud,
    metrics::{Probe, Reading},
};
use pengvin_mod::{
    Host, NativeMod,
    actions::{ActionId, KeyChord},
    input::{MOD_CTRL, VK_F8},
    overlay::Overlay,
};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

pub struct Pulse {
    probe: Mutex<Probe>,
    latest: Mutex<Reading>,
    visible: AtomicBool,
}

impl NativeMod for Pulse {
    const HAS_OVERLAY: bool = true;

    fn init(_: Host) -> Result<Self, String> {
        Ok(Self {
            probe: Mutex::default(),
            latest: Mutex::default(),
            visible: AtomicBool::new(true),
        })
    }

    fn register(&self, host: Host) -> Result<(), String> {
        host.actions()
            .action("toggle_pulse", "Toggle Pulse")
            .description("Show or hide script tick diagnostics")
            .default_key(KeyChord::new(VK_F8, MOD_CTRL))
            .on_trigger(toggle, std::ptr::from_ref(self) as usize)
            .ok_or("Could not register Toggle Pulse")?;
        Ok(())
    }

    fn tick(&self, frame: u32, _dt: f64, ready: bool) {
        let Ok(mut probe) = self.probe.lock() else {
            return;
        };
        if let Some(r) = probe.record(frame, Instant::now(), ready)
            && let Ok(mut last) = self.latest.lock()
        {
            *last = r;
        }
    }

    fn overlay(&self, surface: &Overlay) {
        if !self.visible.load(Ordering::Relaxed) {
            return;
        }
        let reading = match self.latest.try_lock() {
            Ok(r) => *r,
            Err(_) => return,
        };
        hud::draw(surface, reading);
    }
}

unsafe extern "C" fn toggle(user: usize, _id: ActionId) {
    // SAFETY: the SDK keeps the registered instance stable until shutdown.
    if let Some(p) = unsafe { (user as *const Pulse).as_ref() } {
        p.visible.fetch_xor(true, Ordering::Relaxed);
    }
}
