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

## The Desktop profile opened from Finder in Cusage 0.8.0

For a one-time copy, open **Sync → Choose chats and destinations**. Cusage lists local Code chats from the Finder profile and earlier local Desktop histories even when Finder is outside the saved group. Choose the chats and destinations, preview the changes, then confirm. **Claude Desktop from Finder** as a destination refers to the current Finder profile. Earlier histories are sources only.

On macOS, **Sync → Sync group and schedule → Claude Desktop from Finder** adds the ordinary Desktop profile as a member of the sync group. One connected Cusage account and that profile form a complete group. **Select all accounts** selects the connected Cusage accounts. The separate Finder checkbox opts the ordinary Desktop profile into two-way sharing of its local Code conversations.

1. Open Claude Desktop normally from Finder or the Dock. Sign in, select the organization you want to share and visit **Code**.
2. In Cusage, select the Finder checkbox and the other group members. Save and sync. Enable automatic checks if you also want completed conversations and new replies shared in the background.
3. Open the enrolled Desktop app from Finder. Ready conversations load in the Code sidebar at startup. If a destination is open when a manual or automatic check finds changes, the **Sync** page lists the profile and its pending change count. **Review restart…** asks for confirmation before closing and reopening that profile. Finish any active Code session there first.

A managed profile that was running when you upgraded may need a one-time restart before Finder opens the ordinary Desktop app. The Sync page identifies that profile even when its sidebar is up to date. Confirm the restart when you are ready.

Cusage binds enrollment to the ordinary Desktop account and organization it can identify locally. When Desktop's local state cannot identify a single active organization, enrollment pauses. If you change the Finder account or organization, turn off its membership, save, then enroll the intended profile. For a two-member group, **Turn off sync** clears the group so you can select the new pair. Existing conversation files remain on disk.

The CLI exposes the same membership with `cusage chats code sync configure work --include-finder --automatic`. Replace `work` with a connected account ID. `--exclude-finder` removes Finder when configuring a group of other accounts. `configure --clear` disables the whole group. Omitting both Finder flags preserves a previously saved Finder membership. In `cusage chats code sync status --json`, `finder` reports enrollment and `pending_restarts` identifies the affected destination. The target `@finder` corresponds to `cusage chats code sync open-finder`. A managed account ID corresponds to `cusage open <account>`.


Cusage keeps a private copy of the official macOS application for managed windows when Finder participates. It verifies the developer signature and checks Gatekeeper acceptance at the final path before launching the copy. Ordinary Finder launches use the installed Claude.app. Each legacy managed window launched from the original application can be migrated with a separate restart. Other apps or launchers that open duplicate instances directly from the original bundle can still affect which window Finder brings forward.

### Finder and managed windows on macOS

In Claude Desktop 18.19841.1 on Apple Silicon, we opened a new Code conversation from Finder in an empty test folder and received a reply. After a scheduled sync and a confirmed restart of the destination profile, we selected the conversation by title in the native Code sidebar of a different signed-in account. Its original prompt and reply were visible. The other running profile stayed open.

We also started a new conversation in a Cusage-managed Desktop window. After a sync and a restart of the ordinary Desktop window, its Code sidebar contained the new title. Selecting that title displayed the original assistant reply. The Finder profile contained one native card and one transcript for that conversation. This second managed window and Finder were signed in to the same subscription.

Desktop may ask whether you trust the project folder the first time you continue a conversation in another profile. Check the path in that prompt. Each account uses its own subscription quota when you send a message. In this test an exhausted destination could still display the synchronized conversation and its history.

We then sent a new message in that different account. Desktop saved the user turn and displayed its weekly limit. After syncing back and reloading Finder, clicking the original sidebar title displayed that same user message. We verified the original native card and a single copy of the turn with its original UUID. During this round trip Desktop appended local accounting records as it quit. Cusage retained those records and the new conversation turn.

In the separately launched managed window with available quota, Claude also generated a new reply in this conversation. A subsequent sync proposed a Finder reload for the updated conversation. An unrelated test conversation whose only change was an accounting record did not add to the pending count.

Finally, a normal launch of `/Applications/Claude.app` with a legacy managed window still running focused that legacy window. We confirmed a one-time restart of that profile in Cusage. Its process changed and the four other Desktop processes kept their PIDs. Starting from the newly migrated window, opening the same application from its normal macOS path now focused the ordinary Finder profile. The synchronized message was visible when we selected the original conversation there.

The live check used an isolated Cusage database and restricted transfers to test conversations. It did not enroll existing user accounts into a persistent sync group.

### Linking an already signed-in window in Cusage 0.9.2

On the same Mac, a user completed sign-in in a managed window assigned to a different Cusage account. After linking that window to the matching account, **Open Claude** brought the existing signed-in window to the front. The link took effect while both windows were running.

We opened a conversation originally created in Finder from the linked window’s Code sidebar and sent a new message. The subscription had reached its weekly limit. After syncing and confirming a restart of the ordinary Desktop profile, we opened the original conversation from its sidebar. Its single entry contained the new message and the **Weekly limit reached** notice. Both profiles held the same IDs for the message and the service response. A generated reply from this subscription could not be tested while its limit was in effect.

Opening the original chat caused Desktop to record its current mode again. The first subsequent group sync retained the record. The next showed the conversation as current, with one sidebar entry and no pending restart for either test window.
