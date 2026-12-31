use crate::{
    hud, logbook,
    metrics::{Comparison, Probe, Reading, Recent},
    present::{self, Clock, Feed, Report, Stamp},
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
        mpsc::Receiver,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

// Overlay calls run on a worker and may be coalesced. Never use them as presents.
#[derive(Default)]
struct DrawClock {
    last: Option<Instant>,
    epoch: u64,
    recent: Recent,
    scratch: Vec<Duration>,
    snapshot: Comparison,
    refreshed: Option<Instant>,
}
impl DrawClock {
    fn observe(&mut self, now: Instant, epoch: u64) -> Option<Comparison> {
        if epoch != self.epoch {
            *self = Self {
                epoch,
                ..Self::default()
            };
        }
        let then = self.last.replace(now)?;
        let dt = now.saturating_duration_since(then);
        if dt >= Duration::from_millis(1500) {
            self.recent = Recent::default();
            self.refreshed = None;
            self.snapshot = Comparison::default();
            return Some(self.snapshot);
        }
        if !dt.is_zero() {
            self.recent.add(now, dt);
        }
        if self
            .refreshed
            .is_some_and(|v| now.saturating_duration_since(v) < Duration::from_millis(500))
        {
            return None;
        }
        self.snapshot = self.recent.snapshot(now, &mut self.scratch);
        self.refreshed = Some(now);
        Some(self.snapshot)
    }
}
#[derive(Default)]
struct Published {
    live: Reading,
    draw_at: Option<Instant>,
    generation: u64,
    report: Report,
    started: bool,
    exit: Option<(Instant, Reading, Report, u64)>,
}
impl Published {
    fn publish(&mut self, mut next: Reading, now: Instant) {
        if next.background
            && !self.live.background
            && !self.live.paused
            && (self.live.rate_at.is_some() || self.report.reading.rate_at.is_some())
        {
            self.exit = Some((now, self.for_log(now), self.report, self.generation));
        }
        if !self.started
            || self.live.paused != next.paused
            || self.live.stats.resets != next.stats.resets
            || self.live.window != next.window
            || self.live.background != next.background
        {
            self.generation = self.generation.wrapping_add(1);
            self.started = true;
        }
        if self.live.epoch == next.epoch {
            next.draw = self.live.draw;
        } else {
            self.draw_at = None;
        }
        self.live = next;
    }
    fn for_log(&self, now: Instant) -> Reading {
        let mut r = self.live;
        let expired = |t: Option<Instant>| {
            t.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(1500))
        };
        if r.paused || expired(r.rate_at) {
            r.rate = 0.;
            r.id_rate = 0.;
            r.six = Comparison::default();
            r.host = Comparison::default();
            r.low = None;
            r.draw = Comparison::default();
            r.coverage = None;
        }
        if expired(r.low_at) {
            r.low = None;
        }
        if expired(self.draw_at) {
            r.draw = Comparison::default();
        }
        r
    }
}
#[derive(Default)]
struct Shared {
    reading: Mutex<Published>,
    passes: AtomicU32,
    pre_tenths: AtomicU32,
    hardware: Mutex<Hardware>,
    logging: Mutex<bool>,
    visible: AtomicBool,
    painted: Mutex<Option<logbook::Paint>>,
    stop: AtomicBool,
}
impl Shared {
    fn pre_rate(&self) -> Option<f64> {
        let n = self.pre_tenths.load(Relaxed);
        (n > 0).then_some(n as f64 / 10.)
    }
    fn service(
        &self,
        clock: &mut Clock,
        rx: &Receiver<Stamp>,
        feed: &Feed,
        logger: &mut logbook::Session,
        now: Instant,
        stop: bool,
    ) {
        let (generation, script) = {
            let Ok(p) = self.reading.lock() else { return };
            (p.generation, p.live)
        };
        clock.align(generation, script);
        clock.drain(rx, now);
        if let Some(reader) = &mut clock.feedback {
            clock.report.feedback = reader.poll(now, generation);
        }
        let (mut r, exit) = {
            let Ok(mut p) = self.reading.lock() else {
                return;
            };
            if p.generation != generation {
                return;
            }
            p.report = clock.report;
            (p.for_log(now), p.exit.take())
        };
        let Ok(on) = self.logging.lock() else { return };
        if !*on {
            logger.disable();
            return;
        }
        if !r.paused && r.rate > 0. {
            r.pre_rate = self.pre_rate();
        }
        logger.paint = self.painted.lock().ok().and_then(|v| *v);
        let counts = feed.counts();
        let visible = self.visible.load(Relaxed);
        if let Some((at, prior, report, token)) = exit {
            logger.exit(at, prior, report, token, counts, visible);
        }
        logger.update(now, r, clock, counts, visible, stop);
    }
    fn work(&self, dir: PathBuf, feed: Arc<Feed>, rx: Receiver<Stamp>) {
        let mut clock = Clock::default();
        clock.feedback = Some(crate::feedback::Reader::open());
        let mut logger = logbook::Session::new(dir);
        let mut sensors = Sensors::discover();
        let mut last = None;
        loop {
            let now = Instant::now();
            let stop = self.stop.load(Relaxed);
            self.service(&mut clock, &rx, &feed, &mut logger, now, stop);
            if stop {
                break;
            }
            if last.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(500)) {
                let count = self.passes.swap(0, Relaxed);
                if let Some(t) = last {
                    let secs = now.duration_since(t).as_secs_f64();
                    self.pre_tenths
                        .store((10. * count as f64 / secs).round() as u32, Relaxed);
                }
                last = Some(now);
                let sample = sensors.sample();
                if let Ok(mut h) = self.hardware.lock() {
                    *h = sample;
                }
            }
            thread::park_timeout(Duration::from_millis(50));
        }
    }
}

// Only timestamp and try to enqueue. No drawing, sorting, I/O or waiting for a free slot.
unsafe extern "C" fn sample_present(
    user: usize,
    width: u32,
    height: u32,
    _out: *mut pengvin_mod::gpu::ExternalOverlayFrame,
) -> bool {
    // SAFETY: Pulse holds the Arc until after the provider is cleared and shutdown completes.
    let feed = unsafe { &*(user as *const Feed) };
    feed.capture(Instant::now(), width, height);
    false
}
pub struct Pulse {
    host: Host,
    dx: AtomicU32,
    dy: AtomicU32,
    probe: Mutex<Probe>,
    draw_clock: Mutex<DrawClock>,
    digits: Mutex<crate::digits::Digits>,
    state: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
    feed: Arc<Feed>,
    rx: Mutex<Option<Receiver<Stamp>>>,
    corner: AtomicU32,
    window: AtomicU32,
    mean: AtomicBool,
    scale: AtomicU32,
    opacity: AtomicU32,
    memory_temp: AtomicBool,
}
impl Pulse {
    fn set_logging(&self, value: bool) {
        if let Ok(mut on) = self.state.logging.lock() {
            if value != *on
                && let Ok(mut p) = self.state.reading.lock()
            {
                p.exit = None;
            }
            *on = value;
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
    fn init(host: Host) -> Result<Self, String> {
        let (feed, rx) = Feed::channel();
        Ok(Self {
            host,
            dx: AtomicU32::new(0),
            dy: AtomicU32::new(0),
            probe: Mutex::default(),
            draw_clock: Mutex::default(),
            digits: Mutex::default(),
            state: Arc::default(),
            worker: Mutex::default(),
            feed: Arc::new(feed),
            rx: Mutex::new(Some(rx)),
            corner: AtomicU32::new(0),
            window: AtomicU32::new(1024),
            mean: AtomicBool::new(false),
            scale: AtomicU32::new(100),
            opacity: AtomicU32::new(74),
            memory_temp: AtomicBool::new(false),
        })
    }
    fn register(&self, host: Host) -> Result<(), String> {
        let user = std::ptr::from_ref(self) as usize;
        let cfg = host.config();
        let c = cfg
            .register_choice(
                "corner",
                "面板位置",
                "选择面板所在的屏幕角落，避开 F3 性能面板。",
                &["左上角", "右上角", "左下角", "右下角"],
                0,
                Some(position),
                user,
            )
            .ok_or("无法注册面板位置")?;
        self.corner.store(cfg.get_choice(c), Relaxed);
        let dx = cfg
            .register_int(
                "offset_x",
                "水平偏移（像素）",
                "从所选角落向屏幕内侧移动。",
                0,
                0,
                3840,
                1,
                Some(offset_x),
                user,
            )
            .ok_or("无法注册水平偏移")?;
        let dy = cfg
            .register_int(
                "offset_y",
                "垂直偏移（像素）",
                "从所选角落向内移动。挡住顶部菜单时可增加这个值。",
                0,
                0,
                2160,
                1,
                Some(offset_y),
                user,
            )
            .ok_or("无法注册垂直偏移")?;
        self.dx
            .store(cfg.get_int(dx).clamp(0, 3840) as u32, Relaxed);
        self.dy
            .store(cfg.get_int(dy).clamp(0, 2160) as u32, Relaxed);
        let n = cfg
            .register_int(
                "ring_length",
                "滚动窗口长度",
                "保留最近 512～10000 个有效间隔，默认 1024。修改后重新采样。",
                1024,
                512,
                10000,
                1,
                Some(window_size),
                user,
            )
            .ok_or("无法注册滚动窗口长度")?;
        window_value(self, cfg.get_int(n));
        let mode = cfg
            .register_choice(
                "low_method",
                "1% 低帧计算方式",
                "分位数取最慢 1% 的边界值；平均法取这部分间隔平均耗时的倒数。",
                &["分位数", "最慢 1% 平均法"],
                0,
                Some(low_mode),
                user,
            )
            .ok_or("无法注册1% 低帧计算方式")?;
        self.mean.store(cfg.get_choice(mode) == 1, Relaxed);
        let scale = cfg
            .register_int(
                "scale",
                "面板缩放（%）",
                "整体缩放文字和背景，范围为 60%～150%。",
                100,
                60,
                150,
                5,
                Some(set_scale),
                user,
            )
            .ok_or("无法注册面板缩放")?;
        self.scale
            .store(cfg.get_int(scale).clamp(60, 150) as u32, Relaxed);
        let alpha = cfg
            .register_int(
                "opacity",
                "背景不透明度（%）",
                "0% 为完全透明，100% 为完全不透明。",
                74,
                0,
                100,
                1,
                Some(set_alpha),
                user,
            )
            .ok_or("无法注册背景不透明度")?;
        self.opacity
            .store(cfg.get_int(alpha).clamp(0, 100) as u32, Relaxed);
        let mem = cfg
            .register_bool(
                "vram_temp",
                "显示显存温度",
                "在第一行显示显存温度。没有可用传感器时显示 —。",
                false,
                Some(set_mem),
                user,
            )
            .ok_or("无法注册显存温度")?;
        self.memory_temp.store(cfg.get_bool(mem), Relaxed);
        let pre = cfg
            .register_bool(
                "probe_upscale",
                "超分前计数（实验性，需重启）",
                "统计超分前的调用次数，不是显示帧率。可能影响 FSR 4，建议关闭。修改后需重启游戏。",
                false,
                None,
                user,
            )
            .ok_or("无法注册超分前计数")?;
        if cfg.get_bool(pre) {
            // The host owns registration lifetime and removes callbacks on unload.
            let _ = host.world().register_pre_upscale(pre_pass, user);
        }
        let l = cfg
            .register_bool(
                "logging",
                "本地诊断日志",
                "每 5 秒及切换时记录来源、间隔和低帧对照。仅本机保存，合计最多 1 MiB。关闭后保留已有记录。",
                true,
                Some(logging),
                user,
            )
            .ok_or("无法注册本地诊断日志")?;
        self.set_logging(cfg.get_bool(l));
        host.actions()
            .action("toggle_pulse", "显示或隐藏监控面板")
            .description("显示或隐藏面板，不影响前台采样。切出游戏会自动暂停计时。")
            .default_key(KeyChord::new(VK_F8, MOD_CTRL))
            .on_trigger(toggle, user)
            .ok_or("无法注册面板快捷键")?;
        host.actions()
            .action("reset_stats", "重置采样统计")
            .description("清空滚动窗口和采样计数，重新开始统计。")
            .default_key(KeyChord::new(VK_F9, MOD_CTRL))
            .on_trigger(reset, user)
            .ok_or("无法注册重置快捷键")?;
        self.state.visible.store(true, Relaxed);
        let feed = self.feed.clone();
        let rx = self
            .rx
            .lock()
            .map_err(|_| "无法打开呈现队列")?
            .take()
            .ok_or("重复注册采样")?;
        let state = Arc::clone(&self.state);
        let dir = PathBuf::from(host.data_dir());
        let mut slot = self.worker.lock().map_err(|_| "无法访问采样线程")?;
        *slot = Some(
            thread::Builder::new()
                .name("pulse-worker".into())
                .spawn(move || state.work(dir, feed, rx))
                .map_err(|e| format!("无法启动采样线程：{e}"))?,
        );
        // SAFETY: the provider only borrows the stable feed, never the output buffer.
        unsafe {
            host.gpu_ext()
                .set_external_overlay(Some(sample_present), Arc::as_ptr(&self.feed) as usize)
        };
        Ok(())
    }
    fn tick(&self, frame: u32, dt: f64, ready: bool) {
        let now = Instant::now();
        let Ok(mut p) = self.probe.lock() else { return };
        p.configure(self.window.load(Relaxed) as usize, self.mean.load(Relaxed));
        let update = if self.host.input().window_focused() {
            p.record_host(frame, now, ready, dt)
        } else {
            p.background()
        };
        if let Some(r) = update
            && let Ok(mut last) = self.state.reading.lock()
        {
            last.publish(r, now);
            self.feed.activate(last.generation, !r.paused);
        }
    }
    fn overlay(&self, s: &Overlay) {
        let now = Instant::now();
        let Ok((r, display)) = self
            .state
            .reading
            .try_lock()
            .map(|v| (v.live, present::choose(now, v.live, v.report, v.generation)))
        else {
            return;
        };
        if !r.paused
            && r.rate_at
                .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(1500))
            && let Ok(mut draw) = self.draw_clock.try_lock()
            && let Some(snapshot) = draw.observe(now, r.epoch)
            && let Ok(mut last) = self.state.reading.try_lock()
            && r.epoch == last.live.epoch
        {
            last.live.draw = snapshot;
            last.draw_at = Some(now);
        }
        if !self.state.visible.load(Relaxed) {
            return;
        }
        let Ok(h) = self.state.hardware.try_lock().map(|v| *v) else {
            return;
        };
        hud::draw(
            s,
            display.value,
            display.shown,
            h,
            hud::Style {
                corner: self.corner.load(Relaxed),
                dx: self.dx.load(Relaxed) as f32,
                dy: self.dy.load(Relaxed) as f32,
                scale: self.scale.load(Relaxed) as f32 / 100.,
                opacity: self.opacity.load(Relaxed) as f32 / 100.,
                memory_temp: self.memory_temp.load(Relaxed),
            },
            self.digits.try_lock().ok().as_deref_mut(),
        );
        if let Ok(mut painted) = self.state.painted.try_lock() {
            *painted = Some(logbook::Paint::from_choice(now, display));
        }
    }
    fn shutdown(&self) {
        // SAFETY: only clear our own provider while the host API is still alive.
        unsafe { self.host.gpu_ext().set_external_overlay(None, 0) };
        self.stop();
    }
}
// SAFETY: each registration uses the pinned Pulse address. SDK callbacks end before shutdown.
unsafe extern "C" fn toggle(user: usize, _: ActionId) {
    unsafe { &*(user as *const Pulse) }
        .state
        .visible
        .fetch_xor(true, Relaxed);
}
unsafe extern "C" fn reset(user: usize, _: ActionId) {
    let p = unsafe { &*(user as *const Pulse) };
    if let Ok(mut probe) = p.probe.lock()
        && let Ok(mut r) = p.state.reading.lock()
    {
        r.exit = None;
        let paused = r.live.paused;
        let bg = r.live.background;
        let mut clear = probe.manual();
        clear.paused = paused;
        clear.background = bg;
        r.publish(clear, Instant::now());
        p.feed.activate(r.generation, !paused);
    }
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
unsafe extern "C" fn offset_x(user: usize, _: ConfigId, v: i64) {
    unsafe { &*(user as *const Pulse) }
        .dx
        .store(v.clamp(0, 3840) as u32, Relaxed);
}
unsafe extern "C" fn offset_y(user: usize, _: ConfigId, v: i64) {
    unsafe { &*(user as *const Pulse) }
        .dy
        .store(v.clamp(0, 2160) as u32, Relaxed);
}
unsafe extern "C" fn set_mem(user: usize, _: ConfigId, v: bool) {
    unsafe { &*(user as *const Pulse) }
        .memory_temp
        .store(v, Relaxed);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transition_keeps_one_foreground_snapshot() {
        let t = Instant::now();
        let mut s = Published::default();
        let r = Reading {
            rate: 50.,
            rate_at: Some(t),
            low: Some(29.7),
            low_at: Some(t),
            ..Reading::default()
        };
        s.publish(r, t);
        s.publish(
            Reading {
                paused: true,
                background: true,
                epoch: 1,
                ..r
            },
            t,
        );
        assert_eq!(s.exit.take().unwrap().1.low, Some(29.7));
        assert_eq!(s.for_log(t).low, None);
        assert_eq!(s.for_log(t).rate, 0.);
        assert_eq!(s.live.low, Some(29.7));
        s.publish(r, t);
        assert_eq!(s.for_log(t + Duration::from_secs(2)).low, None);
    }
    #[test]
    fn draw_epoch_breaks_baseline() {
        let t = Instant::now();
        let mut d = DrawClock::default();
        for i in 0..=125 {
            d.observe(t + Duration::from_millis(i * 20), 1);
        }
        assert_eq!(d.snapshot.mean, Some(50.));
        assert!(d.observe(t + Duration::from_secs(4), 2).is_none());
        assert_eq!(d.snapshot.n, 0);
    }
}

#[cfg(test)]
mod integration {
    use super::*;
    #[test]
    fn simulate_drive_and_read_back() {
        let dir = std::env::temp_dir().join(format!(
            "pulse-replay-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut log = logbook::Session::new(dir.clone());
        let s = Shared::default();
        let (f, rx) = Feed::channel();
        let mut c = Clock::default();
        let t = Instant::now();
        let path = dir.join("pulse.log");
        s.visible.store(true, Relaxed);
        let step = |clock: &mut Clock, logger: &mut logbook::Session, ms, stop| {
            s.service(clock, &rx, &f, logger, t + Duration::from_millis(ms), stop)
        };
        step(&mut c, &mut log, 0, false);
        assert!(!path.exists());
        *s.logging.lock().unwrap() = true;
        let mut r = Reading {
            rate: 49.,
            rate_at: Some(t),
            low: Some(29.7),
            low_at: Some(t),
            ..Reading::default()
        };
        for i in 0..=400 {
            let at = t + Duration::from_millis(i * 20);
            r.rate_at = Some(at);
            r.low_at = Some(at);
            let mut p = s.reading.lock().unwrap();
            p.publish(r, at);
            f.activate(p.generation, true);
            drop(p);
            f.capture(at, 3840, 2160);
            if i % 5 == 0 {
                let active = present::choose(at, r, c.report, c.report.generation);
                *s.painted.lock().unwrap() = Some(logbook::Paint::from_choice(at, active));
                step(&mut c, &mut log, i * 20, false);
            }
        }
        let at = t + Duration::from_millis(8050);
        s.reading.lock().unwrap().publish(
            Reading {
                paused: true,
                background: true,
                ..r
            },
            at,
        );
        step(&mut c, &mut log, 8100, false);
        step(&mut c, &mut log, 8200, true);
        let text = std::fs::read_to_string(&path).unwrap();
        for tag in [
            "event=start",
            "source=script",
            "source=present",
            "present_n=",
            "hud_low=50.00",
            "draw_source=present draw_value=50 draw_low=50.0",
            "ring_low=29.70",
            "present6_mean=50.00",
            "peaks_ms_at_age=20.00@",
            "timeline=",
            "extent=3840x2160",
            "queue_lost=0",
            "event=focus_out",
            "reason=background",
            "event=shutdown",
        ] {
            assert!(text.contains(tag), "missing {tag}");
        }
        assert!(
            text.lines()
                .any(|l| l.contains("event=focus_out") && l.contains("source=present"))
        );
        println!(
            "{}",
            text.lines()
                .find(|l| l.contains("event=sample") && l.contains("source=present"))
                .unwrap()
        );
        *s.logging.lock().unwrap() = false;
        step(&mut c, &mut log, 16000, true);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn provider_returns_no_image() {
        let (feed, _rx) = Feed::channel();
        let mut out = pengvin_mod::gpu::ExternalOverlayFrame::default();
        let ready =
            unsafe { sample_present(std::ptr::from_ref(&feed) as usize, 3840, 2160, &mut out) };
        assert!(!ready);
        assert_eq!(feed.counts().calls, 1);
        assert!(out.rgba_ptr.is_null());
    }
}
