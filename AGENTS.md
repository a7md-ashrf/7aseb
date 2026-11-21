## Skills
Project skills live in .opencode/skills/. Load them with the skill tool:
- smart-agent-workflow: use for every non-trivial task (plan, implement, verify, review diff).
- token-economy: use on every task; search before reading, filter command output, keep replies short.
- desktop-ui-testing: use whenever views/components change or a UI bug is reported.
Always record new conventions and commands here, and decisions and remaining work in TASKS.md.

## Verification & Gotchas
- `src/main.rs:1` has `#![allow(dead_code, unused, unreachable_code)]`; run `cargo clippy -q -- --force-warn dead_code --force-warn unused --force-warn unreachable_code` to surface real dead code and unused items.
- For `VirtualDom` component render tests (Rung 3), do not call `AppState::new()` directly (it panics if the `GLOBAL` `OnceLock<Services>` singleton is uninitialized); provide a manually constructed `AppState` via `use_context_provider`.
- Full logical, loophole, conflict, and empirical test audit is documented in `docs/MissLogical.md`.
