# Timing probe / 采样验证

## Contract

Only consecutive, player-ready script callbacks count. Intervals use the monotonic clock at the mod callback, so script scheduling can affect results. Ignore duplicate IDs; clear on a skipped ID, zero interval, pause of at least 2 s or loss of readiness. Counter wrap from `u32::MAX` to zero is continuous.

For N ≥ 100, take the floor(N / 100)-th slowest interval (one-based) and divide one second by that interval. This is a tick-rate percentile, not the mean of the slowest 1% or an assertion of RTSS parity. The 1,024-slot history and refresh calculation run on the script side; drawing only reads the most recent snapshot.

## Manual comparison — pending / 待实机验证

1. 在同一存档与场景下，先关闭 XeFG，打开 F3 的 FPS 档位。等待窗口填满，记录 30 秒的 TICK/s 和 F3 基础 FPS，观察连续移动、静止和暂停恢复。
2. 再开启 XeFG 重复对照，分开记录 F3 的基础、显示和生成计数；没有输出时记为不可用。不要把补帧结果用固定倍率推算。
3. 若样本数反复归零，检查脚本回调是否跳号。即使均值接近，也不能据此认定慢帧边界等于呈现帧统计。F3 的 6 秒慢帧均值与本模组的分位数本来就不同。
4. 分别禁用和启用模组做同场景开销对照。确认 Ctrl+F8 和停用模组有效，再决定下一版的采样来源。

No live game or display-frame measurements are implied by the offline tests.
