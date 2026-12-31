# PengVIn Pulse

首版 0.1.0 是独立的 Linux 原生模组，用来验证宿主脚本回调能否反映基础帧节奏。**右上角显示的不是显示器帧率。**

- `TICK/s`：每秒脚本回调次数，约每半秒刷新。
- `1%`：最近 1,024 个有效回调间隔的慢端边界，未满 100 个显示 `--`。
- 下方数字和进度条：当前样本数与窗口容量。
- `Ctrl + F8`：显示或隐藏，不重置统计。

## 构建与试用

需要 Rust 1.98+ 和本机的 `pengvin-mod` 0.3.3。默认使用 PengVIn 当前安装的源码，可通过 `PENGVIN_SOURCE` 指向另一个可信的源码工作区。

```sh
./scripts/sdk.sh
cargo test --offline --locked
./scripts/package.sh
```

脚本只打包，不修改游戏。游戏关闭时将整个 `dist/pengvin-pulse` 复制到现有模组目录，在启动器的模组页启用。需要回退时在同一页面关闭即可。仓库不包含 SDK 源码，升级后应先确认 `.sdk` 的目标和版本。

按[验证说明](docs/validation.md)与 F3 对照。当前版本没有接入硬件传感器、风扇或 XeFG 显示帧计数，也不改动 MangoHud。
