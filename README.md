# Cusage

A local dashboard and CLI for people who use several Claude subscriptions. See which account has room for another session, when its limits reset, and what Claude shows about its next payment. Open a project in Claude Code under the account you choose.

**[Download Cusage](https://github.com/dorofiykolya/Cusage/releases/latest)** · [Український посібник](docs/uk.md) · [Report an issue](https://github.com/dorofiykolya/Cusage/issues/new/choose) · [Contribute](CONTRIBUTING.md)

![Cusage Dashboard showing five sample accounts with separate reset times for their five-hour and weekly quotas](docs/images/dashboard.png)

## Install

| Platform | Download from the release | Getting started |
| --- | --- | --- |
| macOS on Apple Silicon or Intel | `.dmg` for `arm64` or `x86_64` | Drag **Cusage** to Applications and open it. |
| Windows x64 | `.msi` | Run the installer, then open **Cusage**. The desktop interface uses Microsoft Edge WebView2. |
| Linux x86_64 or arm64 | `.AppImage` or `.deb` | Make the AppImage executable and launch it, or install the matching Debian package with `sudo apt install ./filename.deb` using the actual filename. |

**First launch on macOS.** The current macOS release has an ad hoc signature and lacks Apple notarization. If Gatekeeper shows **“Cusage.app” Not Opened**, click **Done**. If you trust your copy from this project's GitHub release or Homebrew tap, open **System Settings → Privacy & Security**, scroll to the message naming **Cusage**, and click **Open Anyway**. Choose **Open** when prompted. macOS remembers this choice for the app. The CLI can prompt separately, and managed Macs may require an administrator. [Apple’s guide to opening downloaded apps](https://support.apple.com/en-us/102445)

The GUI and CLI come together. Click **Menu** just below **Sync** at the foot of the sidebar, then choose **CLI guide**. The guide opens in the right pane, where you can copy commands that work from any directory. Select an account to return to its details. **Enable cusage command** makes the short name available in a new terminal. The guide previews the user-level PATH or shell configuration change.

On first launch, use the globe menu to choose the language for Cusage and its walkthroughs. Then select a walkthrough or skip straight to your accounts. The three demos cover connecting an account, continuing a Code chat under another subscription, and handing a task to a running session on macOS. You can pause, move one step at a time, and jump to the matching screen. The demos work offline and use fictional accounts.

Open **Menu → How to use Cusage → Getting started** to replay a demo. **What’s new** reopens the release overview. Upgrades show it once and include highlights since your last recorded version. For illustrated instructions, pick a topic in the same guide or choose **How to use this** beside a control. Click a picture to enlarge it and press Escape to close it.

To enlarge the text and controls, open **Menu → Appearance → Interface zoom** and choose a percentage. You can do this before connecting your first account. Cusage remembers the zoom for all accounts on this device. Choose **100%** to restore the original size. For keyboard shortcuts, hold **⌘** on macOS or **Ctrl** on Windows and Linux and press **+**, **−** or **0** to zoom in, zoom out or reset.

On macOS, open **Menu → Appearance** and turn on **Show Cusage in the macOS menu bar**. Click the three-bar icon to bring Cusage forward, even after minimizing or closing its window. Cusage remembers the setting. Turn it off in the same menu or press **⌘Q** to quit the app.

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

### Compare accounts

When you start Cusage with saved accounts, **Dashboard** opens on the right. Each five-hour and weekly quota has its own countdown beneath the bar when Claude reports a reset time. If a model limit resets first for an account, its countdown appears under the account name. The card at the top shows the earliest known reset across all accounts. Select an account in the left sidebar to inspect its limits, chats and settings. Click **Dashboard** above the account list to return to the comparison.

Click the **refresh arrow beside +** to fetch fresh limits for all connected accounts, including accounts hidden by search. The status under **Accounts** shows progress, failures and which profiles still need a connection. For browser-only accounts, keep the linked Chrome or Edge profile open with Cusage collection enabled. The extension checks for refresh requests once a minute. If you already use the unpacked extension, reload it once on the browser’s extensions page after updating Cusage.

With a long list, enter part of an account name or email in the sidebar search. The count shows how many accounts match out of the total. Hover over a shortened name to read it in full.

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

Cusage removes the local account, its imported chat library, saved quota and billing readings, and its browser and workspace links. Your Claude subscription, project files and Claude Code profile (including its login and conversations) stay available. Desktop, browser and editor profile files also remain on disk. On Windows, Cusage stores native Desktop profiles under `%USERPROFILE%\.cusage\launch-profiles` by default so they survive a Claude Desktop reinstall. To end a Chat session on this computer, sign out in its dedicated window before removing the account. From a terminal, use `cusage list` to find the ID, then run `cusage remove <id>`. Scripts can pass `--yes` to confirm.

## What the numbers mean

| Reading | What Cusage shows |
| --- | --- |
| Limits | The percentage remaining in each reported window, including five-hour, weekly and recognized model-specific limits. Personal subscriptions publish quota percentages. Exact remaining token counts are unavailable. |
| Scheduled resets | A countdown when Claude’s displayed time can be resolved. Ambiguous text is preserved. When a window expires, Cusage waits for fresh data. |
| One-time reset | Available, unavailable or unknown, according to what the Usage page explicitly offers. Redeem it in Claude. |
| Billing | The plan, displayed price and billing period, and next renewal if present. Mobile stores may manage the actual charge. |

Expand a five-hour or weekly window to compare the share of the period elapsed with the share of quota used at the last reading. For example, halfway through a week you might already have used 65% of the weekly quota. The comparison also appears in `cusage show <id>` when the reset time is known and still ahead.

The two bars under each account name show how much of the five-hour and weekly quotas remains. Each bar is green above 45%, amber above 15% through 45%, and coral at 15% or less. A dash means the current reading for that period is unavailable. A value of 0% means the quota is exhausted.

The collector recognizes English labels on personal subscription pages. Workspace names, account identifiers and amounts shown by Claude keep their original spelling. Open **Menu** and use the globe to choose English, Spanish, Portuguese, Italian, German, Ukrainian or French. The theme selector in the same menu switches between system, light and dark themes. [Claude usage limits](https://support.claude.com/en/articles/11647753-how-do-usage-and-length-limits-work) · [Subscription invoices](https://support.claude.com/en/articles/16607638-understanding-your-pro-max-or-ultra-plan-invoices)

## Open Claude with the selected account

Click the window-and-arrow button at the right of an account in the sidebar to open its Claude Desktop profile. You can keep another account’s settings or the sync history open in Cusage.

For the other launch options, select the account and open **Overview → Workspace**.

- **Open Claude** opens or activates a Claude Desktop profile dedicated to that Cusage account on supported installations. On first use, sign in with the account shown in Cusage.
- **Open in browser** opens Claude in a separate, saved Chrome, Edge or Chromium profile for the account. Cusage also uses this route when it cannot launch a supported isolated Desktop installation.
- **Open in VS Code** opens the configured project in a separate editor window with the account’s verified Claude Code profile. Choose the project folder when prompted. The window can use your installed VS Code extensions. If needed, install the official Claude Code extension there.

**First Desktop sign-in with other windows open.** Enter the address in the new Claude window and choose **Continue with email**. Open the link in Claude’s email on your phone. Enter the code shown on the phone on the computer screen where you requested the email. If Claude opened a browser for sign-in, complete the steps there, then check the email address in the intended Desktop window. Use your organization’s sign-in if it requires SSO. [Claude’s sign-in instructions](https://support.claude.com/en/articles/13189465-log-in-to-your-claude-account)

**Already signed in to another Cusage window on macOS?** Open **Code** in the window where sign-in succeeded. In Cusage, select the account you signed in to and choose **Link an open Desktop window…**. Review the two account names, then choose **Link window**. From then on, **Open Claude** for that account opens the verified window. The other account uses the selected account’s former Desktop profile. Each profile keeps its files and session. Cusage checks the account and organization before offering the switch.

The terminal equivalent is `cusage desktop bind-window <account>`. It shows the matching windows and asks for confirmation. For scripts, `--json` previews the choices. Pass the selected receipt back with `--confirm <receipt>`.

Chat and Claude Code have separate sign-ins. Complete Chat sign-in once per account in each app you use. On later launches the same profile keeps its Chat session until Claude asks you to sign in again.

### Shared Desktop launchers on macOS

Open **Menu → Desktop launchers** and create a launcher named `Work`. Choose a coloured letter, a Claude icon with a badge, or your own picture. Choose the default Desktop account for a shortcut to your ordinary Claude sign-in. For a new profile, open the launcher and follow the first Desktop sign-in steps above. Finder and Spotlight show the launchers in `~/Applications`. Drag a launcher to the Dock for quick access. A running Claude window uses Claude’s own icon.

Each launcher opens its own Desktop account folder. The **Code** tabs share the local `~/.claude` setup, including settings, skills, hooks, memory, local transcript storage and the running session list. Choose this mode for accounts between which you want to share that data. The existing **Open Claude** action on an individual Cusage account uses its isolated profile. A launcher’s name is a label you choose. Check the signed-in address in its window.

```sh
cusage desktop add Work --icon claude --color 2E9D6A
cusage desktop add Personal --default
cusage desktop open Work
cusage desktop list
cusage desktop peers
```

In **Desktop launchers**, you can change an icon, rename a launcher, quit a window, remove its shortcut, and diagnose or repair launchers. Renaming preserves the original profile folder. Run `cusage desktop list` to see the folder each launcher opens, or use `--json` to read its `profile_folder` field. Removing a shortcut keeps the Desktop data. The CLI’s `quit --all` closes the managed launcher windows and the ordinary Desktop window. Before updating Claude, also close any isolated Cusage windows you opened. Use `remove NAME --delete-data` to move a closed, nondefault profile to Trash after typing its name. The shared Code directory survives either operation. See `cusage desktop --help`.

**Send a message to a running session.** Open a Code session in each launcher. Use `cusage desktop peers` to find the recipient. Ask Claude in the source Code tab to send a specific message to that session. Delivery uses Claude Code’s native session tools where available. To use the optional handoff command, install the plugin in the shared Claude Code setup.

```text
/plugin marketplace add dorofiykolya/Cusage
/plugin install account-handoff@cusage
/account-handoff:handoff Work Ask the release session which tests passed.
```

**Find a saved conversation.** Open the source Cusage account’s **Chats → Claude Code → Find sessions in Claude Desktop…** view. Choose its launcher under **Search in**. To continue in a dedicated Cusage account, select the conversation and verify the destination window. The CLI accepts the same source with `cusage chats code desktop list work --launcher Work` and `cusage chats code desktop continue work personal DESKTOP_SESSION --launcher Work`.

This macOS feature adapts claude-multi-desktop 0.1.3 under the MIT license. The launcher helper ships inside Cusage. It looks for Claude.app in `/Applications` and `~/Applications` and manages shortcuts in `~/Applications`. [Upstream revision](https://github.com/jackson-cmd/claude-multi-desktop/tree/9e0d41915bf616caeb60208ee8725140deee10d8) · [License](third_party/claude-multi-desktop/LICENSE)

### Use one project with two accounts

Choose the same project folder in both accounts’ settings. Launch VS Code or Claude Code from the desired account. Both see the files and uncommitted changes in that folder. Each uses its own Claude Code configuration and sign-in. The terminal command `code run` uses the configured project or your current directory. [Claude Code settings](https://code.claude.com/docs/en/settings) · [VS Code command line](https://code.visualstudio.com/docs/configure/command-line)

```sh
cusage add Work
cusage list
cusage open work
cusage open work --web
cusage code workspace work "/absolute/path/to/project"
cusage code login work
cusage open work --vscode
cusage code run work
cusage show work --json
cusage watch work --interval 5
```

Use the ID printed by `add`. Display names can change. `cusage --help` lists commands and `cusage --lang fr list` overrides the saved language for one command. JSON field names stay the same in every language. **CLI guide** in the GUI fills in the selected account ID and quotes the path for your shell.

## Continue a conversation on another subscription

Select an account in the sidebar and open **Chats**. The tab opens to the local Claude Code sessions in that account’s connected profile.

### Claude Code sessions

**Bring in an existing session from a terminal or VS Code.** Select the connected account that should receive the copies. Open **Chats → Find sessions on this computer…**, find the sessions by title and project, and close them in Claude Code. You can select sessions from several projects in one import, including sessions whose project folders have moved. Confirm the import into the displayed account. The original session files stay in their local profile.

Discovery reads the `projects` folder under your usual Claude Code configuration directory (`~/.claude` by default, or `%USERPROFILE%\.claude` on Windows). If you use a custom `CLAUDE_CONFIG_DIR`, launch Cusage or run the CLI with that absolute directory set. Terminal and compatible VS Code sessions can share this history across logins, so choose the destination account yourself. [Claude Code session storage](https://code.claude.com/docs/en/sessions#where-transcripts-are-stored)

**Switch subscriptions with the session history.**

1. In both accounts’ settings, choose the original project folder. The two profiles share the project files on this computer.
2. Close the session in Claude Code. In the source account’s **Chats** tab, find it by title, select it and choose the destination account.
3. Choose **Continue in new branch**. Cusage starts the official CLI in a terminal with the destination profile and a snapshot of the selected transcript. Type your next message there. Claude assigns the branch its own session ID. To switch back later, select the newer branch under the account where you continued.

**Copy selected** keeps an exact copy of a closed session in the destination profile. Repeating a copy is safe. If the destination already has different messages under that ID, use **Continue in new branch** to keep both histories. To remove sessions from a profile’s active list, select them and choose **Archive selected**. Under **Archived**, you can restore a session or permanently delete its archived main transcript after confirmation.

The transfer includes the main transcript. Project files stay in their original folder. Attachments stored separately, subagent transcripts, credentials and account settings stay in their respective profiles. Claude Code must support listing active sessions and resuming from a transcript path. [Managing sessions across hosts](https://code.claude.com/docs/en/agent-sdk/sessions#resume-across-hosts)

In the CLI, `discover` lists sessions in the local Claude Code profile and `list` shows sessions in the selected Cusage account. Replace `work` and `personal` with IDs from `cusage list`, and `SESSION_ID` with the ID of the session you selected. Add `--json` to either listing command for scripts.

```sh
cusage chats code discover
cusage chats code import work SESSION_ID
cusage chats code list work
cusage chats code continue work personal SESSION_ID
```

### Sync local Code chats between subscriptions

Open **Sync** and click **Choose chats and destinations**. Search for a conversation and check its sources. A conversation found in several places appears once with its sources listed together. The catalog includes connected Code profiles, locally saved Desktop histories and the shared Claude Code history used by the terminal and VS Code. On Mac it also includes the Desktop you open from Finder. A conversation whose transcript is unavailable has a reason beside it.

Select the chats, then select one or more destination accounts. On Mac you can also choose your usual Finder profile as a destination. Preview the changes for each chat and destination, then choose **Sync selected chats**. If a transcript changes before you confirm, review the new preview. You can also start from checked conversations on an account’s **Chats → Claude Code** tab.

![Preview of the selected chats and their destinations](ui/guide-images/en/sync-preview.webp)

In the CLI, list the chat IDs and source labels with `cusage chats code sync catalog`. Use `cusage chats code sync transfer CHAT_ID --to ACCOUNT_ID` to preview a transfer. Repeat `--to` for additional destinations. Run the same command with `--confirm RECEIPT` from the preview to apply it.

**For automatic sharing**, expand **Sync group and schedule**. Choose at least two profiles, including a connected Cusage account. On macOS, one account and **Claude Desktop from Finder** can form a group. Save the schedule to share new chats and replies across the group. Your one-time choice of chats and destinations is independent of this schedule.

![Select accounts and set the schedule](ui/guide-images/en/sync-setup.webp)

1. Before switching subscriptions, close the active Code session and click **Sync all chats now**. This picks up new sessions and new messages.
2. Open a run in **Sync history** to see its time, whether it ran automatically, and which chat changed in which account. A check with no changes still appears. Cusage distinguishes an archive, a deletion confirmed in Cusage, and a copy missing during a successful scan. Removing a chat in one profile preserves the other profiles’ copies. The journal is stored locally. It starts with the first check after upgrading to 0.6 and remains available when you change the selected accounts.
3. Under **Sync results**, select a ready conversation in the destination account. To work with the same files, choose the original project directory.

![An expanded sync run with the chat that changed](ui/guide-images/en/sync-history.webp)

![Current state of each account’s copy](ui/guide-images/en/sync-results.webp)

**Open synced chats in Claude Desktop on Mac.** Select the destination account in Cusage and click **Open Claude**. In a signed-in Desktop profile, open the **Code** tab and click a conversation in the left sidebar. Cusage publishes eligible synced conversations before opening that profile. If it is already running and has changes to load, Cusage offers to restart just that profile. Cancel to keep working. After finishing a conversation, close its session and sync again to share its new messages. [macOS sidebar behavior and supported chats](docs/desktop-code-sidebar.md)

**Use the Desktop app you open from Finder (Cusage 0.8.0).** Open Claude Desktop from Finder or the Dock, sign in and visit **Code**. In Cusage, tick **Claude Desktop from Finder** under **Sync → Sync group and schedule**, choose the Cusage accounts to share with, then save and sync. The Finder checkbox is a separate opt-in from **Select all accounts**. New local Code chats and new replies flow both ways after you finish the session. Enable automatic checks to keep them in sync.

When upgrading from an earlier Cusage version, a managed profile that is still running may need a one-time restart so Finder opens the ordinary Desktop app. The Sync page identifies the profile even if it has no new chats.

After a sync, open Claude Desktop normally from Finder and look in the **Code** sidebar. When an affected profile is already open, the **Sync** page lists its pending changes. Choose **Review restart…** next to the profile you want to refresh and confirm its name. Cancel to return to your work. [Finder enrollment and profile identity](docs/desktop-code-sidebar.md#the-desktop-profile-opened-from-finder-in-cusage-080)

![Open the selected account from Sync](ui/guide-images/en/sync-desktop.webp)

Automatic sync checks every **five minutes**. Cusage registers a per-user launchd agent on macOS, a Windows scheduled task or a systemd user timer on Linux. When registered, checks continue with Cusage closed while you are signed in. If registration is unavailable, the panel reports that checks run while Cusage is open. Custom databases configured through `CUSAGE_DATA_DIR` also use that fallback. You can turn off the schedule or sync manually at any time. A headless process can run due checks with `cusage chats code sync watch`.

The group shares main local Code transcripts. Project files, external attachments and subagent logs stay in their existing directories. Cloud Claude Chat exports use the separate workflow below. In the CLI, use `--all` for the currently connected accounts or pass specific IDs from `cusage list`. Use the run number from the history list in place of `42`.

```sh
cusage chats code sync configure --all --automatic --include-device
cusage chats code sync run
cusage chats code sync history
cusage chats code sync history --run 42
cusage chats code sync status --json
cusage chats code sync configure --clear
```

On macOS, the following commands configure the Finder profile and one connected account, run a sync, and display any pending restarts. Replace `work` with an ID from `cusage list`.

```sh
cusage chats code sync configure work --include-finder --automatic
cusage chats code sync run
cusage chats code sync status
```

For a pending Finder restart, run `cusage chats code sync open-finder` and confirm the prompt. For a Cusage account, run `cusage open <account>`. Both commands accept `--restart-if-needed` for explicit approval in scripts.

### Local conversations from the Code tab in Claude Desktop

1. Close the source Code session in Claude Desktop. In Cusage, select the source account and open **Chats → Find sessions in Claude Desktop…**. Filter by title or project. Each row identifies the default Desktop profile or the profile Cusage opens for the selected account. The default profile can contain conversations from several sign-ins.
2. Choose one conversation, select the destination subscription and click **Continue in Desktop**. On macOS, Cusage opens that account’s dedicated Claude Desktop window. Check the email in the account menu of **that window**. If needed, sign in there with the address shown by Cusage.
3. Return to Cusage and confirm the displayed email. Cusage copies the saved main conversation into the destination’s local Code profile and sends Claude’s session-resume link directly to the window you checked. Follow any prompts in Desktop. When the conversation opens, check the last turn and send your next message there. If Desktop restarted during verification, check the account in its new window and confirm again.

Discovery works on macOS, Windows and Linux when local Desktop session files are present. Opening a session in a **specific Desktop account** currently requires macOS and a version of Claude Desktop that supports session links. Claude Desktop handles sign-in, project access and organization policy. [Anthropic’s guide to continuing a Code session in Desktop](https://code.claude.com/docs/en/desktop#coming-from-the-cli)

If macOS reports that it denied the session request, open **System Settings → Privacy & Security → Automation**. Under the app that made the request, enable access to Claude if it is listed, then retry. [Apple’s guide to Automation permissions](https://support.apple.com/guide/mac-help/mchl07817563/mac)

For a transfer, the original project folder must be available and the saved main conversation must fit in one identifiable local transcript. The list gives a reason for unavailable sessions, including missing history and conversations spread across several transcripts. Remote sessions, cloud sessions and Cowork use other storage. Project files, separately stored attachments and subagent histories remain in their original locations. The source keeps its conversation. New turns belong to the destination copy. If the destination already has another version of the same session, open it there to review its latest messages. If the session link fails after a copy, the copy stays in the selected profile and you can retry.

In a terminal, replace `work` and `personal` with IDs from `cusage list`, and `DESKTOP_SESSION` with the ID printed by the first command. After checking the destination’s email in its Desktop window, type that address when the CLI asks for confirmation.

```sh
cusage chats code desktop list work
cusage chats code desktop continue work personal DESKTOP_SESSION
```

### Claude Chat in Desktop and on the web

1. In **Chats → Claude Chat**, open the source account’s export settings, verify the email in Claude and choose **Export data**. You can also reach that page in Claude under **Settings → Privacy**. Download the export using the link Claude emails you.
2. In Cusage, open **Chats → Claude Chat → Choose export…** and select the original ZIP or its `conversations.json`. Review the titles, select the conversations you want and import them. The original ZIP gives Cusage more information to check the account where available. If the file lacks owner information, check the selected source account yourself.
3. Select one conversation and choose a destination. **Continue in new chat…** saves a text file and opens the destination’s dedicated browser profile. Check the email in Claude, attach the file to a new chat and write your next message. Your new conversation will also appear in Claude Desktop when signed in to the same account. Claude’s upload and context limits apply.
4. To keep several conversations in another account’s local Cusage library, select them and use the copy action. **Delete local copies…** removes only the selected library entries. To delete the original from Claude, use the original account’s chat list from Cusage and confirm deletion in Claude.

Anthropic supports exporting personal Claude data. Its personal accounts have no supported import for native conversations. The local library is a snapshot at the time of export. Import a newer export to pick up later messages. The transcript includes readable user and assistant text on the selected branch. Reattach any files you still need. [Claude data export](https://support.claude.com/en/articles/9450526-export-your-claude-data) · [Upload files](https://support.claude.com/en/articles/8241126-upload-files-to-claude) · [Delete conversations in Claude](https://support.claude.com/en/articles/8230524-delete-or-rename-a-conversation)

In the terminal, start with `cusage chats --help`. In the examples below, replace `work`, `personal` and `CHAT_ID` with IDs from your lists.

```sh
cusage chats preview conversations.json
cusage chats import work conversations.json CHAT_ID
cusage chats list work
cusage chats continue work personal CHAT_ID conversation.txt
```

### Related open source work

Three MIT-licensed projects informed the account launchers. The Desktop launcher uses separate application directories and reactivates the selected macOS window. The editor launcher opens the project with its own VS Code user data and Claude Code profile. [thomasog/multi-claude](https://github.com/thomasog/multi-claude/blob/6e231128ba3c68029f76652d546c07798899b754/README.md) · [swissgrammie/claude-many](https://github.com/swissgrammie/claude-many/blob/491c4b3e3ebedd9e601502b628a55a3b286a8c8e/claude-many/Models/ProfileManager.swift) · [jakoes-wu/multi-claude](https://github.com/jakoes-wu/multi-claude/blob/ce8b7c322b705946de924f579d9d998db463e218/docs/feature/feature-vscode-launch.md)

CodexBar’s pace display inspired the comparison between quota used and time elapsed in each window. Cusage calculates it from the account’s latest reading. [CodexBar pace tracking](https://github.com/steipete/CodexBar/blob/a26ca57b518667a659d69524c473af2735069612/docs/ui.md#pace-tracking)

The export preview and selection workflow draws on session-md. The Claude Code transcript browser also informed how Cusage distinguishes local transcripts from conversations hosted by Claude. [session-md](https://github.com/AlexZeitler/session-md) · [claude-code-transcripts](https://github.com/simonw/claude-code-transcripts/blob/316fd093aca3c9c0ad8aa70092711aee3adacc6e/README.md)

## Updates and local data

The desktop app checks GitHub Releases at startup and every six hours. On supported installations, enable automatic updates in **Menu → Updates** to download signed releases and install them after two minutes of inactivity. Unsaved forms pause installation. You can also check, download and install a release manually. See **Updates** in the GUI for the controls available to your installation. A release upgrades the GUI and its bundled CLI together. For a Debian package, download the new `.deb` and run `sudo apt install ./filename.deb`. For a local Chocolatey installation, download the new `.nupkg` and run `choco upgrade cusage --source="$PWD"`. The Homebrew tap tracks the latest stable release.

Cusage stores imported chat text, observations, account links and preferences in the operating system’s per-user data directory. The GUI and CLI read the same SQLite database. The extension sends recognized usage and billing fields to the local CLI via browser native messaging. Claude handles authentication in its own clients. The dashboard needs no Cusage account or hosted database. `CUSAGE_DATA_DIR` selects a different absolute data directory for development. The browser’s native host, GUI and CLI need the same setting.

## Troubleshooting and development

- **No limits after sign-in** — select the account, open **Overview** and choose **Refresh limits**. If the installed Claude Code predates 2.1.273, update it or connect the browser extension. For a browser-only account, open the extension in its paired profile and select **Refresh**. Individual windows appear when Claude reports them.
- **Browser cannot reach Cusage** — open the app and rerun browser setup, especially after moving a portable install. Reload the unpacked extension on the browser’s extensions page after an upgrade. Sandboxed Linux browsers may require native messaging support from their distributor.
- **Billing or resets are unknown** — check what the signed-in Usage and Billing pages actually display. Include a redacted description of the labels if Cusage misses a field. A screenshot with synthetic data is ideal.
- **Contribute or report a problem** — use the [issue forms](https://github.com/dorofiykolya/Cusage/issues/new/choose), [development guide](CONTRIBUTING.md), [release guide](docs/releases.md) or [private security reporting](SECURITY.md).

Cusage is an independent community project distributed under the [MIT license](LICENSE). Claude is a product of Anthropic.
