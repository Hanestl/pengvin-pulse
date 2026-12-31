use crate::{
    hud, logbook,
    metrics::{Comparison, Probe, Reading, fresh},
    present::{Clock, Feed, Report, Stamp},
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

// One short lock publishes immutable readings. Focus never controls the frame queue.
#[derive(Default)]
struct Published {
    live: Reading,
    generation: u64,
    report: Report,
}
impl Published {
    fn publish(&mut self, mut next: Reading, background: bool) {
        if self.live.window != next.window
            || (next.stats.resets != self.live.stats.resets && next.stats.reason == Some("manual"))
        {
            self.generation = self.generation.wrapping_add(1);
        }
        next.background = background;
        self.live = next;
    }
    fn for_log(&self, now: Instant) -> Reading {
        let mut r = self.live;
        if r.paused || !fresh(now, r.rate_at) {
            r.rate = 0.;
            r.id_rate = 0.;
            r.six = Comparison::default();
            r.host = Comparison::default();
            r.coverage = None;
            r.low = None;
        }
        if !fresh(now, r.low_at) {
            r.low = None;
        }
        r
    }
}

#[derive(Default)]
struct Shared {
    reading: Mutex<Published>,
    hardware: Mutex<Hardware>,
    logging: Mutex<bool>,
    visible: AtomicBool,
    painted: Mutex<Option<logbook::Paint>>,
    stop: AtomicBool,
}
#[derive(Default)]
struct HardwareTimer(Option<Instant>);
impl HardwareTimer {
    fn due(&mut self, now: Instant) -> bool {
        if self
            .0
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(500))
        {
            return false;
        }
        self.0 = Some(now);
        true
    }
}

impl Shared {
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
        let r = {
            let Ok(mut p) = self.reading.lock() else {
                return;
            };
            if p.generation != generation {
                return;
            }
            p.report = clock.report;
            p.for_log(now)
        };
        let Ok(on) = self.logging.lock() else { return };
        if !*on {
            logger.disable();
            return;
        }
        logger.paint = self.painted.lock().ok().and_then(|v| *v);
        let counts = feed.counts();
        let visible = self.visible.load(Relaxed);
        logger.update(now, r, clock, counts, visible, stop);
    }
    fn work(&self, dir: PathBuf, feed: Arc<Feed>, rx: Receiver<Stamp>) {
        let mut clock = Clock::default();
        clock.feedback = Some(crate::feedback::Reader::open());
        let mut logger = logbook::Session::new(dir);
        let mut sensors = Sensors::discover();
        let mut hardware_timer = HardwareTimer::default();
        loop {
            let now = Instant::now();
            let stop = self.stop.load(Relaxed);
            self.service(&mut clock, &rx, &feed, &mut logger, now, stop);
            if stop {
                break;
            }
            if hardware_timer.due(now) {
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
    panel: Mutex<hud::Panel>,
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
            panel: Mutex::default(),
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
        let l = cfg
            .register_bool(
                "logging",
                "本地诊断日志",
                "每 5 秒和焦点切换时记录帧率与显示反馈。仅存本机，合计最多 1 MiB。",
                true,
                Some(logging),
                user,
            )
            .ok_or("无法注册本地诊断日志")?;
        self.set_logging(cfg.get_bool(l));
        host.actions()
            .action("toggle_pulse", "显示或隐藏监控面板")
            .description("隐藏面板不停止统计。切换窗口后，只要画面仍刷新，帧率就会继续更新。")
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
        let background = !self.host.input().window_focused();
        let _ = p.record_host(frame, now, ready, dt);
        if let Ok(mut state) = self.state.reading.lock() {
            let previous = state.generation;
            state.publish(p.current(), background);
            if previous != state.generation {
                self.feed.reset_to(state.generation);
            }
        }
    }
    fn overlay(&self, s: &Overlay) {
        let now = Instant::now();
        if !self.state.visible.load(Relaxed) {
            return;
        }
        let Ok(mut panel) = self.panel.try_lock() else {
            return;
        };
        if let Ok(state) = self.state.reading.try_lock() {
            panel.update(state.live, state.report, state.generation);
        }
        if let Ok(h) = self.state.hardware.try_lock() {
            panel.hardware = *h;
        }
        let display = panel.draw(
            s,
            now,
            hud::Style {
                corner: self.corner.load(Relaxed),
                dx: self.dx.load(Relaxed) as f32,
                dy: self.dy.load(Relaxed) as f32,
                scale: self.scale.load(Relaxed) as f32 / 100.,
                opacity: self.opacity.load(Relaxed) as f32 / 100.,
                memory_temp: self.memory_temp.load(Relaxed),
            },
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
        let bg = r.live.background;
        let clear = probe.manual();
        r.publish(clear, bg);
        p.feed.reset_to(r.generation);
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
mod integration {
    use super::*;
    use crate::present;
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
            p.publish(r, false);
            drop(p);
            f.capture(at, 3840, 2160);
            if i % 5 == 0 {
                let active = present::choose(at, r, c.report, c.report.generation);
                *s.painted.lock().unwrap() = Some(logbook::Paint::from_choice(at, active));
                step(&mut c, &mut log, i * 20, false);
            }
        }

        s.reading.lock().unwrap().publish(
            Reading {
                paused: true,
                background: true,
                ..r
            },
            true,
        );
        step(&mut c, &mut log, 8100, false);
        s.reading.lock().unwrap().publish(r, false);
        step(&mut c, &mut log, 8150, false);
        step(&mut c, &mut log, 8200, true);
        let text = std::fs::read_to_string(&path).unwrap();
        for tag in [
            "event=start",
            "reason=warming",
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
            "event=focus_in",
            "background=true",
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
    #[test]
    fn hardware_interval_is_not_the_worker_interval() {
        let mut timer = HardwareTimer::default();
        let t = Instant::now();
        let polls: Vec<_> = (0..=21)
            .filter(|i| timer.due(t + Duration::from_millis(i * 50)))
            .collect();
        assert_eq!(polls, [0, 10, 20]);
    }
    #[test]
    fn replay_focus_loss_without_reset() {
        let t = Instant::now();
        let mut shared = Published::default();
        let (feed, rx) = Feed::channel();
        let mut clock = Clock::default();
        for i in 0..=1650 {
            let now = t + Duration::from_nanos(i * 19_230_769);
            let away = (1080..1565).contains(&i);
            // Script can stop while all 485 presentation callbacks continue.
            shared.publish(
                Reading {
                    paused: away,
                    ..Reading::default()
                },
                away,
            );
            clock.align(shared.generation, shared.live);
            feed.capture(now, 3840, 2160);
            clock.drain(&rx, now);
            if i >= 1080 {
                let d = present::choose(now, shared.live, clock.report, shared.generation);
                assert_eq!(d.source, "present");
                assert_eq!(d.value.rate.round(), 52.);
                assert_eq!(d.value.count, 1024);
                assert_eq!(d.value.low.unwrap().round(), 52.);
            }
        }
        assert_eq!(
            (
                clock.report.breaks,
                feed.counts().skipped,
                clock.report.processed
            ),
            (0, 0, 1651)
        );
        shared.publish(
            Reading {
                stats: crate::metrics::Stats {
                    resets: 1,
                    reason: Some("idle10s"),
                    ..Default::default()
                },
                ..Reading::default()
            },
            false,
        );
        assert_eq!(shared.generation, 0);
        shared.publish(
            Reading {
                stats: crate::metrics::Stats {
                    resets: 2,
                    reason: Some("manual"),
                    ..Default::default()
                },
                ..Reading::default()
            },
            true,
        );
        assert_eq!(shared.generation, 1);
    }
    #[test]
    fn background_limit_and_real_stop() {
        let t = Instant::now();
        let (feed, rx) = Feed::channel();
        let mut c = Clock::default();
        let script = Reading {
            background: true,
            paused: true,
            ..Reading::default()
        };
        for i in 0..350 {
            feed.capture(t + Duration::from_nanos(i * 33_333_333), 1920, 1080);
        }
        let end = t + Duration::from_nanos(349 * 33_333_333);
        c.drain(&rx, end);
        assert_eq!(
            present::choose(end, script, c.report, 0).value.rate.round(),
            30.
        );
        let resume = end + Duration::from_secs(4);
        assert_eq!(present::choose(resume, script, c.report, 0).source, "none");
        feed.capture(resume, 1920, 1080);
        c.drain(&rx, resume);
        assert_eq!(c.report.reading.count, 349);
        assert_eq!(c.report.breaks, 1);
        assert_eq!(c.report.reading.rate_at, None);
        for i in 1..=30 {
            feed.capture(resume + Duration::from_millis(i * 20), 1920, 1080);
        }
        c.drain(&rx, resume + Duration::from_millis(600));
        assert_eq!(c.report.reading.rate, 50.);
        assert_eq!(c.report.reading.six.max_ms, 20.);
        assert_eq!(c.report.reading.count, 379);
    }
}
