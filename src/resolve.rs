use super::*;
use globset::GlobBuilder;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

pub(super) fn header(text: &str) -> Result<(Value, &str), usize> {
    let mut lines = text.split_inclusive('\n');
    if lines.next().map(str::trim) != Some("---") {
        return Err(1);
    }
    let start = text.len() - lines.clone().map(str::len).sum::<usize>();
    let mut end = start;
    for line in lines {
        if line.trim() == "---" {
            let data: Value = serde_yaml::from_str(&text[start..end])
                .map_err(|e| e.location().map_or(1, |l| l.line() + 1))?;
            if !data.is_object() {
                return Err(2);
            }
            return Ok((data, &text[end + line.len()..]));
        }
        end += line.len();
    }
    Err(1)
}
/// Reports whether a line belongs to a fenced block. Only a run of the same marker that is at
/// least as long as the opening one closes the block, so a longer fence can quote a shorter one.
fn fenced(line: &str, open: &mut Option<(char, usize)>) -> bool {
    let line = line.trim();
    let marker = line.chars().next().filter(|c| matches!(c, '`' | '~'));
    let run = marker.map_or(0, |m| line.chars().take_while(|c| *c == m).count());
    let rest = &line[run..];
    match (*open, marker) {
        (Some((m, n)), _) => {
            if marker == Some(m) && run >= n && rest.is_empty() {
                *open = None
            }
            true
        }
        (None, Some(m)) if run >= 3 && !(m == '`' && rest.contains('`')) => {
            *open = Some((m, run));
            true
        }
        _ => false,
    }
}
/// Returns the parts of a line outside code spans. A span ends at a backtick run as long as the
/// one that opened it. `open` carries the length of an unclosed run to the next line.
fn outside_spans<'a>(mut line: &'a str, open: &mut usize) -> Vec<&'a str> {
    let mut parts = vec![];
    loop {
        let end = line.find('`').unwrap_or(line.len());
        if *open == 0 {
            parts.push(&line[..end])
        }
        line = &line[end..];
        if line.is_empty() {
            return parts;
        }
        let run = line.bytes().take_while(|b| *b == b'`').count();
        if *open == 0 {
            *open = run
        } else if *open == run {
            *open = 0
        }
        line = &line[run..];
    }
}
#[derive(Default)]
struct Context {
    seen: BTreeSet<PathBuf>,
    stack: Vec<PathBuf>,
    content: BTreeMap<Arc<str>, String>,
    directives: BTreeMap<(PathBuf, String), (bool, String)>,
}
impl Scan {
    pub(super) fn codex(&mut self) {
        let boundary = self
            .cwd
            .ancestors()
            .take_while(|d| d.starts_with(&self.root))
            .find(|d| d.join(".git").exists())
            .unwrap_or(&self.cwd)
            .to_owned();
        let mut names = vec!["AGENTS.override.md".to_string(), "AGENTS.md".into()];
        names.extend(self.config.project_doc_fallback_filenames.clone());
        let mut unique = BTreeSet::new();
        names.retain(|name| unique.insert(name.clone()));
        let mut budget = self.config.project_doc_max_bytes.unwrap_or(32768);
        let mut context = Context::default();
        let mut dirs = self.dirs.clone();
        dirs.extend(self.user.clone());
        for d in self.user.clone().into_iter().chain(
            dirs.into_iter()
                .filter(|d| Some(d) != self.user.as_ref())
                .collect::<Vec<_>>(),
        ) {
            let global = self.user.as_ref() == Some(&d);
            let mut winner: Option<PathBuf> = None;
            for name in &names {
                if names.len() > 2 && !self.step() {
                    return;
                }
                let p = d.join(name);
                if !self.files.contains(&p) && !(global && p.exists()) {
                    continue;
                }
                let Some(text) = self.load(&p) else { continue };
                let n = text.len();
                let (status, reason, count) = if !global && !d.starts_with(&boundary) {
                    ("excluded", "outside Git boundary or no Git root", 0)
                } else if !global && !self.cwd.starts_with(&d) {
                    ("excluded", "outside startup chain", 0)
                } else if text.trim().is_empty() {
                    self.finding("EMPTY", &p, 1, "", vec![]);
                    ("skipped", "empty", 0)
                } else if let Some(first) = &winner {
                    self.finding("CODEX_SHADOWED", &p, 1, "", vec![self.label(first)]);
                    ("shadowed", "higher priority file", 0)
                } else {
                    winner = Some(p.as_path().to_owned());
                    let count = if global { n } else { n.min(budget) };
                    if !global {
                        budget -= count
                    }
                    if count < n {
                        self.finding(
                            "CODEX_BUDGET",
                            &p,
                            1,
                            &format!(
                                "{n} bytes, {count} available in {} byte project budget",
                                self.config.project_doc_max_bytes.unwrap_or(32768)
                            ),
                            vec![],
                        );
                        (
                            if count == 0 { "excluded" } else { "truncated" },
                            "combined byte limit",
                            count,
                        )
                    } else {
                        let first = context
                            .seen
                            .insert(p.canonicalize().unwrap_or_else(|_| p.clone()));
                        if first {
                            self.quality(&p, &text, &mut context);
                        }
                        (
                            "initial",
                            if !first {
                                "startup chain repeats a cached target"
                            } else if global {
                                "explicit user directory"
                            } else {
                                "startup chain"
                            },
                            n,
                        )
                    }
                };
                self.select("codex", &p, status, reason, n, count);
            }
        }
        for p in self
            .files
            .iter()
            .filter(|p| {
                p.starts_with(self.root.join(".codex/rules"))
                    && p.extension().is_some_and(|x| x == "md")
            })
            .cloned()
            .collect::<Vec<_>>()
        {
            if let Some(t) = self.load(&p) {
                self.select(
                    "codex",
                    &p,
                    "project-defined",
                    "requires project instructions",
                    t.len(),
                    0,
                )
            }
        }
    }
    fn quality(&mut self, p: &Path, t: &Arc<str>, ctx: &mut Context) {
        if let Some(first) = ctx.content.insert(t.clone(), self.label(p)) {
            self.finding("DUPLICATE_CONTENT", p, 1, "", vec![first])
        }
        let mut fence = None;
        for (i, line) in t.lines().enumerate() {
            if fenced(line, &mut fence) {
                continue;
            }
            let line = line.trim().trim_start_matches("- ");
            let (negative, key) = if let Some(s) = line.strip_prefix("Always ") {
                (false, s)
            } else if let Some(s) = line.strip_prefix("Never ") {
                (true, s)
            } else {
                continue;
            };
            if key.is_empty() {
                continue;
            }
            if let Some((prev, location)) = ctx.directives.insert(
                (p.parent().unwrap().into(), key.into()),
                (negative, format!("{}:{}", self.label(p), i + 1)),
            ) && prev != negative
            {
                self.finding(
                    "CONFLICT",
                    p,
                    i + 1,
                    "same directory, later directive in scan order, runtime precedence unverified",
                    vec![location],
                )
            }
        }
    }
    pub(super) fn claude(&mut self) {
        let mode = self
            .config
            .instruction_files
            .as_deref()
            .unwrap_or("claude-md-or-agents-md")
            .to_owned();
        let names = ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"];
        let any = self
            .cwd
            .ancestors()
            .any(|d| names.iter().any(|n| self.files.contains(&d.join(n))));
        let agents =
            mode == "claude-md-and-agents-md" || (!any && mode == "claude-md-or-agents-md");
        let mut ctx = Context::default();
        if let Some(user) = &self.user {
            let p = user.join("CLAUDE.md");
            if p.exists() && mode != "managed-only" {
                self.visit(&p, "initial", "explicit user directory", &mut ctx)
            }
        }
        let rules = self
            .root
            .join(self.config.rules.as_deref().unwrap_or(".claude/rules"));
        let mut items = vec![];
        for d in &self.dirs {
            if d.ends_with(".claude") {
                continue;
            }
            for n in names.into_iter().chain(["AGENTS.md"]) {
                let p = d.join(n);
                if self.files.contains(&p) {
                    items.push((d.clone(), p, n == "AGENTS.md", false))
                }
            }
        }
        for p in &self.files {
            if p.extension().is_none_or(|e| e != "md") {
                continue;
            }
            if p.starts_with(&rules) {
                items.push((self.root.clone(), p.clone(), false, true))
            } else if self.config.rules.is_none()
                && let Some(base) = p.ancestors().skip(1).find(|a| a.ends_with(".claude/rules"))
                && let Some(dir) = base.ancestors().nth(2)
                && dir.starts_with(&self.root)
            {
                items.push((dir.into(), p.clone(), false, true))
            }
        }
        items.sort_by(|a, b| a.0.cmp(&b.0));
        for (dir, p, is_agent, rule) in items {
            let direct = self
                .config
                .hygiene
                .as_ref()
                .map_or(Some(true), Hygiene::direct);
            let (status, reason) = if is_agent && agents && direct.is_none() {
                ("unknown", "unverified Claude version")
            } else if is_agent && direct == Some(false) {
                ("excluded", "before Claude Code 2.1.277")
            } else if mode == "managed-only" || is_agent && !agents {
                ("excluded", "instructionFiles setting")
            } else if rule {
                match self.filter(&p, &dir) {
                    ("initial", _) if !self.cwd.starts_with(&dir) => {
                        if self.target.as_ref().is_some_and(|t| t.starts_with(&dir)) {
                            ("matched", "nested rule")
                        } else {
                            ("conditional", "nested rule")
                        }
                    }
                    result => result,
                }
            } else if self.cwd.starts_with(&dir) {
                ("initial", "ancestor")
            } else if self.target.as_ref().is_some_and(|t| t.starts_with(&dir)) {
                ("matched", "nested target")
            } else {
                ("conditional", "nested directory")
            };
            self.visit(&p, status, reason, &mut ctx)
        }
    }
    fn filter(&mut self, p: &Path, base: &Path) -> (&'static str, &'static str) {
        let Some(t) = self.load(p) else {
            return ("skipped", "unreadable");
        };
        if t.lines().next().map(str::trim) != Some("---") {
            return ("initial", "unfiltered rule");
        }
        let data = match header(&t) {
            Ok((v, _)) => v,
            Err(line) => {
                self.finding("FRONTMATTER", p, line, "", vec![]);
                return ("skipped", "invalid header");
            }
        };
        let Some(paths) = data.get("paths") else {
            return ("initial", "unfiltered rule");
        };
        let mut matched = false;
        let mut exists = false;
        let mut example = false;
        let label = self.label(p);
        let expectations = self.expected.remove(&label).unwrap_or_default();
        let mut outcomes = vec![false; expectations.len()];
        if let Some(list) = paths.as_array().filter(|l| !l.is_empty()) {
            for (index, v) in list.iter().enumerate() {
                if !self.step() {
                    return ("skipped", "work limit");
                }
                let Some((start, g)) = v
                    .as_str()
                    .filter(|s| !s.trim().is_empty() && local(Path::new(s)) && s.len() < 1024)
                    .map(|s| self.mapped(s, base))
                    .and_then(|pattern| {
                        let g = GlobBuilder::new(&self.label(&pattern))
                            .literal_separator(true)
                            .build()
                            .ok()?;
                        Some((self.literal_prefix(&pattern), g))
                    })
                else {
                    return self.bad_filter(p);
                };
                let m = g.compile_matcher();
                for (e, outcome) in expectations.iter().zip(&mut outcomes) {
                    if !self.step() {
                        return ("skipped", "work limit");
                    }
                    *outcome |= m.is_match(&e.path);
                }
                let mut examples = vec![];
                if self.coverage || !example && !exists {
                    for path in &self.config.filter_examples {
                        if self.work <= 1 {
                            self.step();
                            return ("skipped", "work limit");
                        }
                        self.work -= 1;
                        if m.is_match(path) {
                            example = true;
                            if !self.coverage {
                                break;
                            }
                            if self.processed < path.len() {
                                self.finding("SCAN_LIMIT", p, 1, "coverage bytes", vec![]);
                                self.work = 0;
                                return ("skipped", "coverage limit");
                            }
                            self.processed -= path.len();
                            examples.push(path.clone());
                        }
                    }
                }
                let target = self
                    .target
                    .as_ref()
                    .is_some_and(|t| m.is_match(self.label(t)));
                matched |= target;
                let mut checkout = false;
                if self.coverage || !exists {
                    // Paths sort by component, so files below the literal prefix are contiguous.
                    for file in self
                        .files
                        .range(start.clone()..)
                        .take_while(|f| f.starts_with(&start))
                    {
                        if self.work <= 1 {
                            break;
                        }
                        self.work -= 1;
                        if m.is_match(self.label(file)) {
                            exists = true;
                            checkout = true;
                            break;
                        }
                    }
                    if self.work <= 1 {
                        self.step();
                        return ("skipped", "work limit");
                    }
                }
                if self.coverage {
                    if self.report.coverage.len() >= 8192 {
                        self.finding("SCAN_LIMIT", p, 1, "coverage rows", vec![]);
                        self.work = 0;
                        return ("skipped", "coverage limit");
                    }
                    self.report.coverage.push(Pattern {
                        rule: label.clone(),
                        index,
                        pattern: v.as_str().unwrap().into(),
                        checkout,
                        examples,
                        target,
                    });
                }
            }
        } else {
            return self.bad_filter(p);
        }
        for (e, outcome) in expectations.iter().zip(outcomes) {
            if outcome != e.matches {
                self.finding(
                    "FILTER_EXPECTATION",
                    p,
                    2,
                    &format!("{} expected match={} actual={outcome}", e.path, e.matches),
                    vec![],
                );
            }
        }
        if !exists && !example {
            self.finding("UNMATCHED_FILTER", p, 2, "paths", vec![])
        }
        if matched {
            ("matched", "path filter")
        } else if example && !exists {
            (
                "conditional",
                "path filter matches a configured example only",
            )
        } else {
            ("conditional", "path filter")
        }
    }
    /// Path up to the first component below the root that contains pattern syntax.
    fn literal_prefix(&self, pattern: &Path) -> PathBuf {
        // The root is never a pattern, although `\\?\` or `[x]` in it looks like one.
        let relative = pattern.strip_prefix(&self.root).unwrap_or(pattern);
        self.root.join(
            relative
                .components()
                .take_while(|c| {
                    !c.as_os_str()
                        .to_string_lossy()
                        .contains(['*', '?', '[', ']', '{', '}', '\\'])
                })
                .collect::<PathBuf>(),
        )
    }
    fn bad_filter(&mut self, p: &Path) -> (&'static str, &'static str) {
        self.finding("PATH_FILTER", p, 2, "paths", vec![]);
        ("skipped", "invalid filter")
    }
    fn visit(&mut self, p: &Path, status: &'static str, reason: &'static str, ctx: &mut Context) {
        static IMPORT: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?:^|\s)@([\w./~@+-]+)").unwrap());
        if ctx.stack.len() > 5 {
            self.finding("SCAN_LIMIT", p, 1, "import depth", vec![]);
            return;
        }
        if self
            .config
            .hygiene
            .as_ref()
            .is_some_and(|h| h.direct().is_some())
            && p.file_name().is_some_and(|s| s == "CLAUDE.md")
            && let Ok(real) = self.safe(p)
            && let Ok(meta) = real.metadata()
            && meta.len() > 4194304
        {
            self.finding(
                "CLAUDE_SKIP",
                p,
                1,
                &format!("{} bytes exceeds 4194304", meta.len()),
                vec![],
            );
            self.select(
                "claude-code",
                p,
                "skipped",
                "over 4 MiB",
                meta.len() as usize,
                0,
            );
            return;
        }
        let Some(text) = self.load(p) else { return };
        let real = p.canonicalize().unwrap_or_default();
        let active = matches!(status, "initial" | "matched");
        if active && !ctx.seen.insert(real.clone()) {
            self.select("claude-code", p, "duplicate", "same target", text.len(), 0);
            return;
        }
        let mut visible = text.len();
        if let Some(h) = &self.config.hygiene
            && h.direct().is_some()
            && let Some(max) = h.limit()
        {
            if matches!(status, "matched" | "conditional")
                && let Some((cut, _)) = text.char_indices().nth(max)
            {
                visible = cut;
                self.finding(
                    "CLAUDE_LIMIT",
                    p,
                    1,
                    &format!(
                        "{} characters, {max} available on demand",
                        text.chars().count()
                    ),
                    vec![],
                );
            } else if status == "initial"
                && h.claude_context == "200k"
                && text.chars().count() >= max
            {
                self.finding(
                    "CLAUDE_STARTUP",
                    p,
                    1,
                    &format!("{} characters, advisory at {max}", text.chars().count()),
                    vec![],
                );
            }
        }
        self.select(
            "claude-code",
            p,
            if active && visible < text.len() {
                "truncated"
            } else {
                status
            },
            reason,
            text.len(),
            if active { visible } else { 0 },
        );
        let text = &text[..visible];
        if matches!(status, "excluded" | "skipped" | "unknown") {
            return;
        }
        if text.trim().is_empty() {
            self.finding("EMPTY", p, 1, "", vec![]);
            return;
        }
        if active {
            self.quality(p, &Arc::from(text), ctx)
        }
        ctx.stack.push(real);
        let mut fence = None;
        let mut span = 0;
        for (i, line) in text.lines().enumerate() {
            if fenced(line, &mut fence) {
                continue;
            }
            if line.trim().is_empty() {
                span = 0
            }
            for fragment in outside_spans(line, &mut span) {
                for cap in IMPORT.captures_iter(fragment) {
                    if !self.step() {
                        ctx.stack.pop();
                        return;
                    }
                    let value = cap[1].trim_end_matches('.');
                    if !value.contains('/') && !value.contains('.') {
                        continue;
                    }
                    let alias = format!("@{value}");
                    let dest = if self
                        .config
                        .aliases
                        .keys()
                        .any(|k| Path::new(&alias).starts_with(k))
                    {
                        self.mapped(&alias, &self.root)
                    } else {
                        self.mapped(value, p.parent().unwrap())
                    };
                    if value.starts_with("skills/") && self.config.aliases.contains_key("@skills") {
                        // Skill Checker owns the contents of this catalog.
                        if self
                            .config
                            .skill_catalog
                            .as_ref()
                            .is_some_and(|d| self.root.join(d).is_dir())
                            && self.safe(&dest).is_err()
                        {
                            self.finding("REFERENCE_MISSING", p, i + 1, "skill", vec![])
                        }
                        continue;
                    }
                    if !self.in_scope(&dest) {
                        self.finding("OUT_OF_SCOPE", p, i + 1, "local import", vec![])
                    } else if dest.symlink_metadata().is_err() {
                        self.finding("IMPORT_MISSING", p, i + 1, "local import", vec![])
                    } else if let Ok(actual) = self.safe(&dest)
                        && ctx.stack.contains(&actual)
                    {
                        self.finding(
                            "IMPORT_CYCLE",
                            p,
                            i + 1,
                            "",
                            ctx.stack
                                .iter()
                                .chain([&actual])
                                .map(|x| self.label(x))
                                .collect(),
                        )
                    } else {
                        self.visit(&dest, status, "native import", ctx)
                    }
                }
            }
        }
        ctx.stack.pop();
    }
}
