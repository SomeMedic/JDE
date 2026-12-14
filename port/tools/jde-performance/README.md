# JDE desktop performance checks

Run one JDE instance at a time. Tests use disposable profiles, a generated extension, isolated user and shared storage, and a scratch document. Each run creates a new JSON Lines report and refuses to replace an existing report. The temporary directory is removed after the process has exited.

## Terminal throughput and responsiveness (27)

`python3 port/tools/jde-performance/run.py /path/to/jde --terminal --report /tmp/jde-terminal.jsonl`

One test window launches two PTYs and measures editor latency before, during and after their simultaneous log streams. Interrupt time starts when the extension sends Ctrl+C and ends on the terminal-close event. Each shell must exit with its own code. The Unix Rust regression `ctrl_c_drains_two_busy_ptys_before_their_exit_codes` separately checks that the final output bytes arrive before each exit code. The slow-consumer and close tests use a deterministic in-memory reader.

## Source Control and Problems (29)

Use the ignored Rust test `jde_large_list_frames` in the app test binary with `--ignored --nocapture --test-threads=1`. It runs the existing GPUI headless fixture with 100, 1,000 and 10,000 rows for each list. The report separates initial model ingestion, scroll median and p95, collapse, expansion, one changed item and the subsequent draw. Scroll frames include input dispatch and draw. Release builds fail when scroll p95 exceeds 16.7 ms. The headless renderer uses NoopTextSystem and skips GPU presentation.
