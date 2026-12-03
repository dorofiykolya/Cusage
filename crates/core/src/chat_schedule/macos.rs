use super::*;
use directories::BaseDirs;
use std::path::PathBuf;

const LABEL: &str = "app.cusage.chat-sync";
fn path() -> Result<PathBuf> {
    Ok(BaseDirs::new()
        .context("Cannot locate the user home folder")?
        .home_dir()
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist")))
}
fn domain() -> String {
    format!("gui/{}", unsafe { libc::getuid() })
}
fn plist(exe: &Path) -> Result<String> {
    let path = exe.to_str().context("Unsupported executable path")?;
    ensure!(
        path.chars().all(|c| !c.is_control()),
        "Unsupported executable path"
    );
    let path = path
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Label</key><string>{LABEL}</string>
<key>ProgramArguments</key><array><string>{path}</string><string>chats</string><string>code</string><string>sync</string><string>tick</string></array>
<key>StartInterval</key><integer>300</integer><key>RunAtLoad</key><true/>
<key>ProcessType</key><string>Background</string>
</dict></plist>"#
    ))
}
pub(super) fn active() -> bool {
    execute(
        Command::new("/bin/launchctl")
            .arg("print")
            .arg(format!("{}/{LABEL}", domain())),
    )
    .is_ok()
}
fn unload() -> Result<()> {
    if active() {
        execute(
            Command::new("/bin/launchctl")
                .arg("bootout")
                .arg(format!("{}/{LABEL}", domain())),
        )?;
    }
    Ok(())
}
pub(super) fn install(exe: &Path) -> Result<()> {
    let path = path()?;
    let content = plist(exe)?;
    if fs::read(&path).ok().as_deref() == Some(content.as_bytes()) && active() {
        return Ok(());
    }
    unload()?;
    write_file(&path, content.as_bytes())?;
    execute(
        Command::new("/bin/launchctl")
            .arg("bootstrap")
            .arg(domain())
            .arg(&path),
    )
}
pub(super) fn remove() -> Result<()> {
    unload()?;
    remove_file(&path()?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn plist_keeps_paths_with_spaces_and_xml_characters_in_one_argument() {
        let text = super::plist(std::path::Path::new(
            "/Applications/A & <B>.app/Contents/MacOS/cusage",
        ))
        .unwrap();
        assert!(text.contains(
            "<string>/Applications/A &amp; &lt;B&gt;.app/Contents/MacOS/cusage</string>"
        ));
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), text).unwrap();
        assert!(std::process::Command::new("/usr/bin/plutil")
            .arg("-lint")
            .arg(file.path())
            .status()
            .unwrap()
            .success());
    }
}
