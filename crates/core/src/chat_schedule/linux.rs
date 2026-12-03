use super::*;
use directories::BaseDirs;
use std::path::PathBuf;

const NAME: &str = "cusage-chat-sync.timer";
const TIMER: &str = "[Unit]\nDescription=Check for new local Claude Code conversations\n[Timer]\nOnActiveSec=1min\nOnUnitActiveSec=5min\nAccuracySec=5s\n[Install]\nWantedBy=timers.target\n";
fn dir() -> Result<PathBuf> {
    Ok(BaseDirs::new()
        .context("Missing user configuration directory")?
        .config_dir()
        .join("systemd/user"))
}
fn systemctl(args: &[&str]) -> Result<()> {
    execute(Command::new("systemctl").arg("--user").args(args))
}
pub(super) fn active() -> bool {
    systemctl(&["is-enabled", "--quiet", NAME]).is_ok()
        && systemctl(&["is-active", "--quiet", NAME]).is_ok()
}
fn unit_string(path: &Path) -> Result<String> {
    let value = path.to_str().context("Unsupported schedule path")?;
    ensure!(
        value.chars().all(|c| !c.is_control()),
        "Unsupported schedule path"
    );
    Ok(value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%"))
}
fn service(exe: &Path, data: &Path) -> Result<String> {
    let exe = unit_string(exe)?.replace('$', "$$");
    let data = unit_string(data)?;
    Ok(format!("[Unit]\nDescription=Sync selected Cusage profiles\n[Service]\nType=oneshot\nEnvironment=\"CUSAGE_DATA_DIR={data}\"\nExecStart=\"{exe}\" chats code sync tick\n"))
}
pub(super) fn install(exe: &Path) -> Result<()> {
    let dir = dir()?;
    let svc = dir.join("cusage-chat-sync.service");
    let timer = dir.join(NAME);
    let content = service(exe, &crate::data_dir()?.canonicalize()?)?;
    if fs::read(&svc).ok().as_deref() != Some(content.as_bytes())
        || fs::read(&timer).ok().as_deref() != Some(TIMER.as_bytes())
    {
        write_file(&svc, content.as_bytes())?;
        write_file(&timer, TIMER.as_bytes())?;
        systemctl(&["daemon-reload"])?;
    }
    systemctl(&["enable", "--now", NAME])
}
pub(super) fn remove() -> Result<()> {
    let dir = dir()?;
    if dir.join(NAME).exists() {
        systemctl(&["disable", "--now", NAME])?;
    }
    remove_file(&dir.join(NAME))?;
    remove_file(&dir.join("cusage-chat-sync.service"))?;
    systemctl(&["daemon-reload"])
}
#[cfg(test)]
mod tests {
    #[test]
    fn quoted_unit_does_not_expand_variables_or_specifiers_in_path() {
        assert!(super::service(
            std::path::Path::new("/opt/My $HOME 10%/cusage"),
            std::path::Path::new("/home/test/Data")
        )
        .unwrap()
        .contains("ExecStart=\"/opt/My $$HOME 10%%/cusage\" chats code sync tick"));
    }
}
