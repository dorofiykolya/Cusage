# Cusage

A local dashboard and CLI for people who use several Claude subscriptions. See which account has room for another session, when its limits reset, and what Claude shows about its next payment. Open a project in Claude Code under the account you choose.

**[Download Cusage](https://github.com/dorofiykolya/Cusage/releases/latest)** · [Український посібник](docs/uk.md) · [Report an issue](https://github.com/dorofiykolya/Cusage/issues/new/choose) · [Contribute](CONTRIBUTING.md)

![Cusage in dark mode showing two usage windows for a sample account](docs/images/dashboard.png)

## Install

| Platform | Download from the release | Getting started |
| --- | --- | --- |
| macOS on Apple Silicon or Intel | `.dmg` for `arm64` or `x86_64` | Drag **Cusage** to Applications and open it. |
| Windows x64 | `.msi` | Run the installer, then open **Cusage**. The desktop interface uses Microsoft Edge WebView2. |
| Linux x86_64 or arm64 | `.AppImage` or `.deb` | Make the AppImage executable and launch it, or install the matching Debian package with `sudo apt install ./filename.deb` using the actual filename. |

**First launch on macOS.** The current macOS release has an ad hoc signature and lacks Apple notarization. If Gatekeeper shows **“Cusage.app” Not Opened**, click **Done**. If you trust your copy from this project's GitHub release or Homebrew tap, open **System Settings → Privacy & Security**, scroll to the message naming **Cusage**, and click **Open Anyway**. Choose **Open** when prompted. macOS remembers this choice for the app. The CLI can prompt separately, and managed Macs may require an administrator. [Apple’s guide to opening downloaded apps](https://support.apple.com/en-us/102445)

The GUI and CLI come together. Select **CLI guide** in the left menu. The guide opens in the right pane, where you can copy commands that work from any directory. Select an account to return to its details. **Enable cusage command** makes the short name available in a new terminal. The guide previews the user-level PATH or shell configuration change.

**Homebrew on macOS**

```sh
brew tap dorofiykolya/cusage https://github.com/dorofiykolya/Cusage.git
brew install --cask dorofiykolya/cusage/cusage
```

**Chocolatey on Windows** — download the `.nupkg` from the release into an empty folder. From PowerShell in that folder run:

```powershell
choco install cusage --source="$PWD" --yes
```

The release also includes portable archives and a `SHA256SUMS` file. On Linux, the portable binaries and Debian package require GTK 3 and WebKitGTK 4.1. On distributions with restricted FUSE support, use the Debian package where available. Windows builds currently ship without a publisher certificate.

## Connect your accounts

Open Cusage and choose **Sign in to Claude**. To add another account later, click **+**. Your default browser opens the official Claude sign-in page. Choose the subscription you want to connect there, then return to Cusage. Once Claude confirms your identity, the account appears in the sidebar. You can rename it and choose a project folder in **Settings**.

Cusage uses the official Claude Code client for this sign-in and checks for the client included in supported Claude Desktop and VS Code installations. With Claude Code 2.x starting at 2.1.273, opening the account overview fetches its subscription limits using Claude’s built-in `/usage` report. You can work in Claude Desktop, VS Code or your browser. The overview checks again when its readings are 15 minutes old while it is visible. Choose **Refresh limits** or run `cusage refresh <id>` to check immediately. The report includes the windows and reset times that Claude publishes for that subscription. [Claude Code usage report](https://code.claude.com/docs/en/agent-sdk/typescript#sdkusagereport)

### Account details

The overview shows the subscription tier, verified email and organization reported for the selected account. Expand its details to see the sign-in method, provider, CLI version, profile folders, analytics setting and login expiry when available. A browser-only connection shows its verified email and any plan, price or renewal information collected from Billing.

When Claude reports usage credits, Cusage shows whether they are enabled and the reported spend, monthly cap, currency and utilization. These charges are separate from the price of the subscription. The last observation time accompanies the credit reading. Claude also supplies the scope and status of individual quota windows. [Claude usage report](https://code.claude.com/docs/en/agent-sdk/typescript#sdkusagereport)

The profile settings section shows values explicitly saved for that account’s isolated Claude Code profile. These can include its model, reasoning effort, language, output style, permission mode, update channel, thinking mode, automatic memory, fast mode and history retention. The CLI reads the same information with `cusage show <id>`. To fetch current values use `cusage refresh <id>`. Both commands support `--json`. JSON output includes the account email, organization identifiers and local paths, so redact it before sharing in a public issue. [Claude Code settings](https://code.claude.com/docs/en/settings)

### Sync usage from Claude Desktop and the browser

Use the browser extension if you want background updates from the subscription’s Usage page or plan and renewal details from Billing. You can also connect this way on a computer without Claude Code.

1. Choose the browser extension option during sign-in, or open the connected account’s **Settings** and enable the browser connection. Use a separate Chrome, Chromium or Edge profile for each login.
2. Open `chrome://extensions` or `edge://extensions`, enable developer mode and choose **Load unpacked**. Select the extension directory shown by Cusage.
3. In that browser profile, use the extension’s **Open Usage** action and sign in to Claude. The collector recognizes the English Usage and Billing labels.
4. In the extension, choose **Verify email**, check the address and click **Connect profile**. By default Cusage matches the verified email or creates a new account for it. If you already made a named local record for this account, select it from the list. Enable Billing to include your subscription details.

While that browser profile is running, the extension refreshes its Usage tab and optional Billing tab about every five minutes. Cusage can be closed. Reopen it or run `cusage list` to see the latest observations. The extension menu offers refresh, pause and disconnect. A changed identity pauses collection. The dashboard shows when each reading was taken.

### Remove an account

Select the account in the sidebar, open **Settings → Profile → Remove account**, and confirm its name in the dialog. If you have a record awaiting its first sign-in, **Remove account** is on its sign-in screen.

Cusage removes the local account, its saved quota and billing readings, and its browser and workspace links. Your Claude subscription, project files and Claude Code profile (including its login and conversations) stay available. From a terminal, use `cusage list` to find the ID, then run `cusage remove <id>`. Scripts can pass `--yes` to confirm.

## What the numbers mean

| Reading | What Cusage shows |
| --- | --- |
| Limits | The percentage remaining in each reported window, including five-hour, weekly and recognized model-specific limits. Personal subscriptions publish quota percentages. Exact remaining token counts are unavailable. |
| Scheduled resets | A countdown when Claude’s displayed time can be resolved. Ambiguous text is preserved. When a window expires, Cusage waits for fresh data. |
| One-time reset | Available, unavailable or unknown, according to what the Usage page explicitly offers. Redeem it in Claude. |
| Billing | The plan, displayed price and billing period, and next renewal if present. Mobile stores may manage the actual charge. |

The ring beside each account shows its lowest known remaining quota. Its center identifies the period. The two figures under the name show both windows. Green, amber and coral indicate above 45%, up to 45%, and up to 15% remaining. A dashed ring means neither window has a current percentage.

The collector recognizes English labels on personal subscription pages. Workspace names, account identifiers and amounts shown by Claude keep their original spelling. Use the globe in the sidebar to choose English, Spanish, Portuguese, Italian, German, Ukrainian or French. The appearance icon beside it switches between system, light and dark themes. [Claude usage limits](https://support.claude.com/en/articles/11647753-how-do-usage-and-length-limits-work) · [Subscription invoices](https://support.claude.com/en/articles/16607638-understanding-your-pro-max-or-ultra-plan-invoices)

## Work on the same project with different accounts

Create two Cusage accounts and choose the same project folder in each account’s settings. Sign in to Claude Code once for each profile. Use the account’s Claude Code launch action to open the configured project. Each launch sets a separate `CLAUDE_CONFIG_DIR`. The project files and Git working tree are shared, so the next account sees the edits left on disk. The ordinary **Open Claude** action opens Claude Desktop with its current session, or Claude in your default browser if the desktop app is unavailable.

The same workflow is available from a terminal, including the VS Code integrated terminal. Install the official `claude` command for this integration. `code login` opens Claude’s authentication flow. `code run` verifies the account before launching, uses the configured folder if present and otherwise uses your terminal’s current directory. Claude Code can supply usage windows through its status line after a model response. [Claude Code settings](https://code.claude.com/docs/en/settings) · [Status line fields](https://code.claude.com/docs/en/statusline#rate-limit-usage)

```sh
cusage add Work
cusage list
cusage code workspace work "/absolute/path/to/project"
cusage code login work
cusage code run work
cusage show work --json
cusage watch work --interval 5
```

Use the ID printed by `add`. Display names can change. `cusage --help` lists commands and `cusage --lang fr list` overrides the saved language for one command. JSON field names stay the same in every language. **CLI guide** in the GUI fills in the selected account ID and quotes the path for your shell.

## Updates and local data

The desktop app checks GitHub Releases at startup and every six hours. On supported installations, enable automatic updates in **Updates** to download signed releases and install them after two minutes of inactivity. Unsaved forms pause installation. You can also check, download and install a release manually. See **Updates** in the GUI for the controls available to your installation. A release upgrades the GUI and its bundled CLI together. For a Debian package, download the new `.deb` and run `sudo apt install ./filename.deb`. For a local Chocolatey installation, download the new `.nupkg` and run `choco upgrade cusage --source="$PWD"`. The Homebrew tap tracks the latest stable release.

Cusage stores observations, account links and preferences in the operating system’s per-user data directory. The GUI and CLI read the same SQLite database. The extension sends recognized usage and billing fields to the local CLI via browser native messaging. Claude handles authentication in its own clients. The dashboard needs no Cusage account or hosted database. `CUSAGE_DATA_DIR` selects a different absolute data directory for development. The browser’s native host, GUI and CLI need the same setting.

## Troubleshooting and development

- **No limits after sign-in** — select the account, open **Overview** and choose **Refresh limits**. If the installed Claude Code predates 2.1.273, update it or connect the browser extension. For a browser-only account, open the extension in its paired profile and select **Refresh**. Individual windows appear when Claude reports them.
- **Browser cannot reach Cusage** — open the app and rerun browser setup, especially after moving a portable install. Reload the unpacked extension on the browser’s extensions page after an upgrade. Sandboxed Linux browsers may require native messaging support from their distributor.
- **Billing or resets are unknown** — check what the signed-in Usage and Billing pages actually display. Include a redacted description of the labels if Cusage misses a field. A screenshot with synthetic data is ideal.
- **Contribute or report a problem** — use the [issue forms](https://github.com/dorofiykolya/Cusage/issues/new/choose), [development guide](CONTRIBUTING.md), [release guide](docs/releases.md) or [private security reporting](SECURITY.md).

Cusage is an independent community project distributed under the [MIT license](LICENSE). Claude is a product of Anthropic.
