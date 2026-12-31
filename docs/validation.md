# 0.7.0 显示反馈与绘制检查

1. 先开启 XeFG，分别在 F3 开、关状态下游玩至少半分钟。对比圆括号而不是方括号，检查主数字清晰度与 `1%` 一行间距。不要根据倍率预期两个数严格相等。
2. 关闭帧生成、进入菜单或切出，确认括号隐藏。回到游戏后等待新的半秒窗口。没有兼容共享记录时，基础速率、低帧和硬件仍可独立使用。
3. 本机日志的 feedback 指示读数状态；fb_frames、fb_generated 和 fb_confirmed 分别是窗口内基础、生成及确认数，除以 fb_ms 对应的秒数得各自速率。shown 为后台结果，draw_shown 为绘制端最近一次取值，需要结合 draw_age_ms。timeline 在低帧之后附加确认显示速率。perf6 是宿主记录时间戳的六秒对照；flags 为宿主状态，fb_resets 为反馈窗口中断次数。
4. 仅以只读方式使用本进程已有的性能记录。读取失败、格式变化、出现多个不同来源、计数饱和、时间戳异常时不补造显示数字。此接口并非稳定 SDK；若未激活性能历史，不会自动修改用户的诊断偏好。

## 0.6.0 实机检查与本地日志

1. 保持本地诊断日志开启，不需要启用超分前探针。与 F3 对照时，让游戏先运行 30 秒；正常行驶、截屏、切出，最后正常退出。
2. 按 session 区分启动批次；按 seq 排序。核对 source=present、processed 持续增长、queue_lost=0。核对 draw_source、draw_value、draw_low 和 draw_age_ms，确认绘制端最近一次拿到的结果，不能把它当成屏幕反馈。
3. 对比 F3 基础帧与 present6_rate、present6_mean。F3 的生成后数字不是比较目标。1024 窗口和六秒统计差异属于预期，需单独比较。
4. Ctrl+F8 只隐藏；Ctrl+F9 和修改窗口长度重置两个采样窗口。切出暂停，恢复后先建立新基准。强制结束进程不保证有 shutdown 记录。

## 字段

- event：start、transition、sample、focus_out、shutdown。t_ms 是启动后的单调时间，delay_ms 是写入延迟。timeline 按半秒记录时间、来源、速率、1% Low。
- source / reason：present 为优先来源，script 为回退，none 为不可用。no_present 表示本段暂无时间戳，不等同于注册失败；warming 等待速率，present_stale 表示时间戳已过期。hud_rate 和 hud_low 是采样时刻面板算法的值。
- calls 是提供器总调用数，skipped 为非活跃状态或无效尺寸，queue_lost 为无法入队的次数，discarded 为已过期的旧代数据，processed 为已处理时间戳，breaks 为序号、时间或尺寸断点。extent 为回调给出的输出尺寸。
- present_n / present_total：本窗口样本数与累计有效间隔；present_rate / present_low：呈现速率与所选窗口低帧，需结合 present_age_ms 和 source 判断新鲜度。
- present6、six、host、draw 分别代表呈现线程、脚本、宿主脚本时长、异步图层绘制。每组含六秒样本数、平均速率、慢帧平均、分位速率及最大间隔。tick、ring、ring_low、coverage、gaps、missed 等字段仅代表脚本。
- p50_ms、p95_ms、p99_ms 为近期呈现间隔，over33、over50 是超过约 33.33 和达到 50 毫秒的次数。peaks_ms_at_age 记录最长五个间隔的毫秒数与距快照的毫秒数。focus_out 为切出前最后一次发布的快照，不额外重构已过期的尖峰。
- 不记录画面、输入内容或窗口标题。仅后台写入两个各 512 KiB 的文件；关闭后不写新记录，未写的摘要不保留。
