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
- In both views, keep the position, Snapshot, refresh and loaded sorting progress together at the top left. Show File Info (`i`) controls this area and the image details below. Hiding it must leave work running, discovery counts visible, and actionable errors and command confirmations available.
- Keep font fallback shared across the UI. For text rendering changes, verify glyph coverage in a fresh rendered frame with File Info off and preserve menu symbols and mixed-script alignment.
- Commit Cargo.lock with application dependency changes. Use Conventional Commits and update documentation alongside behavior changes.

## Manual testing

- Run PR jobs only for owner-authored branches in this repository. Review external PRs manually and keep fork workflow approval required for all external contributors. Pushes to main still run Rust CI.
- Once local formatting, strict Clippy, tests and relevant local checks pass for the signed PR head, mark the PR ready, record pending desktop checks and add needs-testing. Start [manual testing](docs/manual-testing.md) immediately while CI runs in the background. Report pending jobs and investigate failures promptly.
- Keep Linux and macOS Rust checks on eligible PRs. Run both DMG builds for [packaging changes and full release checks](docs/install.md). Never merge before all applicable CI checks pass for the current head.
- The owner applies tested after manual verification or changes-requested for revisions. The approval workflow records the tested SHA and clears tested on updates. Match the current SHA to the owner event and workflow record before merging on explicit instruction. Reapply tested after retesting a new revision.

## Releases

- Before preparing, tagging or resuming a release, follow [Release assets](docs/install.md#release-assets) and [Owner publication](docs/install.md#owner-publication). CI produces ad hoc review builds. Never publish those DMGs directly.
- On a trusted Mac, use [scripts/distribute.py](scripts/distribute.py) to verify the signed tag and Rust CI inputs. Sign the apps and DMGs for both architectures with Developer ID. With approval for Apple submission, notarize and staple both DMGs. Stop if Gatekeeper rejects either image or its app.
- Complete the [macOS release checks](docs/manual-testing.md#signed-macos-release-images) on the verified draft before publication. Verify all public downloads against the final manifest before updating packages. Keep signing configuration and credentials outside the repository.

## Documentation conventions

- Keep `README.md` focused on what PureViewer does, supported platforms, a quick start, and links to detailed guides.
- Update [installation](docs/install.md) for build, dependency, and desktop setup changes. Update [usage](docs/usage.md) for user workflows, controls, and preferences.
- Keep stable implementation details and platform limitations in [technical notes](docs/technical-notes.md). Verify documented behavior against the code, tests, and current platform requirements.
- Put repeatable desktop procedures and expected outcomes in [manual testing](docs/manual-testing.md). Record the tested SHA, environment, results, and pending checks in the relevant GitHub issue or PR.
- Keep each detailed instruction or limitation in one place and link to it from summaries. Use relative links for repository files and check them when moving content.
