# Measurement contract

The rate divides accepted script intervals by their summed duration, refreshed every 500 ms of accepted time. A missing frame ID suppresses the ambiguous interval, not the whole ring. Do not interpret this as present timing or assume missed intervals were smooth. Duplicates and backward IDs are counted; only a manual clear or at least 10 s without ready callbacks starts a new window. Temporary not-ready episodes break the timing baseline.

COV = accepted / (accepted + forward gaps + missing IDs + invalid durations) since reset. Duplicates, backward jumps and unready episodes are tracked separately, not estimated. This is a data-quality diagnostic, not display frame coverage. The n-th slowest boundary uses floor(N/100) or floor(N/1000); at 1,024 samples the latter is a single worst interval.

## In-game checks

1. Enable Diagnostics. Play for a minute at a steady pace. The count should reach 1,024 and stay full across short gaps. Check GAP, NR, R and LOG.
2. Use Ctrl+F9 and verify `manual`. Pause for more than 10 s without ready callbacks and check `idle10s` on return. Ctrl+F8 changes visibility only.
3. Compare with F3 using different corners. Repeat with XeFG off/on. Never infer generated frames by multiplying the tick rate.
4. Check the five RPM channels against Linux sensors and test the local logging toggle. No v0.2.0 in-game measurements are implied by the offline tests.
