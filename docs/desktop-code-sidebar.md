# Account switching and the Claude Desktop Code sidebar

In Cusage 0.7.0, select a synced account and click **Open Claude**. In the **Code** tab of its signed-in Claude Desktop profile, click any ready conversation in the left sidebar to continue. The same flow is available with `cusage open <account>`. If that profile is already open and its list has changes to load, Cusage asks before restarting it. The CLI accepts `--restart-if-needed` for this confirmation.

## What we verified on macOS

On an Apple Silicon Mac with Claude Desktop 18.19841.1, we used two disposable profile directories. The destination had one local Code session. The source had another Desktop session. A third conversation existed only as a CLI transcript in the destination.

| State of the destination | Records accepted by the installed version’s Code record validator |
| --- | --- |
| Original destination with a CLI transcript on disk | 1 |
| After copying the source Desktop record and its transcript | 2 |
| After creating a Desktop record for the CLI transcript using a destination record as a template | 3 |

The experiment used the account and organization directory selection, filename filter and record validator from the installed Mac application, run separately against the temporary data. We checked the copied transcript against the original. The offline restore and CLI adoption steps used the public macOS restore utility. Its 28 restore tests also passed. [Restore utility and restart instructions](https://github.com/medqhuang/claude-desktop-code-session-restore/tree/cd3a32267f15c9c6a346579e4f6b03414b705b2f)

### What appeared in the signed-in window

We repeated the check in an initialized, signed-in Cusage Desktop profile on the same Mac. We used new local fixture conversations and observed the actual Code sidebar through macOS accessibility and screen capture.

| Action | Visible in the Code sidebar |
| --- | --- |
| Place two fixture records and transcripts in the closed destination, then open its window from Cusage | Both chats appeared as links without a preparation button or `/resume`. |
| Add a third fixture to the running destination and switch away and back through Cusage | The first two chats remained visible. The third was present on disk and absent from the list. |
| Quit and reopen that destination profile | All three chats appeared. Opening the first link displayed the two expected transcript messages. |

### Account switching with Cusage 0.7.0

We used an isolated Cusage SQLite database, synthetic sync results and an initialized, signed-in Desktop profile on the same Mac. The test build redirected the database path so the real sync group was unaffected. Opening the closed destination put two test conversations into the Code sidebar. With the destination running, a new synchronized conversation and an appended message caused Cusage to offer a restart. Leaving the request unconfirmed kept the same window open. Confirming restarted that profile, displayed all three conversations and preserved the appended message in the Desktop transcript. Clicking the first sidebar entry displayed that message in the conversation. Opening the up-to-date profile again reused its process. The other running profiles kept their original process IDs.

![Three test conversations in the native Code sidebar after confirming a restart](images/macos-code-sidebar-verification.png)

Claude Desktop 18.19841.1 loaded the local list at startup. Returning to a running window preserved its previous list. The test records and transcripts were removed after verification. Anthropic documents opening an individual CLI conversation in Desktop. The native list uses a private on-disk format, so compatibility can change with Desktop updates. [Claude Desktop documentation](https://code.claude.com/docs/en/desktop#coming-from-the-cli)

## Which conversations appear

Choose the accounts under **Sync** and run a sync once. Cusage matches the last initialized Desktop account, Code identity and organization against the subscription saved in Cusage. On a new Desktop profile, sign in and visit Code once, then open that account again from Cusage. A profile that is already up to date opens normally.

Cusage checks the main local transcripts in the sync results. Active sessions, conflicts, unsupported histories and conversations archived or removed in Desktop can be skipped. Finish active sessions and sync again to pick up new messages. Canceling a restart leaves the window available for work. Existing workflows for opening an individual session are also available. Windows and Linux keep their usual account-opening behavior.
