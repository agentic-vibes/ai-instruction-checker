# Changelog

## Unreleased

- Fail incomplete configured inputs, report per-profile discovery and support opt-in path coverage, consumer expectations and role pairs.
- Close a code fence only at a matching marker of at least the opening length, and a code span only at a backtick run of the same length. Nested examples no longer report `IMPORT_MISSING` or `CONFLICT`, and a different marker inside a fence no longer hides the imports after it.
- Visit only the files below the literal prefix of a rule path pattern. A project with thousands of files no longer exhausts the step budget on patterns such as `mobile/**`.
- Document how to exclude ignored local directories that exhaust the scan budget.

## 0.1.0

- Resolve nested Claude rules against their own directories and follow authorized rule directory links with cycle checks.
- Add optional token estimates, more precise agent diagnostics and validation of optional fields and denied tools.
- Apply the selected failure threshold to agent listings. Reject paths that escape the requested scan and bound instruction rows.
- Test both outcomes of all 25 rules and document offline comparisons with Codex prompt diagnostics.

## 0.1.0-beta.5

- Add offline Codex and Claude Code resolution, project agent validation and four output formats.
- Support source directory mappings for AI Olympus and explicit, reasoned suppressions.
- Check consumer path examples and per-agent model and tool catalogs.
