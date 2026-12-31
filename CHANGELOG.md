# Changelog

## 0.3.0 — sampling quality and adjustable HUD

- Count wall time through gaps, expose ID progression, and withhold lows below 90% recent coverage.
- Configurable history and tail math; measured layout, scale, opacity and optional VRAM temperature.
- Opt-in pre-upscale rate for diagnostics only; does not measure displayed frames.

## 0.2.0 — rolling history and hardware

- Preserve the ring across ID gaps and short readiness changes. Add diagnostics and Ctrl+F9.
- Three rows, four corners, read-only AMD/Intel sensors and IT8689 fan channels.
- Opt-out local timing summaries, bounded to two 512 KiB files.

## 0.1.0 — initial probe

- Independent native mod, default off, Ctrl+F8 visibility toggle.
- Script tick rate, 1,024-interval rolling tail and warm-up indicator.
- Offline build, package and manual validation instructions.
