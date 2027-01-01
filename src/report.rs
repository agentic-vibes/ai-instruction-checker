use super::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
pub const RULES: &[(&str, &str, &str)] = &[
    (
        "CONFIG_INPUT",
        "incomplete",
        "Check the configured directory and its scope",
    ),
    (
        "FILTER_EXPECTATION",
        "warning",
        "Check the rule against the expected consumer path",
    ),
    (
        "ROLE_PAIR",
        "error",
        "Restore the configured counterpart and role document",
    ),
    (
        "SCAN_LIMIT",
        "incomplete",
        "Reduce the scan scope or file size",
    ),
    (
        "UNREADABLE",
        "incomplete",
        "Use a readable UTF-8 regular file",
    ),
    (
        "OUT_OF_SCOPE",
        "incomplete",
        "Keep targets inside explicitly allowed roots",
    ),
    (
        "EMPTY",
        "warning",
        "Add instructions or remove the empty file",
    ),
    (
        "DUPLICATE_CONTENT",
        "warning",
        "Keep a single copy of identical instructions",
    ),
    (
        "CODEX_SHADOWED",
        "warning",
        "Remove the lower priority file or combine instructions",
    ),
    (
        "CODEX_BUDGET",
        "warning",
        "Shorten the chain or raise project_doc_max_bytes",
    ),
    (
        "INSTRUCTION_SIZE",
        "warning",
        "Move optional procedures to skills or path-scoped rules",
    ),
    (
        "CLAUDE_LIMIT",
        "warning",
        "Shorten on-demand instructions and check the omitted suffix",
    ),
    (
        "CLAUDE_STARTUP",
        "warning",
        "Reduce startup context and verify the actual client warning",
    ),
    (
        "CLAUDE_SKIP",
        "warning",
        "Shrink the instruction file below the client skip threshold",
    ),
    ("IMPORT_MISSING", "error", "Repair the local import"),
    ("IMPORT_CYCLE", "error", "Remove a recursive import"),
    ("FRONTMATTER", "error", "Fix the YAML header and delimiters"),
    (
        "PATH_FILTER",
        "error",
        "Use a list of relative glob patterns",
    ),
    (
        "UNMATCHED_FILTER",
        "info",
        "Check the scanned paths and configured consumer examples",
    ),
    (
        "CONFLICT",
        "warning",
        "Reconcile opposite directives in the same scope",
    ),
    ("AGENT_TOML", "error", "Repair TOML syntax"),
    (
        "AGENT_FIELD",
        "error",
        "Supply the required field using a supported type or value",
    ),
    (
        "AGENT_DUPLICATE",
        "error",
        "Choose a unique name in this profile",
    ),
    (
        "TOOL_CONFLICT",
        "error",
        "Remove contradictory tool declarations",
    ),
    (
        "REFERENCE_MISSING",
        "error",
        "Repair the link or configure a source alias",
    ),
    ("DELEGATION_UNKNOWN", "error", "Declare the target agent"),
    (
        "DELEGATION_SELF",
        "error",
        "Remove the direct self reference",
    ),
    ("DELEGATION_CYCLE", "error", "Break the delegation cycle"),
    (
        "UNVERIFIED",
        "info",
        "Verify model or tool availability in the client",
    ),
    ("BROAD_ACCESS", "info", "Review unrestricted access"),
    (
        "ROLE_OVERLAP",
        "info",
        "Differentiate identical role descriptions",
    ),
    ("HANDOFF", "info", "Describe how to return delegated work"),
];
#[derive(Serialize, Default)]
pub struct Report {
    pub version: &'static str,
    pub profiles: &'static str,
    pub assumptions: &'static str,
    pub complete: bool,
    pub instructions: Vec<Selection>,
    pub agents: Vec<Agent>,
    pub findings: Vec<Finding>,
    pub discovery: Vec<Discovery>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub coverage: Vec<Pattern>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub declarations: Vec<Declaration>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unused_suppressions: Option<Vec<usize>>,
}
#[derive(Serialize)]
pub struct Discovery {
    pub profile: &'static str,
    pub partial: bool,
    pub instructions: usize,
    pub agents: usize,
}
#[derive(Serialize)]
pub struct Pattern {
    pub rule: String,
    pub index: usize,
    pub pattern: String,
    pub checkout: bool,
    pub examples: Vec<String>,
    pub target: bool,
}
#[derive(Serialize, Ord, PartialOrd, Eq, PartialEq, Clone)]
pub struct Declaration {
    pub key: &'static str,
    pub agent: String,
    pub identifier: String,
    pub used: bool,
}
#[derive(Serialize)]
pub struct Selection {
    pub profile: &'static str,
    pub path: String,
    pub origin: String,
    pub scope: String,
    pub order: usize,
    pub status: &'static str,
    pub reason: &'static str,
    pub bytes: usize,
    pub included: usize,
    pub characters: Option<usize>,
    pub lines: Option<usize>,
    pub omitted: usize,
    pub load_mode: &'static str,
    pub hygiene: &'static str,
    pub runtime: &'static str,
    pub char_limit: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_tokens: Option<usize>,
}
#[derive(Serialize)]
pub struct Agent {
    pub profile: &'static str,
    pub name: String,
    pub origin: String,
    pub scope: &'static str,
    pub roles: Vec<String>,
}
#[derive(Serialize)]
pub struct Finding {
    pub rule: &'static str,
    pub severity: &'static str,
    pub path: String,
    pub line: usize,
    pub detail: String,
    pub related: Vec<String>,
    pub remediation: &'static str,
    pub fingerprint: String,
}
impl Scan {
    pub(crate) fn label(&self, p: &Path) -> String {
        if let Ok(rel) = p.strip_prefix(&self.root) {
            return if rel.as_os_str().is_empty() {
                ".".into()
            } else {
                rel.to_string_lossy().replace('\\', "/")
            };
        }
        for (i, a) in self.allowed.iter().enumerate() {
            if let Ok(r) = p.strip_prefix(a) {
                return format!("@root{i}/{}", r.to_string_lossy().replace('\\', "/"));
            }
        }
        "<external>".into()
    }
    pub(crate) fn finding(
        &mut self,
        rule: &'static str,
        p: &Path,
        line: usize,
        detail: &str,
        related: Vec<String>,
    ) {
        let (_, severity, remediation) = RULES.iter().find(|r| r.0 == rule).unwrap();
        if *severity == "incomplete" {
            self.report.complete = false
        }
        if self.report.findings.len() > 4096 {
            return;
        }
        if self.report.findings.len() == 4096 && rule != "SCAN_LIMIT" {
            return self.finding("SCAN_LIMIT", &self.root.clone(), 1, "findings", vec![]);
        }
        let path = self.label(p);
        let fingerprint = format!(
            "{:x}",
            Sha256::digest(format!("{rule}|{path}|{line}|{detail}|{related:?}"))
        );
        self.report.findings.push(Finding {
            rule,
            severity,
            path,
            line,
            detail: detail.into(),
            related,
            remediation,
            fingerprint,
        });
    }
    pub(crate) fn select(
        &mut self,
        profile: &'static str,
        p: &Path,
        status: &'static str,
        reason: &'static str,
        bytes: usize,
        included: usize,
    ) {
        let origin = p.canonicalize().unwrap_or_else(|_| p.into());
        let text = self.cache.get(&origin);
        let characters = text.map(|s| s.chars().count());
        let lines = text.map(|s| s.lines().count());
        let mut hygiene = "disabled";
        let mode = match status {
            "initial" => "startup",
            "matched" | "conditional" => "on-demand",
            "truncated" if profile == "codex" => "startup",
            "truncated" => "on-demand",
            _ => "inactive",
        };
        let char_limit = self.config.hygiene.as_ref().and_then(|h| {
            (profile == "claude-code" && mode == "on-demand" && h.direct().is_some())
                .then(|| h.limit())
                .flatten()
        });
        if let (Some(h), Some(n)) = (&self.config.hygiene, lines)
            && mode == "startup"
        {
            hygiene = if bytes > h.warn_bytes || n > h.warn_lines {
                let detail = format!(
                    "{profile} {bytes}/{} bytes, {n}/{} lines",
                    h.warn_bytes, h.warn_lines
                );
                self.finding("INSTRUCTION_SIZE", p, 1, &detail, vec![]);
                "warning"
            } else if bytes > h.target_bytes || n > h.target_lines {
                "above-target"
            } else {
                "target"
            };
        }
        self.report.instructions.push(Selection {
            characters,
            lines,
            omitted: bytes - included,
            load_mode: mode,
            hygiene,
            runtime: "unknown",
            char_limit,
            profile,
            path: self.label(p),
            origin: self.label(&origin),
            scope: self.label(p.parent().unwrap_or(p)),
            order: self.report.instructions.len() + 1,
            status,
            reason,
            bytes,
            included,
            estimated_tokens: None,
        })
    }
}
