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
                .is_some_and(|p| !local(p) && !p.starts_with(&root))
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
        if config.suppress.iter().any(|s| {
            s.reason.trim().is_empty()
                || s.path.is_empty()
                || !RULES.iter().any(|r| r.0 == s.rule && r.1 != "incomplete")
        }) || config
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
            || config.filter_examples.iter().any(|s| {
                s.trim().is_empty()
                    || !local(Path::new(s))
                    || s.contains(['*', '?', '[', ']', '{', '}'])
            })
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
        for start in starts {
            let path = s.root.join(start);
            let real = path.canonicalize().map_err(|_| "invalid input path")?;
            if !real.starts_with(&s.root) {
                return Err("input outside root");
            }
            for entry in WalkDir::new(&path)
                .follow_root_links(false)
                .into_iter()
                .filter_entry(|e| {
                    !matches!(
                        e.file_name().to_str(),
                        Some(".git" | "target" | "node_modules" | "vendor" | ".code-review-graph")
                    ) && !excluded.iter().any(|p| e.path().starts_with(base.join(p)))
                })
            {
                if !s.step() {
                    break;
                }
                let Ok(e) = entry else {
                    s.finding("UNREADABLE", &path, 1, "directory", vec![]);
                    continue;
                };
                let p = e.path();
                if e.depth() > 96 || p.to_str().is_none() {
                    s.finding("SCAN_LIMIT", p, 1, "depth or path encoding", vec![]);
                    break;
                }
                if e.file_type().is_dir() {
                    s.dirs.insert(p.into());
                } else {
                    s.files.insert(p.into());
                    s.dirs.insert(p.parent().unwrap().into());
                }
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
    pub(super) fn safe(&self, p: &Path) -> Result<PathBuf, &'static str> {
        let real = p.canonicalize().map_err(|_| "UNREADABLE")?;
        if real.starts_with(&self.root) || self.allowed.iter().any(|a| real.starts_with(a)) {
            Ok(real)
        } else {
            Err("OUT_OF_SCOPE")
        }
    }
    pub(super) fn load(&mut self, p: &Path) -> Option<Arc<str>> {
        if !self.step() {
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
