# JDE desktop performance checks

Run one JDE instance at a time. Tests use disposable profiles, a generated extension, isolated user and shared storage, and a scratch document. Each run creates a new JSON Lines report and refuses to replace an existing report. The temporary directory is removed after the process has exited.

## Terminal throughput and responsiveness (27)

`python3 port/tools/jde-performance/run.py /path/to/jde --terminal --report /tmp/jde-terminal.jsonl`

One test window launches two PTYs and measures editor latency before, during and after their simultaneous log streams. Interrupt time starts when the extension sends Ctrl+C and ends on the terminal-close event. Each shell must exit with its own code. The Unix Rust regression `ctrl_c_drains_two_busy_ptys_before_their_exit_codes` separately checks that the final output bytes arrive before each exit code. The slow-consumer and close tests use a deterministic in-memory reader.

## Source Control and Problems (29)

Use the ignored Rust test `jde_large_list_frames` in the app test binary with `--ignored --nocapture --test-threads=1`. It runs the existing GPUI headless fixture with 100, 1,000 and 10,000 rows for each list. The report separates initial model ingestion, scroll median and p95, collapse, expansion, one changed item and the subsequent draw. Scroll frames include input dispatch and draw. Release builds fail when scroll p95 exceeds 16.7 ms. The headless renderer uses NoopTextSystem and skips GPU presentation.

## Mission search in macOS WebKit

`node port/tools/jde-performance/mission-search.cjs --rounds 10 --repeats 3 --report /tmp/jde-mission-search.json`

Run on an unlocked Mac with Node.js, Git and the macOS Swift toolchain. Leave the single 1152 × 720 WebKit window in front. The run uses generated data and an ephemeral browser session. It exits automatically and refuses to replace an existing report. Use `--check` to assemble and parse both panels without opening a window. Use `--base <revision>` to pin a trusted baseline after committing changes.

Each round alternates the order of the working copy and the baseline from `HEAD` at 1,000, 5,000 and 10,000 tasks. Only `modules/mission/ui/model.js` varies. Each sample starts with a fresh document, the working tree's Mission panel, Russian translations and a synthetic snapshot delivered in UTF-8 chunks. Every 25th description exceeds 1,000 characters. The first nonempty query exercises a cold search index. Each repeat follows a disjoint query. The probe also checks an empty result and types the query one Cyrillic character at a time. It checks the Russian count, order of up to 80 rendered IDs and a hit test on the first result before accepting the run.

The JSON retains raw timings and reports the median, nearest-rank p95 and maximum in milliseconds. Use at least 20 rounds for a cold-search p95 distinct from the maximum. `setupMs` runs from the first snapshot chunk to the search list after fonts load. `domMs` runs from simulated input to the first animation callback following Mission's result update. `nextFrameMs` ends at the next callback after a paint opportunity. Compare `frameGapMs` with the same window's `idleGapMs`. These measurements cover the WebKit panel and exclude physical display presentation, native keyboard input, Rust host IPC and JDE startup.
