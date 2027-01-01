use super::*;
use std::{fs, io::Read};
use walkdir::WalkDir;

fn directory(p: PathBuf) -> Result<PathBuf, &'static str> {
    p.canonicalize()
        .ok()
        .filter(|x| x.is_dir())
        .ok_or("invalid directory")
}
fn read(p: &Path, limit: usize) -> Result<String, &'static str> {
    if !p.is_file() {
        return Err("UNREADABLE");
    }
    let mut text = String::new();
    fs::File::open(p)
        .and_then(|f| f.take(limit as u64 + 1).read_to_string(&mut text))
        .map_err(|_| "UNREADABLE")?;
    if text.len() > limit {
        return Err("SCAN_LIMIT");
    }
    Ok(text)
}
impl Scan {
    pub(super) fn discover(o: &Options) -> Result<Self, &'static str> {
        let root = directory(o.root.clone())?;
        let cwd = directory(root.join(&o.cwd))?;
        if !cwd.starts_with(&root)
            || o.target
                .as_ref()
                .is_some_and(|p| !local(p.strip_prefix(&root).unwrap_or(p)))
        {
            return Err("invalid cwd or target");
        }
        let mut allowed = o
            .allow
            .iter()
            .map(|p| directory(root.join(p)))
            .collect::<Result<Vec<_>, _>>()?;
        let user = o
            .user
            .as_ref()
            .map(|p| directory(root.join(p)))
            .transpose()?;
        allowed.extend(user.clone());
        let config: Config = if let Some(c) = &o.config {
            let p = root.join(c).canonicalize().map_err(|_| "invalid config")?;
            if !p.starts_with(&root) && !allowed.iter().any(|a| p.starts_with(a)) {
                return Err("config outside roots");
            }
            toml::from_str(&read(&p, 65536)?).map_err(|_| "invalid checker TOML")?
        } else {
            Config::default()
        };
        let valid_path = |s: &str| {
            !s.trim().is_empty()
                && local(Path::new(s))
                && !s.contains(['*', '?', '[', ']', '{', '}'])
        };
        if config.project_doc_max_bytes == Some(0)
            || config.hygiene.as_ref().is_some_and(|h| !h.valid())
            || config.project_doc_fallback_filenames.len() > 64
            || config
                .filter_expectations
                .iter()
                .any(|e| !valid_path(&e.rule) || !valid_path(&e.path))
            || config.role_pairs.iter().any(|r| {
                r.codex.trim().is_empty() || r.claude.trim().is_empty() || !valid_path(&r.role)
            })
            || config.suppress.iter().any(|s| {
                matches!(
                    s.rule.as_str(),
                    "CODEX_BUDGET" | "CLAUDE_LIMIT" | "CLAUDE_SKIP"
                ) || s.reason.trim().is_empty()
                    || s.path.is_empty()
                    || !RULES.iter().any(|r| r.0 == s.rule && r.1 != "incomplete")
            })
            || config
                .project_doc_fallback_filenames
                .iter()
                .any(|n| !local(Path::new(n)) || Path::new(n).components().count() != 1)
            || config.instruction_files.as_deref().is_some_and(|m| {
                !matches!(
                    m,
                    "claude-md"
                        | "claude-md-and-agents-md"
                        | "managed-only"
                        | "claude-md-or-agents-md"
                )
            })
            || config.aliases.keys().any(|k| k.is_empty())
            || config.filter_examples.iter().any(|s| !valid_path(s))
            || config
                .codex_models
                .iter()
                .any(|(agent, model)| agent.trim().is_empty() || model.trim().is_empty())
            || config.claude_tools.iter().any(|(agent, tools)| {
                agent.trim().is_empty()
                    || tools.iter().any(|t| t.trim().is_empty() || t.contains('*'))
            })
        {
            return Err("invalid configuration value");
        }
        let mut s = Self {
            target: o.target.as_ref().map(|t| root.join(t)),
            root,
            cwd,
            allowed,
            user,
            config,
            coverage: false,
            declarations: BTreeSet::new(),
            expected: BTreeMap::new(),
            dirs: BTreeSet::new(),
            files: BTreeSet::new(),
            cache: BTreeMap::new(),
            remaining: 32 * 1024 * 1024,
            processed: 96 * 1024 * 1024,
            work: 200_000,
            report: Report {
                version: env!("CARGO_PKG_VERSION"),
                profiles: "Codex 0.180.0-alpha.5.1 / Claude Code 2.1.352",
                assumptions: "Static checkout only. Trust, unspecified settings, plugins, external context and runtime compliance unverified.",
                complete: true,
                ..Report::default()
            },
        };
        let mut starts = o.paths.clone();
        if starts.is_empty() {
            starts.push(".".into())
        }
        let base = s.root.clone();
        let excluded = s.config.exclude.clone();
        let mut linked = Vec::new();
        let rule_dir = s
            .root
            .join(s.config.rules.as_deref().unwrap_or(".claude/rules"));
        for start in starts {
            if !local(start.strip_prefix(&s.root).unwrap_or(&start)) {
                return Err("invalid input path");
            }
            let path = s.root.join(start);
            let real = path.canonicalize().map_err(|_| "invalid input path")?;
            if !real.starts_with(&s.root) {
                return Err("input outside root");
            }
            linked.push((path, 0));
        }
        let selected = s.explicit_inputs(o, &mut linked);
        let scan_rules = o.profile != "codex" && !o.agents_only;
        // Check each link before traversing its target. Keep the logical path for reporting.
        while let Some((path, depth)) = linked.pop() {
            if !s.step() {
                break;
            }
            let real = match s.safe(&path) {
                Ok(real) => real,
                Err(id) => {
                    s.finding(id, &path, 1, "linked entry", vec![]);
                    continue;
                }
            };
            if depth >= 8
                || depth > 0
                    && path
                        .ancestors()
                        .skip(1)
                        .take_while(|a| a.starts_with(&s.root))
                        .any(|a| a.canonicalize().ok().as_ref() == Some(&real))
            {
                s.finding(
                    "SCAN_LIMIT",
                    &path,
                    1,
                    "directory link cycle or depth",
                    vec![],
                );
                continue;
            }
            let logical = |e: &walkdir::DirEntry| {
                if e.depth() == 0 {
                    path.clone()
                } else {
                    path.join(e.path().strip_prefix(&real).unwrap())
                }
            };
            for entry in WalkDir::new(&real)
                .sort_by_file_name()
                .into_iter()
                .filter_entry(|e| {
                    let p = logical(e);
                    !matches!(
                        p.file_name().and_then(|n| n.to_str()),
                        Some(".git" | "target" | "node_modules" | "vendor" | ".code-review-graph")
                    ) && !excluded.iter().any(|d| p.starts_with(base.join(d)))
                })
            {
                if !s.step() {
                    break;
                }
                let Ok(entry) = entry else {
                    s.finding("UNREADABLE", &path, 1, "linked directory", vec![]);
                    continue;
                };
                let p = logical(&entry);
                if p.components().count() > base.components().count() + 96 || p.to_str().is_none() {
                    s.finding("SCAN_LIMIT", &p, 1, "depth or path encoding", vec![]);
                    break;
                }
                if entry.file_type().is_dir() {
                    s.dirs.insert(p);
                } else if entry.file_type().is_symlink()
                    && (selected.iter().any(|(_, dir, _)| p == *dir)
                        || scan_rules
                            && (p.ancestors().any(|a| a.ends_with(".claude/rules"))
                                || p.starts_with(&rule_dir))
                        || o.profile != "codex"
                            && (p.ends_with(".claude") || p.ends_with(".claude/agents"))
                        || o.profile != "claude-code" && p.ends_with(".codex/agents"))
                {
                    linked.push((p, depth + 1))
                } else {
                    s.dirs.insert(p.parent().unwrap().into());
                    if p.ends_with(".claude/CLAUDE.md") {
                        s.dirs.insert(p.ancestors().nth(2).unwrap().into());
                    }
                    s.files.insert(p);
                }
            }
        }
        for (key, dir, full) in selected {
            if full
                && !s
                    .files
                    .range(dir.clone()..)
                    .take_while(|p| p.starts_with(&dir))
                    .any(|p| {
                        if key == "rules" {
                            p.extension().is_some_and(|x| x == "md")
                        } else {
                            p.parent() == Some(&dir)
                                && p.extension().is_some_and(|x| {
                                    x == if key == "codex_agents" { "toml" } else { "md" }
                                })
                        }
                    })
            {
                s.finding(
                    "CONFIG_INPUT",
                    &dir,
                    1,
                    &format!("{key}: empty (no matching files)"),
                    vec![],
                );
            }
        }
        for a in &o.allow {
            let parent = directory(s.root.join(a))?;
            if s.root.starts_with(&parent) {
                for d in s.root.ancestors().skip(1) {
                    if !d.starts_with(&parent) {
                        break;
                    }
                    s.dirs.insert(d.into());
                    for n in [
                        "CLAUDE.md",
                        "CLAUDE.local.md",
                        ".claude/CLAUDE.md",
                        "AGENTS.md",
                    ] {
                        let p = d.join(n);
                        if p.symlink_metadata().is_ok() {
                            s.files.insert(p);
                        }
                    }
                }
            }
        }
        Ok(s)
    }
    fn explicit_inputs(
        &mut self,
        o: &Options,
        starts: &mut Vec<(PathBuf, usize)>,
    ) -> Vec<(&'static str, PathBuf, bool)> {
        let mut selected = vec![];
        let claude = o.profile != "codex";
        if !claude {
            self.config.skill_catalog = None
        }
        let all = o.paths.is_empty() || o.paths.iter().any(|p| self.root.join(p) == self.root);
        let agents = self.root.join(
            self.config
                .claude_agents
                .as_deref()
                .unwrap_or(".claude/agents"),
        );
        let check_skills = claude
            && (all
                || o.paths.iter().any(|p| {
                    let p = self.root.join(p);
                    p.starts_with(&agents) || agents.starts_with(p)
                }));
        for (key, value, enabled) in [
            (
                "codex_agents",
                self.config.codex_agents.clone(),
                o.profile != "claude-code",
            ),
            ("claude_agents", self.config.claude_agents.clone(), claude),
            ("rules", self.config.rules.clone(), claude && !o.agents_only),
            (
                "skill_catalog",
                self.config.skill_catalog.clone(),
                check_skills,
            ),
        ] {
            let Some(name) = value.filter(|_| enabled) else {
                continue;
            };
            let dir = self.root.join(&name);
            let full = all || o.paths.iter().any(|p| dir.starts_with(self.root.join(p)));
            if !full
                && key != "skill_catalog"
                && !o.paths.iter().any(|p| self.root.join(p).starts_with(&dir))
            {
                continue;
            }
            let check = || -> Result<(), &'static str> {
                if name.trim().is_empty() {
                    return Err("empty path");
                }
                if !self.in_scope(&dir) {
                    return Err("outside authorized roots");
                }
                if self
                    .config
                    .exclude
                    .iter()
                    .any(|d| dir.starts_with(self.root.join(d)))
                    || dir.strip_prefix(&self.root).is_ok_and(|rel| {
                        rel.iter().any(|c| {
                            matches!(
                                c.to_str(),
                                Some(
                                    ".git"
                                        | "target"
                                        | "node_modules"
                                        | "vendor"
                                        | ".code-review-graph"
                                )
                            )
                        })
                    })
                {
                    return Err("excluded");
                }
                let real = dir.canonicalize().map_err(|e| {
                    if e.kind() == std::io::ErrorKind::NotFound {
                        "missing"
                    } else {
                        "unreadable"
                    }
                })?;
                if !self.in_scope(&real) {
                    return Err("outside authorized roots");
                }
                if !fs::metadata(&real).map_err(|_| "unreadable")?.is_dir() {
                    return Err("wrong type");
                }
                if fs::read_dir(real)
                    .map_err(|_| "unreadable")?
                    .next()
                    .transpose()
                    .map_err(|_| "unreadable")?
                    .is_none()
                {
                    return Err("empty");
                }
                Ok(())
            };
            if let Err(reason) = check() {
                self.finding("CONFIG_INPUT", &dir, 1, &format!("{key}: {reason}"), vec![]);
                if key == "skill_catalog" {
                    self.config.skill_catalog = None
                }
            } else if key != "skill_catalog" {
                if full
                    && (!dir.starts_with(&self.root)
                        || dir
                            .components()
                            .any(|c| c == std::path::Component::ParentDir))
                {
                    starts.push((dir.clone(), 0));
                }
                selected.push((key, dir, full));
            }
        }
        selected
    }
    pub(super) fn step(&mut self) -> bool {
        if self.work == 0 {
            return false;
        }
        self.work -= 1;
        if self.work == 0 {
            self.finding("SCAN_LIMIT", &self.root.clone(), 1, "work", vec![]);
            return false;
        }
        true
    }
    pub(super) fn in_scope(&self, p: &Path) -> bool {
        let mut normalized = PathBuf::new();
        for component in p.components() {
            match component {
                std::path::Component::ParentDir => {
                    if !normalized.pop() {
                        return false;
                    }
                }
                std::path::Component::CurDir => {}
                other => normalized.push(other),
            }
        }
        normalized.starts_with(&self.root) || self.allowed.iter().any(|a| normalized.starts_with(a))
    }
    pub(super) fn safe(&self, p: &Path) -> Result<PathBuf, &'static str> {
        if !self.in_scope(p) {
            return Err("OUT_OF_SCOPE");
        }
        let real = p.canonicalize().map_err(|_| "UNREADABLE")?;
        if real.starts_with(&self.root) || self.allowed.iter().any(|a| real.starts_with(a)) {
            Ok(real)
        } else {
            Err("OUT_OF_SCOPE")
        }
    }
    pub(super) fn load(&mut self, p: &Path) -> Option<Arc<str>> {
        if !self.step() || self.report.findings.len() > 4096 {
            return None;
        }
        if self.report.instructions.len() >= 8192 {
            self.finding("SCAN_LIMIT", p, 1, "instruction rows", vec![]);
            self.work = 0;
            return None;
        }
        let result = self.safe(p).and_then(|real| {
            if let Some(t) = self.cache.get(&real) {
                return Ok(t.clone());
            }
            if self.cache.len() >= 4096 {
                return Err("SCAN_LIMIT");
            }
            let t: Arc<str> = read(&real, self.remaining.min(1024 * 1024))?.into();
            self.remaining -= t.len();
            self.cache.insert(real, t.clone());
            Ok(t)
        });
        match result {
            Ok(t) if t.len() <= self.processed => {
                self.processed -= t.len();
                Some(t)
            }
            Ok(_) => {
                self.finding("SCAN_LIMIT", p, 1, "processed bytes", vec![]);
                None
            }
            Err(id) => {
                self.finding(id, p, 1, "file", vec![]);
                None
            }
        }
    }
    pub(super) fn mapped(&self, value: &str, base: &Path) -> PathBuf {
        for (key, to) in self.config.aliases.iter().rev() {
            if let Ok(rest) = Path::new(value).strip_prefix(key) {
                return self.root.join(to).join(rest);
            }
        }
        base.join(value)
    }
}
