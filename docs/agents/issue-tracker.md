# GitHub Issues

Track specifications and feature work in GitHub Issues with the `gh` CLI.
Verify that `gh repo view --json nameWithOwner` points to `4ndrs/pureviewer` before publishing.

- Find work with `gh issue list --state open` and read the full discussion with `gh issue view <number> --json number,title,body,labels,comments`.
- Publish a specification with `gh issue create --title "..." --body-file -`. Give each feature its own issue with acceptance criteria.
- Link features to their parent with `--parent <number>` on creation. If unavailable, add `Part of #<number>` to the child and link it in the parent's task list.
- Record prerequisites with `--blocked-by <number>` on creation. If unavailable, list blockers at the top of the issue body. Start work once all blockers are closed.
- Update labels with `gh issue edit <number> --add-label ... --remove-label ...`. See [triage labels](triage-labels.md).
- Record the resolution with `gh issue comment <number> --body "..."` before running `gh issue close <number>`.

**PRs as a request surface: no.**
