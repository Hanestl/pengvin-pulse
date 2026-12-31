# 采样和验证 · 1.0.0

原版字库兼容性：检查默认六个中文标签，打开显存温度后检查第七个。切换 60%、100%、150% 缩放，检查位置、颜色、读数间距和无数据时的单横杠。

1. 正常游玩并让 1% 出现。用小窗口抢占焦点约 10 秒，再返回游戏；不改变帧生成或画面设置。主数字应继续反映实际呈现，窗口不应因焦点变化清零。若有后台限帧，数字会降低。
2. 检查日志 `focus_out` 和 `focus_in` 附近的 `processed`、`skipped`、`breaks`、`present_n`、`source`。失焦和脚本未就绪是诊断信息，不是呈现开关。`script_paused` 仅指脚本。
3. 开关帧生成、关闭 F3、进入菜单。只对照 F3 圆括号。确认显示和生成计数都必须新鲜；若后台停止生成或确认，只有括号消失。
4. 真正停止呈现至少 1.5 秒再恢复，确认中断不计入 1% 。按 Ctrl + F9、修改窗口、切换平均法，确认只有前两者清空窗口。
5. 日志在模组数据目录，`pulse.log` 与 `pulse.log.1` 各限 512 KiB。关闭后停止写入，不删除已记录内容。

## 日志字段

- session / seq / event：启动批次、序号、事件。timeline 按约半秒记录时间、来源、速率、低帧与确认显示。
- source / reason：呈现线程、脚本备用或暂无数据，以及选源原因。draw_source、draw_value、draw_low、draw_shown 和 draw_age_ms 为绘制端最近一次取值，不表示物理屏幕的显示时刻。
- calls、processed、queue_lost、discarded、skipped、breaks：呈现调用、已处理、队列丢失、旧代丢弃、无效尺寸和计时断点。
- feedback / flags：宿主性能记录状态与标记。fb_frames、fb_generated、fb_confirmed 是 fb_ms 区间内的基础、生成、确认数，shown 按确认数计算。若无兼容记录，不会自动启用宿主诊断。
- present_n、present_rate、present_low 对应呈现滚动窗口。present6、perf6、six、host 是呈现、宿主性能记录时间戳、脚本和脚本分发的六秒对照。p50_ms、p95_ms、p99_ms 及 peaks_ms_at_age 是近期呈现延迟的分布与最长五个间隔。
- 日志不包含游戏画面、标题或按键。不上传。
