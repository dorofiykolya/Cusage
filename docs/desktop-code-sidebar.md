# Account switching and the Claude Desktop Code sidebar

Cusage 0.6.2 can bring new messages back from an individually opened, synced chat. Switching accounts in Cusage does not automatically add all synced chats to the Code sidebar in Claude Desktop. Desktop keeps its own recent-session list. Anthropic documents opening individual CLI sessions in Desktop. [Claude Desktop documentation](https://code.claude.com/docs/en/desktop#coming-from-the-cli)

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

![Three synthetic local sessions in the native Claude Desktop Code sidebar](images/macos-code-sidebar-verification.png)

The experiment confirms a way to populate an initialized profile **before its next launch**. Bringing an already running profile to the foreground did not refresh its list on 18.19841.1. Cusage 0.6.2 does not write these private index records during normal account switching. We removed all fixture records and transcripts after the check. Archived, deleted, active, split and conflicting conversations were outside this UI experiment. [Account switching report](https://github.com/anthropics/claude-code/issues/74662) · [macOS migration and restart behavior](https://github.com/jeremy9682/ccd-session-sync/tree/c4868abc96d869acd38f6f1f442b2e3d41b6826c)

## Using Cusage today

For one synced chat on Mac, choose its title in **Sync results**, select **Continue in Desktop**, and confirm the account shown in the Desktop window. After continuing the conversation, close the session and sync again to send the new messages back to the other selected accounts. To choose among several chats inside Desktop, prepare them together in **Sync → Chats in Claude Desktop**, then use `/resume` in a local Code session.
