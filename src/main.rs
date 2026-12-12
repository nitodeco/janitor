mod agent;
mod install;
mod remediation;

use std::{
    env, fs,
    path::Path,
    process::{Command, ExitCode, Stdio},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const HELP: &str = "Janitor maintains this Debian or Ubuntu host.

  sudo janitor install --no-agent
                            Enable six-hourly patches only
  sudo janitor install [AGENT_PATH] [HH:MM]
                            Install patches and daily review with automatic package fixes (default 03:00)
  sudo janitor status       Show schedules and recent patch and review logs
  janitor check             Show pending packages using the local APT cache
  sudo janitor patch        Refresh APT and apply the host's unattended-upgrades policy
  janitor config            Show review settings from ~/.janitor or defaults
  janitor review            Send package inventory to the selected agent for review";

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

fn installed_packages() -> Result<String> {
    let packages = output(
        "/usr/bin/dpkg-query",
        &[
            "-W",
            "-f=${db:Status-Status} ${binary:Package}=${Version}\\n",
        ],
    )?;
    Ok(packages
        .lines()
        .filter_map(|line| line.strip_prefix("installed "))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn inventory(installed: &str) -> Result<String> {
    let release = fs::read_to_string("/etc/os-release")?;
    let kernel = output("/usr/bin/uname", &["-rm"])?;

    Ok(format!(
        "{release}\nKernel: {kernel}{}\nInstalled packages:\n{installed}",
        check()?
    ))
}

fn review(installed_path: Option<&str>, scheduled: bool) -> Result<()> {
    if output("/usr/bin/id", &["-u"])?.trim() == "0" {
        return Err("run review as an unprivileged user".into());
    }

    let config = agent::Config::load()?;

    if config.disabled() {
        println!("Agent reviews disabled.");
        return Ok(());
    }

    let installed = installed_packages()?;
    let report = config.review(installed_path, &inventory(&installed)?)?;
    println!("{report}");

    if scheduled {
        remediation::request(&report, &installed)?;
    }

    Ok(())
}

fn execute(args: &[String]) -> Result<()> {
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();

    match args.as_slice() {
        [] | ["help" | "--help" | "-h"] => println!("{HELP}"),
        ["install", "--no-agent"] => install::patch_only()?,
        ["install"] => install::install(None, "03:00")?,
        ["install", path] if path.starts_with('/') => install::install(Some(path), "03:00")?,
        ["install", time] => install::install(None, time)?,
        ["install", path, time] => install::install(Some(path), time)?,
        ["config"] => agent::Config::load()?.describe(),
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
        ["review"] => review(None, false)?,
        ["review", path] => review(Some(path), false)?,
        ["scheduled-review"] => review(None, true)?,
        ["scheduled-review", path] => review(Some(path), true)?,
        ["apply-review"] => remediation::apply()?,
        ["verify-review"] => remediation::verify()?,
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
