# Changelog

## 0.1.0

- Resolve nested Claude rules against their own directories and follow authorized rule directory links with cycle checks.
- Add optional token estimates, more precise agent diagnostics and validation of optional fields and denied tools.
- Apply the selected failure threshold to agent listings. Reject paths that escape the requested scan and bound instruction rows.
- Test both outcomes of all 25 rules and document offline comparisons with Codex prompt diagnostics.

## 0.1.0-beta.5

- Add offline Codex and Claude Code resolution, project agent validation and four output formats.
- Support source directory mappings for AI Olympus and explicit, reasoned suppressions.
- Check consumer path examples and per-agent model and tool catalogs.
