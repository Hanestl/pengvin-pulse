# PengVIn Pulse

v0.3.0 · Linux 原生三行监控。默认左上角。Ctrl + F8 显示或隐藏，Ctrl + F9 手动重置采样。

1. GPU 负载、核心和热点温度、频率、功耗；CPU 总占用和封装温度。
2. 风扇 RPM：显卡、CPU、前部、底部、后顶排风。IT8689 主板依次对应 1（CPU）、4（FRONT）、3（BASE）、2（OUT），实际位置取决于接线。
3. 脚本回调速率、1% 和 0.1% 慢端分位值、显存和系统内存占用。缺失项显示 `--`。

**TICK/s 是脚本回调率，不是 XeFG 显示帧率。** 计时保留跳号期间的真实耗时，低帧不补造缺失的帧时间。连续 10 秒没有就绪回调，恢复时重置。

## 模组设置

- Ring length：512～10,000，默认 1,024。更改后重新采样。1% 和 0.1% 分别需要至少 100 和 1,000 个有效样本。覆盖率低于 90% 或暂停时两项都显示 `--`。
- Low calculation：Percentile 取慢端分位数，Slowest mean 取最慢部分平均耗时的倒数。
- Panel scale：60%～150%；Background opacity：0%～100%；VRAM temperature：额外显示显存温度 MEM，和热点 HOT 不同。
- Experimental PRE/s：默认关闭，切换后需重启游戏。仅用于对照超分前处理次数，可能影响 FSR 4 处理路径，不是显示帧率，正常游玩建议关闭。
- Diagnostics：COV 为最近窗口有效覆盖率；ID 是每秒编号推进量；PRE 为超分前调用频率，关闭或无数据时为 `--`。
- Panel position：选择四角。与 F3 对照时可改到右上角。
- GAP 为跳号次数，NR 为未就绪次数，R 为重置次数及原因，LOG 为日志状态。
- Local diagnostic log：默认开启，可手动关闭。后台每 5 秒只记录时间戳、版本和采样摘要。位于宿主为本模组分配的数据目录，`pulse.log` 与 `pulse.log.1` 各限 512 KiB，合计 1 MiB。关闭后停止写入，保留原有文件。不上传。隐藏面板不会关闭日志。

## 在启动器里安装和更新


打开 **模组 → 源**，添加 `https://github.com/Hanestl/pengvin-pulse`，刷新后选择 **PengVIn Pulse** 的预编译包，安装并启用。以后关闭游戏，刷新同一个源，点击「更新」即可。不要固定到某个标签，也不用再手动复制一份。

仅支持 Linux x86-64。启动器会校验下载包的 SHA-256。第三方原生模组会在游戏进程中运行，只应安装你信任的来源。使用预编译包无需安装 Rust。

## 构建与试用

需要 Rust 1.98+ 和本机的 `pengvin-mod` 0.3.3。默认使用 PengVIn 当前安装的源码，可通过 `PENGVIN_SOURCE` 指向另一个可信的源码工作区。

```sh
./scripts/sdk.sh
cargo test --offline --locked
./scripts/package.sh
```

脚本只打包，不修改游戏。游戏关闭时将整个 `dist/pengvin-pulse` 复制到现有模组目录，在启动器的模组页启用。需要回退时在同一页面关闭即可。仓库不包含 SDK 源码，升级后应先确认 `.sdk` 的目标和版本。
