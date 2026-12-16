# Mail management: multi-select, drag to move, Starred, delete folders

## Context
Managing mail is one message at a time today: no way to act on several messages, no way to move mail into custom folders, no view of starred mail across folders, and no way to remove a folder. This adds four features aimed at managing mail more easily.

## Approach
Built in this order, one commit each, in one PR.

1. **Moves to custom folders** (needed by drag and drop)
   - `remote.rs` `change`: resolve `Folder::Custom(id)` to `id.get().path` as the move destination (it only resolves standard folders today).
2. **Starred**
   - New `Folder::Starred` (icon `starred-symbolic`), listed under each account right after Inbox. It shows no unread count.
   - IMAP: `UID SEARCH FLAGGED` in every folder except Spam and Trash, then fetch those headers. Graph: one mailbox-wide query for flagged messages. Messages keep their real `MailId` folder, so actions on them work as normal.
   - Remove duplicates by message ID (Gmail labels). Hide Gmail's own `\Flagged` folder (`[Gmail]/Starred`) from the custom folders.
   - Unstarring a message here removes it from the view.
3. **Delete folders**
   - Right-click a folder in the sidebar for a menu holding only "Delete folder".
   - Enabled only for custom folders with no subfolders. Never for standard folders, INBOX, or server special-use folders (`\All`, `\Important`, `\Flagged` and so on). When disabled, the menu says why.
   - Confirm first: "Delete folder X and its N messages? This can't be undone." Then IMAP `DELETE`, refresh the folder list, and open the account's Inbox if the deleted folder was open.
4. **Multi-select and bulk actions**
   - `Mailbox` gains a checked set of `MailId` alongside the open message. Ctrl+click adds or removes, Shift+click selects a range, Ctrl+A selects the whole current list, Esc clears. The app tracks Ctrl and Shift from keyboard modifier events.
   - With two or more checked, the reading pane shows "N messages selected" and buttons for: delete, archive, spam, move to Inbox (where relevant), mark read or unread, and star or unstar.
   - Bulk actions apply the existing per-message change to each message, so the list updates straight away and failures roll back per message.
   - In Trash, delete asks once, "Permanently delete N messages?".
5. **Drag and drop to move**
   - Message cards become libcosmic `dnd_source`s offering an app-specific MIME type. The mailbox remembers which messages are being dragged. Dragging a checked card moves the whole checked set; dragging an unchecked card moves only that card.
   - Sidebar folders become `dnd_destination`s, highlighted while hovered. Allowed targets: Inbox, Archive, Spam, Trash and custom folders of the same account. Not Drafts, Sent, Starred or other accounts' folders.

## Out of scope
- A "Move to…" submenu in the message menu.
- Custom folders and folder deletion for Microsoft accounts. Their custom folders aren't listed today.
- Moving or copying mail between accounts.
- Renaming or creating folders, and email rules.

## Acceptance criteria
- [ ] Moving a message to a custom IMAP folder works and survives a refresh.
- [ ] Each account has a Starred folder after Inbox, listing starred mail from every folder except Spam and Trash, without duplicates, with Gmail's own Starred folder hidden.
- [ ] Right-clicking a deletable custom folder offers "Delete folder" with a confirmation that gives the message count. Standard, special-use and parent folders can't be deleted.
- [ ] Ctrl+click, Shift+click, Ctrl+A and Esc select and clear as described. The reading pane shows the count and the bulk actions, and each action applies to every checked message.
- [ ] A bulk delete in Trash asks once, then deletes permanently.
- [ ] Dragging one card, or the checked set, onto an allowed folder moves the messages. Disallowed folders don't accept the drop.
- [x] The Swedish strings are added alongside the English ones.
- [x] `cargo clippy --all-features --locked -- -W clippy::pedantic` adds no new warnings.
- Tests that must pass (`cargo test --release --locked`):
  - New:
    - [x] `features::mailbox::remote::folder_tests::custom_folders_resolve_as_move_destinations`: a custom folder resolves to its server path.
    - [x] `features::mailbox::remote::folder_tests::special_use_folders_cannot_be_deleted`: `\All`, `\Flagged`, `\Important` and parent folders are refused; plain leaf folders are allowed.
    - [x] `features::mailbox::remote::folder_tests::gmail_starred_folder_is_hidden`: the `\Flagged` folder isn't listed as a custom folder.
    - [x] `features::mailbox::tests::starred_view_dedupes_by_message_id_and_drops_unstarred`
    - [x] `features::mailbox::tests::starred_is_listed_after_inbox_without_an_unread_count`
    - [x] `features::mailbox::tests::ctrl_and_shift_click_build_the_checked_set`
    - [x] `features::mailbox::tests::select_all_follows_filters_and_escape_clears`
    - [x] `features::mailbox::tests::bulk_changes_apply_to_each_checked_message_and_roll_back_individually`
    - [x] `features::mailbox::tests::drag_moves_the_checked_set_or_only_the_dragged_card`
    - [x] `features::mailbox::tests::drop_targets_exclude_drafts_sent_starred_and_other_accounts`
  - Existing, must keep passing: all current tests, in particular
    - [x] `features::mailbox::tests::optimistic_changes_survive_stale_sync_and_rollback_the_affected_message`
    - [x] `features::mailbox::tests::permanent_delete_removes_only_the_target_and_rolls_back_on_failure`
    - [x] `features::mailbox::tests::queued_mail_actions_preserve_latest_intent_and_rollback_independently`
    - [x] `features::mailbox::tests::sidebar_lists_each_accounts_folders_under_its_address`
    - [x] `features::mailbox::tests::unread_filter_keeps_the_open_message_until_another_is_opened`
    - [x] `features::mailbox::remote::folder_tests::lists_only_folders_that_are_not_standard`
    - [x] `features::mailbox::remote::folder_tests::special_use_flags_mark_standard_folders_under_any_name`

## Decisions & history
- 2026-12-16: The repo had no AGENTS.md, CLAUDE.md or `plans/`, so this plan follows the /kickoff default plan rules. At the maintainer's request this branch also adds `AGENTS.md`, which records those rules for future work.
- 2026-12-16: Selection: Ctrl+click, Shift+click, Ctrl+A and Esc. No checkboxes on cards.
- 2026-12-16: Bulk actions cover delete, archive, spam, move to Inbox, read or unread, and star, not just delete, since they share the existing per-message change code.
- 2026-12-16: With several messages checked, the reading pane shows the count and the bulk actions. A bulk delete in Trash asks once.
- 2026-12-16: Drag moves the checked set when the dragged card is checked, otherwise only that card. Drop is allowed on Inbox, Archive, Spam, Trash and custom folders of the same account.
- 2026-12-16: A "Move to…" submenu is left for later.
- 2026-12-16: Starred is per account, after Inbox. It searches the server in every folder except Spam and Trash, removes duplicates by message ID, hides Gmail's own Starred folder, drops messages when unstarred, and shows no unread count.
- 2026-12-16: Only custom leaf folders without special-use flags can be deleted, after a confirmation that warns the messages go with them. Right-clicking a folder shows a menu holding only "Delete folder".
- 2026-12-16: One PR with one commit per feature. Drag and drop goes last because it's the riskiest (libcosmic's Wayland drag and drop isn't used anywhere in the app yet). If it proves unreliable, stop and check with the user before cutting it.
- 2026-12-16: Delete folders: a folder counts as a parent if the server says `\HasChildren` or if another listed folder sits under it, since some servers leave the attribute out. `\Archive`, `\Drafts`, `\Junk`, `\Sent` and `\Trash` are refused along with `\All`, `\Flagged` and `\Important`, for servers where those aren't recognised as standard. The count comes from IMAP `STATUS (MESSAGES)`; if it can't be read, the confirmation says "all its messages" instead. The folder's cached messages are deleted with it.
- 2026-12-16: Multi-select: the first Ctrl+click keeps the open message in the selection, as file managers do. A plain click, opening another folder or a bulk move clears it. Ctrl+A follows search and the Unread filter. The read, star, archive, spam, delete and move-to-Inbox shortcuts act on the selection while two or more messages are selected. Read and star toggle as a group: if any message is unread, all are marked read; if any is unstarred, all are starred.
- 2026-12-16: Drag and drop: the drag carries only a marker in the private MIME type `application/x-app.cosmicmail.mail-messages`, rather than serialised `MailId`s, and the app keeps the dragged messages. This keeps the dragged data out of other apps and avoids parsing it on drop. Only folders that may take the drop are made drop targets, so the others refuse it. Which folders qualify depends only on the open folder and account, which can't change during a drag.
- 2026-12-16: The tests pass, but the five features haven't been tested live yet, because the agent can't click or drag in the app. The live acceptance criteria above stay unticked until the maintainer has tried them.
- 2026-12-16: After the maintainer's first live test: dragging showed nothing, so it only worked by chance. A dragged card now shows a copy of itself under the pointer, outlined in the accent colour, or "N messages" when several move. The disabled "Delete folder" item was squashed into the menu's usual 36 px item height, so it is now 60 px. Long folder names in the list header ran under the Unread filter, or wrapped onto two lines; the name now stays on one line and ends in "…" when it doesn't fit. That header problem dates from the Unread filter (PR #14), but nested folder names made it show.
