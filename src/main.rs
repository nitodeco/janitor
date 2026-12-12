mod install;

use std::{
    env, fs,
    io::Write,
    path::Path,
    process::{Command, ExitCode, Stdio},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const HELP: &str = "Janitor maintains this Debian or Ubuntu host.

  sudo janitor install /absolute/path/to/codex [HH:MM]
                            Install six-hourly patches and daily review (default 03:00)
  sudo janitor status       Show schedules and recent patch and review logs
  janitor check             Show pending packages using the local APT cache
  sudo janitor patch        Refresh APT and apply the host's unattended-upgrades policy
  janitor review [CODEX]    Send package versions, OS, kernel and pending updates to Codex
                            for a read-only review with live web search";

fn output(program: &str, args: &[&str]) -> Result<String> {
    let result = Command::new(program)
        .args(args)
        .stderr(Stdio::inherit())
        .output()?;

    if !result.status.success() {
        return Err(format!("{program} failed ({})", result.status).into());
    }

    Ok(String::from_utf8(result.stdout)?)
}

fn run(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program).args(args).status()?;

    if !status.success() {
        return Err(format!("{program} failed ({status})").into());
    }

    Ok(())
}

fn check() -> Result<String> {
    let pending = output("/usr/bin/apt", &["list", "--upgradable"])?;
    let reboot = Path::new("/run/reboot-required").try_exists()?;

    Ok(format!(
        "Reboot marker present: {reboot}\nPending updates:\n{pending}"
    ))
}

fn patch() -> Result<()> {
    if !Path::new("/usr/bin/unattended-upgrade").is_file() {
        return Err("install unattended-upgrades first".into());
    }

    run(
        "/usr/bin/apt-get",
        &["-o", "APT::Update::Error-Mode=any", "update"],
    )?;
    run("/usr/bin/unattended-upgrade", &["--verbose"])?;
    print!("{}", check()?);

    Ok(())
}

fn inventory() -> Result<String> {
    let release = fs::read_to_string("/etc/os-release")?;
    let kernel = output("/usr/bin/uname", &["-rm"])?;
    let packages = output(
        "/usr/bin/dpkg-query",
        &[
            "-W",
            "-f=${db:Status-Status} ${binary:Package}=${Version}\\n",
        ],
    )?;
    let installed = packages
        .lines()
        .filter_map(|line| line.strip_prefix("installed "))
        .collect::<Vec<_>>()
        .join("\n");

    Ok(format!(
        "{release}\nKernel: {kernel}{}\nInstalled packages:\n{installed}",
        check()?
    ))
}

fn review(codex: &str) -> Result<()> {
    if output("/usr/bin/id", &["-u"])?.trim() == "0" {
        return Err("run review as an unprivileged user".into());
    }

    let snapshot = inventory()?;
    let mut child = Command::new(codex)
        .current_dir("/")
        .args([
            "--search",
            "exec",
            "--ignore-user-config",
            "--disable",
            "shell_tool",
            "--ephemeral",
            "--skip-git-repo-check",
            "--sandbox",
            "read-only",
            "--color",
            "never",
            "-",
        ])
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("cannot launch {codex}: {error}"))?;
    let mut stdin = child.stdin.take().ok_or("missing Codex input")?;
    let sent = writeln!(stdin, "{}\n{snapshot}", include_str!("review.txt"));
    drop(stdin);
    let status = child.wait()?;

    if !status.success() {
        return Err(format!(
            "Codex failed ({status}). Check codex login status and CLI compatibility."
        )
        .into());
    }

    sent?;
    Ok(())
}

fn execute(args: &[String]) -> Result<()> {
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();

    match args.as_slice() {
        [] | ["help" | "--help" | "-h"] => println!("{HELP}"),
        ["install", codex] => install::install(codex, "03:00")?,
        ["install", codex, time] => install::install(codex, time)?,
        ["status"] => {
            run(
                "/usr/bin/systemctl",
                &["list-timers", "--all", "--no-pager", "janitor-*"],
            )?;
            for unit in ["janitor-patch.service", "janitor-review.service"] {
                run(
                    "/usr/bin/journalctl",
                    &["--no-pager", "-n", "40", "-u", unit],
                )?;
            }
        }
        ["check"] => print!("{}", check()?),
        ["patch"] => patch()?,
        ["review"] => review("codex")?,
        ["review", codex] => review(codex)?,
        _ => return Err(HELP.into()),
    }

    Ok(())
}

fn main() -> ExitCode {
    match execute(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("janitor: {error}");
            ExitCode::FAILURE
        }
    }
}
