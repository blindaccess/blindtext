# Cost of filtering a discarded event

Measured on 2026-12-14 on Debian VM 201 at the reference allocation:
four vCPUs, a CPU limit of 2, affinity 0-7, on an Intel Core i5-1240P.
The VM returned to eight cores and no limit afterwards.

`crates/infrastructure_atspi/tests/discard_cost.rs` times the recorded
GTK4, Firefox and Chromium focus signals against a mirror that does not
know their sender, so `must_decode` discards each one. It runs 2,000
batches of 1,000 events after a warm-up and reports nanoseconds per
event. Run it with `BLINDTEXT_MEASURE_DISCARD=1 cargo test --release -p
infrastructure_atspi --test discard_cost -- --nocapture`; without the
variable the gate runs a two-batch check. The measured binary predates
that switch and ran the same loop as an ignored test. Its SHA-256 is
`70e0c70f9b0e509e8e29e4d49536e5ff972daaacfaf9affdacf13300dd18196e`.
Three runs agree within a few nanoseconds at p50. Raw runs.

Median of the three runs, p50 and p99 in nanoseconds per event:

- Firefox and Chromium (184 bytes): header 134 and 144; header plus
  discard 150 and 157; header plus the whole body 172 and 188 to 201.
- GTK4 (232 bytes): header 179 and 195; header plus discard 195 and 203;
  header plus the whole body 222 and 234.

The filter itself costs about 16 ns on top of reading the header. It
saves 22 to 27 ns against walking the body. Header validation is about
90 percent of the cost of a discarded event, so a faster discard would
have to check the sender before validating the whole header. At 150 ns,
a storm of 10,000 discarded events costs 1.5 ms of bus thread time.
This credits `f02.033`.
