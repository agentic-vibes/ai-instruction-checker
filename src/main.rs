use ai_instruction_checker::*;
use clap::{Parser, Subcommand};
use std::{
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    #[arg(long, global = true, default_value = ".")]
    cwd: PathBuf,
    #[arg(long, global = true)]
    path: Option<PathBuf>,
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[arg(long, global = true)]
    allow_root: Vec<PathBuf>,
    #[arg(long, global = true)]
    user_root: Option<PathBuf>,
    /// Estimate tokens from included bytes (four bytes per token).
    #[arg(long, global = true)]
    estimate_tokens: bool,
    /// Explain each path pattern and project declaration, including unused entries on full scans.
    #[arg(long, global = true)]
    coverage: bool,
    #[arg(long,global=true,default_value="all",value_parser=["all","codex","claude-code"])]
    profile: String,
    #[arg(long,global=true,default_value="error",value_parser=["info","warning","error"])]
    fail_on: String,
    #[arg(long,global=true,default_value="text",value_parser=["json","agent-json","text","github"])]
    format: String,
}
#[derive(Subcommand)]
enum Command {
    /// Install the latest stable release from GitHub.
    Update {
        /// Only check availability without downloading or installing the binary.
        #[arg(long)]
        check: bool,
    },
    Check {
        paths: Vec<PathBuf>,
    },
    Explain,
    Agents {
        #[command(subcommand)]
        action: Action,
    },
    Rules {
        #[command(subcommand)]
        action: Rule,
    },
}
#[derive(Subcommand)]
enum Action {
    List,
    Check,
}
#[derive(Subcommand)]
enum Rule {
    List,
    Explain { id: String },
}
fn escape(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\n', "%0A")
        .replace('\r', "%0D")
        .replace(',', "%2C")
        .replace(':', "%3A")
}
mod local_profile;
fn main() -> std::process::ExitCode {
    local_profile::run(entry)
}
fn entry(input_args: Vec<std::ffi::OsString>) -> ExitCode {
    match run(&mut io::stdout().lock(), input_args) {
        Ok(code) => code,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Cannot write output: {error}");
            ExitCode::from(2)
        }
    }
}

fn run(out: &mut impl Write, input_args: Vec<std::ffi::OsString>) -> io::Result<ExitCode> {
    let c = Cli::try_parse_from(input_args).unwrap_or_else(|error| local_profile::cli_error(error));
    if let Command::Update { check } = c.command {
        return Ok(agentic_vibes_update::run(
            env!("CARGO_PKG_NAME"),
            env!("CARGO_PKG_VERSION"),
            check,
        )
        .into());
    }
    if let Command::Rules { action } = c.command {
        let mut found = false;
        for &(id, level, help) in RULES {
            if let Rule::Explain { id: ref key } = action
                && key != id
            {
                continue;
            }
            writeln!(out, "{id} [{level}] {help}")?;
            found = true
        }
        return Ok(if found {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(2)
        });
    }
    let agents_only = matches!(c.command, Command::Agents { .. });
    let list = matches!(
        c.command,
        Command::Agents {
            action: Action::List
        }
    );
    let mut paths = if let Command::Check { paths } = c.command {
        paths
    } else {
        vec![]
    };
    let root = c.root.unwrap_or_else(|| {
        if paths.len() == 1 && paths[0].is_dir() {
            paths.remove(0)
        } else {
            ".".into()
        }
    });
    let mut report = match scan_with_coverage(
        Options {
            root,
            cwd: c.cwd,
            target: c.path,
            paths,
            config: c.config,
            allow: c.allow_root,
            user: c.user_root,
            profile: c.profile,
            agents_only,
        },
        c.coverage,
    ) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return Ok(ExitCode::from(2));
        }
    };
    if c.estimate_tokens {
        for row in &mut report.instructions {
            row.estimated_tokens = Some(row.included.div_ceil(4));
        }
    }
    let failed = report.findings.iter().any(|f| {
        f.severity == "error"
            || c.fail_on == "info"
            || c.fail_on == "warning" && f.severity == "warning"
    });
    match c.format.as_str() {
        "json" => writeln!(out, "{}", serde_json::to_string_pretty(&report).unwrap())?,
        "agent-json" => {
            if !list {
                report.instructions.clear();
                report.agents.clear()
            }
            writeln!(out, "{}", serde_json::to_string(&report).unwrap())?
        }
        "github" => {
            for f in &report.findings {
                writeln!(
                    out,
                    "::{} file={},line={}::{} {} {}",
                    match f.severity {
                        "info" => "notice",
                        "warning" => "warning",
                        _ => "error",
                    },
                    escape(&f.path),
                    f.line,
                    f.rule,
                    escape(&f.detail),
                    f.remediation
                )?
            }
        }
        _ => {
            writeln!(
                out,
                "{} | {} | complete={} | {} agents",
                report.profiles,
                report.assumptions,
                report.complete,
                report.agents.len()
            )?;
            for d in report.discovery {
                writeln!(
                    out,
                    "{} partial={} instructions={} agents={}",
                    d.profile, d.partial, d.instructions, d.agents
                )?;
            }
            for p in report.coverage {
                writeln!(
                    out,
                    "{} paths[{}] {:?} checkout={} examples={:?} target={}",
                    p.rule, p.index, p.pattern, p.checkout, p.examples, p.target
                )?;
            }
            for d in report.declarations {
                writeln!(
                    out,
                    "{}.{:?} {:?} used={} runtime unverified",
                    d.key, d.agent, d.identifier, d.used
                )?;
            }
            if let Some(unused) = report.unused_suppressions {
                writeln!(out, "unused suppressions {unused:?}")?;
            }
            for i in report.instructions {
                writeln!(
                    out,
                    "{} {} {} {} -> {} scope={} ({}/{}) {}{} chars={:?} lines={:?} omitted={} load={} hygiene={} runtime={}",
                    i.order,
                    i.profile,
                    i.status,
                    i.path,
                    i.origin,
                    i.scope,
                    i.included,
                    i.bytes,
                    i.reason,
                    i.estimated_tokens
                        .map(|n| format!(" ~{n} tokens"))
                        .unwrap_or_default(),
                    i.characters,
                    i.lines,
                    i.omitted,
                    i.load_mode,
                    i.hygiene,
                    i.runtime
                )?
            }
            for a in report.agents {
                writeln!(
                    out,
                    "{} {} {} {} {:?}",
                    a.profile, a.name, a.scope, a.origin, a.roles
                )?
            }
            for f in report.findings {
                writeln!(
                    out,
                    "{}:{} {} {} {} {:?} — {}",
                    f.path, f.line, f.severity, f.rule, f.detail, f.related, f.remediation
                )?
            }
        }
    }
    Ok(ExitCode::from(if !report.complete {
        2
    } else {
        u8::from(failed)
    }))
}
