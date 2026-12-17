# Vitalstatistix Coding Rulebook

Standing rules for Stix code. Keep it readable, predictable, and easy to change.

Priority: readable and small. The design in `docs/PLAN.md` wins if style and behaviour ever conflict.

## 1. Tooling

- `cargo fmt` and `cargo clippy --all-targets -- -D warnings` before every commit once the project has code.
- `rustfmt.toml` with `max_width = 120`.
- MSRV follows whatever ratatui needs at the time we pin it. Document it in the README.
- Prefer `#[expect(...)]` with a short comment over `#[allow(...)]`.

## 2. Structure

Keep it flat while the project is small.

```
src/
  main.rs          # thin: args, setup, run the TUI
  error.rs         # shared errors (when needed)
  status.rs        # parse vitals, decide fresh/stale/offline, find problems
  tui.rs           # ratatui screens
```

- Domain logic (parsing, age rules, what counts as broken) lives outside the TUI and can be tested without a terminal.
- The TUI only renders state and sends events.
- No multi-crate workspace until there is a real reason.
- Collector and install scripts stay plain bash. They live under `scripts/`.

## 3. Naming

Official Rust style:

- Types: `UpperCamelCase`
- Functions, modules, variables: `snake_case`
- Constants: `SCREAMING_SNAKE_CASE`
- No `get_` on getters.
- Prefer enums over boolean flags that are unclear at the call site.

## 4. Errors

- Standard library only. No `anyhow` / `thiserror` unless the project grows enough to need them.
- Prefer `?`.
- `unwrap` / `expect` only in tests or true invariants (message states the invariant).
- Never panic on missing files, bad vitals, or scp failure. Show it as a problem instead.
- Context at the boundaries (scp, file reads).

## 5. Ownership

- Borrow (`&str`, `&Path`) when you do not need to store the value.
- Own when you store it.
- Do not clone just to silence the borrow checker.

## 6. Documentation

- Module docs (`//!`) on anything non-trivial: what it does and the important invariants.
- Comments explain why, not what.
- No history or dates in comments.

## 7. Testing

- Unit tests next to the code.
- Test the age rules, the "what is broken" logic, and vitals parsing. Those are the contracts.
- Prefer one test that would have caught a real bug over broad happy-path coverage.
- No fixed sleeps.

## 8. Changes

- Update `docs/PLAN.md` in the same commit if observable behaviour changes.
- Formatting, refactoring, and features in separate commits.
- When you would copy a helper a second time, extract it.

## 9. Logging & output

- Operator-facing messages go through the TUI, not raw `println!` in library code.
- Collector scripts may write to stderr on failure; they stay quiet on success (cron).

## 10. External commands

- Transfers are scp only. No rsync.
- The client shells out to `scp` (and nothing else if we can avoid it).
- The collector shells out to `scp` to push its vitals file.
- Single shared `vitals` user on the hub. Overwrite is always possible because that user owns the files.
- Validate paths before passing them.
- Treat scp and file content as untrusted.
- `LC_ALL=C` if we ever parse command output.
- No shell metacharacters in constructed commands.

## 11. Dependencies

- Ratatui (and its crossterm backend) is the expected dependency.
- Add anything else only when it clearly earns its place.
- Pin in `Cargo.lock`.

## 12. Files

- Vitals files are plain `key=value` text. Write to a temp file then rename on the collector side.
- Client treats every file in the scp’d folder as a server. No extra inventory.

## 13. TUI look and feel

Copied from magvault where it fits:

- Keyboard first. Shared keys:
  - Esc — back
  - q — quit (only on the main screen)
  - ↑↓ — move
  - Enter / d — detail
  - r — refresh
  - i — IP submenu
  - ? / F1 — help
- One main screen (problems only) and one submenu (all servers + IPs).
- Colours: green = fresh/ok, yellow = stale/warning, red = offline/broken. Keep it sparse.
- Status always visible at the top (hub reachable or not, last scp time).
- No mouse required.
- Help line at the bottom of every screen.

## 14. Size

- Functions under ~60 lines where practical.
- Split files that grow past a few hundred lines.

## 15. Checklist

- [ ] `cargo fmt` and `clippy -D warnings` clean
- [ ] Age rules and problem detection covered by tests
- [ ] No new `unwrap` outside tests/invariants
- [ ] `docs/PLAN.md` updated if behaviour changed
- [ ] Collector still uses only ordinary OS tools
- [ ] scp only, single shared vitals user
