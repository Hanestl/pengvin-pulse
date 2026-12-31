# Timing contract · 0.3.0

In each refresh block (≥500 ms), TICK/s counts forward callback transitions divided by their summed wall time, including gaps. ID/s uses the same denominator but sums the positive wrapping ID advances. Repeated IDs do not move the baseline. A backward discontinuity resets the rate block. Neither metric measures Vulkan presents.

COV = valid consecutive intervals inside the most recent N forward ID positions divided by positions observed (up to N). A jump of k costs k positions: k−1 missing IDs and an unusable interval. This ages out even after long menu sessions. Duplicate, backward and unready events are separate. Unready breaks the baseline, not the sample history.

The timing ring keeps N valid intervals. Percentile uses the floor(Nvalid / divisor)-th slowest interval. Slowest mean uses ceil(Nvalid / divisor) intervals and divides that count by their sum in seconds. Divisor is 100 or 1000. Samples below the minimum, paused state or coverage under 90% suppress the corresponding values. Window changes and Ctrl+F9 start a fresh history.

Diagnostics: optional PRE/s counts host pre-upscale callbacks using a separate background timer. Not all render paths use this event. Registration may change the FSR 4 sanitize path; it is off unless explicitly enabled before launch. SDK 0.3.3 does not expose the internal XeFG displayed-frame counter through this callback. Use F3 for displayed FPS.

## Manual comparison

1. Put F3 and Pulse in opposite corners. Leave PRE/s off. Record a minute of steady play, then a menu and a focus switch separately. Compare TICK/s, ID and COV with F3; do not attribute jumps to a particular action without matching timestamps.
2. Return to play and check that COV recovers as new intervals enter. Change the ring length then toggle the method. Only resizing should reset the ring.
3. Check visibility, Ctrl+F9, the °C glyph, opacity, scaling and MEM. Compare with XeFG off/on. No in-game v0.3.0 validation is implied by offline tests.
