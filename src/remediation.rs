use crate::{Result, installed_packages};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{ErrorKind, Write},
    path::Path,
    process::Command,
};

const REQUEST: &str = "/run/janitor-review/updates";
const LIMIT: usize = 64;

fn versions(installed: &str) -> BTreeMap<&str, &str> {
    installed
        .lines()
        .filter_map(|line| line.split_once('='))
        .collect()
}

fn targets<'a>(report: &'a str, packages: &BTreeMap<&str, &str>) -> BTreeMap<&'a str, &'a str> {
    let mut lines = report.trim().lines();
    let mut targets = BTreeMap::new();

    if !matches!(lines.next(), Some("ACTION REQUIRED" | "CRITICAL")) {
        return targets;
    }

    for line in lines {
        let Some((package, version)) = line
            .strip_prefix("JANITOR_FIX ")
            .and_then(|value| value.split_once('='))
        else {
            continue;
        };

        if targets.len() >= LIMIT {
            break;
        }

        if version.len() <= 256
            && version.starts_with(|character: char| character.is_ascii_digit())
            && version
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b".+~:-".contains(&byte))
            && packages.contains_key(package)
        {
            targets.insert(package, version);
        }
    }

    targets
}

fn meets_version(installed: &str, required: &str) -> Result<bool> {
    match Command::new("/usr/bin/dpkg")
        .args(["--compare-versions", installed, "ge", required])
        .status()?
        .code()
    {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err("dpkg could not compare package versions".into()),
    }
}

pub fn request(report: &str, installed: &str) -> Result<()> {
    let packages = versions(installed);
    let mut requests = String::new();

    for (name, version) in targets(report, &packages) {
        if !meets_version(packages[name], version)? {
            requests.push_str(&format!("{name}={version}\n"));
        }
    }

    if !requests.is_empty() {
        File::create_new(REQUEST)?.write_all(requests.as_bytes())?;
        println!("Requesting an immediate unattended-upgrades run.");
    }

    Ok(())
}

pub fn apply() -> Result<()> {
    // The privileged step checks only for a signal. Agent text never becomes a root command argument.
    match fs::symlink_metadata(REQUEST) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Ok(metadata) if metadata.is_file() => {}
        _ => return Err("invalid review request".into()),
    }

    let status = Command::new("/usr/bin/systemctl")
        .env_clear()
        .args(["start", "janitor-patch.service"])
        .status()?;

    if !status.success() {
        return Err("automatic patch failed, see janitor-patch.service".into());
    }

    Ok(())
}

pub fn verify() -> Result<()> {
    if !Path::new(REQUEST).try_exists()? {
        return Ok(());
    }

    let installed = installed_packages()?;
    let packages = versions(&installed);

    for line in fs::read_to_string(REQUEST)?.lines() {
        let (name, required) = line.split_once('=').ok_or("invalid review request")?;

        match packages.get(name) {
            Some(version) if meets_version(version, required)? => {
                println!("UPDATED {name} to {version} (required {required})")
            }
            Some(version) => {
                println!("ACTION REQUIRED: {name} remains at {version}, needs {required}")
            }
            None => println!("ACTION REQUIRED: cannot verify {name}"),
        }
    }

    if Path::new("/run/reboot-required").try_exists()? {
        println!("ACTION REQUIRED: reboot pending");
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_accepts_known_packages_and_version_strings() {
        let report = "CRITICAL\nJANITOR_FIX apt=2.1\nJANITOR_FIX libssl:amd64=1:3.0~rc1-2+deb12u1\nJANITOR_FIX unknown=3\nJANITOR_FIX apt=2;echo\nJANITOR_FIX apt=--help";
        assert_eq!(
            targets(report, &versions("apt=2\nlibssl:amd64=1.0")),
            BTreeMap::from([("apt", "2.1"), ("libssl:amd64", "1:3.0~rc1-2+deb12u1")])
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn debian_version_order_includes_epochs_and_prereleases() {
        assert!(meets_version("1:1.0", "9.0").unwrap());
        assert!(meets_version("2.0", "2.0").unwrap());
        assert!(!meets_version("2.0~rc1", "2.0").unwrap());
    }

    #[test]
    fn skips_incomplete_or_unrecognized_reviews() {
        for status in ["INCOMPLETE", "NO CONFIRMED ISSUES", "CRITICAL?", ""] {
            assert!(
                targets(&format!("{status}\nJANITOR_FIX apt=2"), &versions("apt=1")).is_empty()
            );
        }
    }
}
