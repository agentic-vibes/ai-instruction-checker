mod agents;
mod coverage;
mod discovery;
mod report;
mod resolve;
pub use report::*;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub project_doc_fallback_filenames: Vec<String>,
    pub hygiene: Option<Hygiene>,
    pub project_doc_max_bytes: Option<usize>,
    pub instruction_files: Option<String>,
    pub aliases: BTreeMap<String, String>,
    pub codex_models: BTreeMap<String, String>,
    pub claude_tools: BTreeMap<String, BTreeSet<String>>,
    pub filter_examples: BTreeSet<String>,
    pub filter_expectations: Vec<Expectation>,
    pub role_pairs: Vec<RolePair>,
    pub codex_agents: Option<String>,
    pub claude_agents: Option<String>,
    pub rules: Option<String>,
    pub skill_catalog: Option<String>,
    pub exclude: Vec<PathBuf>,
    pub suppress: Vec<Suppression>,
}
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Expectation {
    pub rule: String,
    pub path: String,
    pub matches: bool,
}
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct RolePair {
    pub codex: String,
    pub claude: String,
    pub role: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suppression {
    pub rule: String,
    pub path: String,
    pub reason: String,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hygiene {
    pub version: u8,
    pub target_bytes: usize,
    pub target_lines: usize,
    pub warn_bytes: usize,
    pub warn_lines: usize,
    pub claude_context: String,
    pub claude_version: String,
}
impl Default for Hygiene {
    fn default() -> Self {
        Self {
            version: 1,
            target_bytes: 10240,
            target_lines: 150,
            warn_bytes: 20480,
            warn_lines: 200,
            claude_context: "unknown".into(),
            claude_version: "2.1.352".into(),
        }
    }
}
impl Hygiene {
    fn limit(&self) -> Option<usize> {
        match self.claude_context.as_str() {
            "200k" => Some(40000),
            "1m-opus-sonnet-4.6" => Some(200000),
            "1m-later" => Some(150000),
            _ => None,
        }
    }
    fn direct(&self) -> Option<bool> {
        let [major, minor, patch]: [u32; 3] = self
            .claude_version
            .split('.')
            .map(str::parse)
            .collect::<Result<Vec<_>, _>>()
            .ok()?
            .try_into()
            .ok()?;
        Some((major, minor, patch) >= (2, 1, 277))
    }
    fn valid(&self) -> bool {
        self.version == 1
            && self.target_bytes > 0
            && self.target_lines > 0
            && self.target_bytes <= self.warn_bytes
            && self.target_lines <= self.warn_lines
            && (self.limit().is_some() || self.claude_context == "unknown")
            && (self.direct().is_some() || self.claude_version == "unknown")
    }
}
pub struct Options {
    pub root: PathBuf,
    pub cwd: PathBuf,
    pub target: Option<PathBuf>,
    pub paths: Vec<PathBuf>,
    pub config: Option<PathBuf>,
    pub allow: Vec<PathBuf>,
    pub user: Option<PathBuf>,
    pub profile: String,
    pub agents_only: bool,
}
struct Scan {
    config: Config,
    root: PathBuf,
    cwd: PathBuf,
    target: Option<PathBuf>,
    allowed: Vec<PathBuf>,
    user: Option<PathBuf>,
    files: BTreeSet<PathBuf>,
    dirs: BTreeSet<PathBuf>,
    cache: BTreeMap<PathBuf, Arc<str>>,
    remaining: usize,
    processed: usize,
    work: usize,
    report: Report,
    coverage: bool,
    expected: BTreeMap<String, Vec<Expectation>>,
    declarations: BTreeSet<Declaration>,
}
pub fn scan(options: Options) -> Result<Report, &'static str> {
    scan_with_coverage(options, false)
}
pub fn scan_with_coverage(options: Options, coverage: bool) -> Result<Report, &'static str> {
    if !matches!(options.profile.as_str(), "codex" | "claude-code" | "all") {
        return Err("invalid profile");
    }
    let mut s = Scan::discover(&options)?;
    s.coverage = coverage;
    let full = options.paths.is_empty() || options.paths.iter().any(|p| s.root.join(p) == s.root);
    if full && !options.agents_only && options.profile != "codex" {
        for item in std::mem::take(&mut s.config.filter_expectations) {
            s.expected.entry(item.rule.clone()).or_default().push(item);
        }
    }
    for profile in ["codex", "claude-code"] {
        if options.profile != "all" && options.profile != profile {
            continue;
        }
        let before = (s.report.instructions.len(), s.report.agents.len());
        if !options.agents_only {
            if profile == "codex" {
                s.codex()
            } else {
                s.claude()
            }
        }
        s.agents(profile);
        s.report.discovery.push(Discovery {
            profile,
            partial: !full,
            instructions: s.report.instructions.len() - before.0,
            agents: s.report.agents.len() - before.1,
        });
    }
    s.finish_coverage(&options, full);
    Ok(s.report)
}
fn local(p: &Path) -> bool {
    !p.is_absolute()
        && p.components().all(|c| {
            matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        })
}
