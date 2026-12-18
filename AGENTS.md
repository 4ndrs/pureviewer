## Agent skills

### Issue tracker

Issues and specifications live in GitHub Issues.
See `docs/agents/issue-tracker.md`.

### Triage labels

Use the default Matt Pocock triage labels.
See `docs/agents/triage-labels.md`.

### Domain docs

This project uses a single bounded context.
See `docs/agents/domain.md`.

## Implementation workflow

- Keep repository guidance in AGENTS.md. Work on one GitHub issue per branch and PR. Include `Closes #N` for the implementation issue in the PR body.
- Deliver a working behavior in each slice. Keep rendering thin and let module boundaries emerge. Avoid unrelated refactoring and unnecessary dependencies.
- Use the Matt Pocock TDD skill for testable behavior. Start with a failing behavior test, implement the smallest passing change, then refactor.
- Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test`. Record manual checks for appearance, input, and platform behavior, including any checks still pending.
- Commit Cargo.lock with application dependency changes. Use Conventional Commits and update documentation alongside behavior changes.
