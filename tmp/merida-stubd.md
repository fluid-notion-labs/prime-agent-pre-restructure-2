# merida-stubd notes

Headless only. The windowed/relay stub mode was dropped (PA_MERIDA_SOCKET, runner stub options, send_busy tags, stub-map.json removed).

- `pa-merida-stubd --script F --socket S --log L` (crates/pa-merida/src/bin/stubd.rs): hello, list, attach, get_rlm_children, prompt replies, scripted events (`after_attach` / `after_prompt`, `delay_ms`), JSONL log of every frame.
- Scripts: crates/pa-merida/fixtures/stubd/{busy-reject,turn-error,error-then-ok}.json. New scenario = new script file.
- Tests: crates/pa-merida/tests/a11y_headless.rs, 3 stub tests. Each spawns the stub, connects the real wiring::launch, drives real MeridaApp in gpui test-support. No display, no relay.
- Run: CARGO_TARGET_DIR=<dir> cargo test -p pa-merida --test a11y_headless
- Not done: other scenarios (early_input, tasklist_detail, send_busy queued, attach_busy) on the stub; seams (PA_MERIDA_SLOW_ATTACH_MS etc.) kept.
