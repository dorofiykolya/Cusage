use super::*;
use std::path::PathBuf;

fn powershell(script: &str, exe: Option<&Path>) -> Result<()> {
    let shell = PathBuf::from(std::env::var_os("SystemRoot").context("Missing Windows directory")?)
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut command = Command::new(shell);
    let prelude = r#"$ErrorActionPreference='Stop'; $user=[Security.Principal.WindowsIdentity]::GetCurrent(); $name='Cusage-ChatSync-'+$user.User.Value;
function CurrentPrincipal([string]$account) {
    if (!$account) { return $false }
    if ($account -in @($user.Name,$user.User.Value)) { return $true }
    try {
        $sid=([Security.Principal.NTAccount]::new($account)).Translate([Security.Principal.SecurityIdentifier])
        return $sid.Value -eq $user.User.Value
    } catch { return $false }
}
function ValidSchedule($task) {
    if (!$task -or $task.State -eq 'Disabled' -or @($task.Triggers).Count -ne 1) { return $false }
    $trigger=$task.Triggers[0]
    return ($trigger.Enabled -ne $false -and $trigger.Repetition.Interval -eq 'PT5M' -and
        (CurrentPrincipal $task.Principal.UserId) -and
        $task.Principal.RunLevel -ne 'Highest' -and (Test-Path -LiteralPath $task.Actions[0].Execute -PathType Leaf))
}
"#;
    command
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("{prelude}{script}"));
    if let Some(exe) = exe {
        command.env("CUSAGE_SCHEDULE_EXECUTABLE", exe);
    }
    execute(&mut command)
}
const MAKE_TASK: &str = r#"
$exe=$env:CUSAGE_SCHEDULE_EXECUTABLE
$argument=if ([IO.Path]::GetFileName($exe) -eq 'cusage.exe') { 'chats code sync tick' } else { '--chat-sync-tick' }
$action=New-ScheduledTaskAction -Execute $exe -Argument $argument
$trigger=New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(1) -RepetitionInterval (New-TimeSpan -Minutes 5)
$settings=New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable -MultipleInstances IgnoreNew
$principal=New-ScheduledTaskPrincipal -UserId $user.User.Value -LogonType Interactive -RunLevel Limited
$definition=New-ScheduledTask -Description 'Sync local Claude Code chats between the selected Cusage profiles.' -Action $action -Trigger $trigger -Settings $settings -Principal $principal
"#;
const REGISTER: &str = r#"
$old=Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue
if ((ValidSchedule $old) -and $old.Actions[0].Execute -eq $exe -and $old.Actions[0].Arguments -eq $argument) { exit 0 }
Register-ScheduledTask -TaskName $name -InputObject $definition -Force | Out-Null
"#;
pub(super) fn active() -> bool {
    powershell(
        "$task=Get-ScheduledTask -TaskName $name; if (!(ValidSchedule $task)) { exit 1 }",
        None,
    )
    .is_ok()
}
pub(super) fn install(cli: &Path) -> Result<()> {
    let desktop = cli.with_file_name("cusage-desktop.exe");
    powershell(
        &format!("{MAKE_TASK}{REGISTER}"),
        Some(if desktop.is_file() { &desktop } else { cli }),
    )
}
pub(super) fn remove() -> Result<()> {
    powershell("if (Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue) { Unregister-ScheduledTask -TaskName $name -Confirm:$false }",None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_accepts_the_five_minute_user_task_definition() -> Result<()> {
        // Build the actual task definition without registering anything with the user's scheduler.
        let check = "if (!(ValidSchedule $definition) -or $action.Arguments -ne '--chat-sync-tick') { throw 'Invalid Code sync task definition' }";
        powershell(
            &format!("{MAKE_TASK}{check}"),
            Some(&std::env::current_exe()?),
        )
    }
}
