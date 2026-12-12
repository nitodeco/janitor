use crate::{Result, run};
use std::{env, fs, path::Path};

const BINARY: &str = "/usr/local/bin/janitor";
const SYSTEMCTL: &str = "/usr/bin/systemctl";
const TIMERS: [&str; 2] = ["janitor-patch.timer", "janitor-review.timer"];

fn validate(time: &str, agent_path: Option<&str>, uid: u32) -> Result<()> {
    if !matches!(
        time.as_bytes(),
        [b'0'..=b'1', b'0'..=b'9', b':', b'0'..=b'5', b'0'..=b'9']
            | [b'2', b'0'..=b'3', b':', b'0'..=b'5', b'0'..=b'9']
    ) {
        return Err("expected a local time in HH:MM format".into());
    }

    if let Some(path) = agent_path
        && (!path.starts_with('/')
            || !path
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"/.-_+".contains(&byte)))
    {
        return Err("use an absolute agent path without spaces or special characters".into());
    }

    if uid == 0 || uid == u32::MAX {
        return Err("install with sudo from the non-root review account".into());
    }

    Ok(())
}

fn timer(calendar: &str) -> String {
    format!(
        "[Timer]\nOnCalendar={calendar}\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n"
    )
}

fn service(options: &str) -> String {
    format!(
        "[Unit]\nWants=network-online.target\nAfter=network-online.target\n\n[Service]\nType=oneshot\n{options}\n"
    )
}

pub fn patch_only() -> Result<()> {
    install_units(None, None)
}

pub fn install(agent_path: Option<&str>, time: &str) -> Result<()> {
    let uid = env::var("SUDO_UID")
        .map_err(|_| "run install via sudo from the review account")?
        .parse()?;
    validate(time, agent_path, uid)?;

    install_units(agent_path, Some((uid, time)))
}

fn install_units(agent_path: Option<&str>, review_settings: Option<(u32, &str)>) -> Result<()> {
    for path in [
        "/run/systemd/system",
        "/usr/bin/unattended-upgrade",
        SYSTEMCTL,
    ]
    .into_iter()
    .chain(agent_path)
    {
        if !Path::new(path).try_exists()? {
            return Err(format!("missing required path: {path}").into());
        }
    }

    if env::current_exe()? != Path::new(BINARY) {
        run(
            "/usr/bin/install",
            &[
                "-D",
                "-m",
                "0755",
                &format!("/proc/{}/exe", std::process::id()),
                BINARY,
            ],
        )?;
    }

    let patch = service(&format!(
        "Environment=DEBIAN_FRONTEND=noninteractive\nExecStart={BINARY} patch"
    ));
    fs::write("/etc/systemd/system/janitor-patch.service", patch)?;
    fs::write(
        "/etc/systemd/system/janitor-patch.timer",
        timer("*-*-* 00/6:00:00"),
    )?;

    let timers = if let Some((uid, time)) = review_settings {
        install_review(agent_path, uid, time)?;
        &TIMERS[..]
    } else {
        let timer = "/etc/systemd/system/janitor-review.timer";
        if Path::new(timer).try_exists()? {
            run(SYSTEMCTL, &["disable", "--now", TIMERS[1]])?;
            fs::remove_file(timer)?;
        }

        let service = "/etc/systemd/system/janitor-review.service";
        if Path::new(service).try_exists()? {
            fs::remove_file(service)?;
        }

        &TIMERS[..1]
    };

    run(SYSTEMCTL, &["daemon-reload"])?;
    for action in ["enable", "restart"] {
        run(SYSTEMCTL, &[&[action][..], timers].concat())?;
    }

    run(SYSTEMCTL, &["list-timers", "janitor-*"])
}

fn install_review(agent_path: Option<&str>, uid: u32, time: &str) -> Result<()> {
    let directory = agent_path
        .and_then(|path| Path::new(path).parent())
        .and_then(Path::to_str)
        .map(|path| format!("{path}:"))
        .unwrap_or_default();
    let argument = agent_path
        .map(|path| format!(" {path}"))
        .unwrap_or_default();
    let review = service(&format!(
        "User={uid}
Environment=PATH={directory}/usr/local/bin:/usr/bin:/bin
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=full
RuntimeDirectory=janitor-review
RuntimeDirectoryMode=0700
TimeoutStartSec=30min
ExecStart={BINARY} scheduled-review{argument}
ExecStartPost=+{BINARY} apply-review
ExecStartPost={BINARY} verify-review"
    ));
    fs::write("/etc/systemd/system/janitor-review.service", review)?;
    fs::write(
        "/etc/systemd/system/janitor-review.timer",
        timer(&format!("*-*-* {time}:00")),
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_local_clock_boundaries() {
        for time in ["00:00", "03:00", "19:59", "23:59"] {
            assert!(validate(time, Some("/home/user/.local/bin/codex"), 1000).is_ok());
        }
    }

    #[test]
    fn rejects_invalid_schedules_and_unit_injection() {
        for time in ["24:00", "10:60", "1:30", "12:00\nOnBootSec=1"] {
            assert!(validate(time, None, 1000).is_err());
        }
        for path in [
            "codex",
            "/bin/%u",
            "/tmp/file\nUser=root",
            "/bin/cli --flag",
        ] {
            assert!(validate("03:00", Some(path), 1000).is_err());
        }
        assert!(validate("03:00", None, 0).is_err());
    }
}
