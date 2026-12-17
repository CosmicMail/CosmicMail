# AGENTS.md

Guidance for AI coding agents (and humans) working on CosmicMail. Read this before changing anything.

## The project

CosmicMail is a mail client for the COSMIC desktop, written in Rust with libcosmic. It's a fork of
[cosmic-ext-mail](https://github.com/cosmic-ext-orbit/cosmic-ext-mail). The repo is
[CosmicMail/CosmicMail](https://github.com/CosmicMail/CosmicMail); `origin` is the fork and `upstream`
is the original. Upstream's conventions no longer bind this project.

- App ID: `app.cosmicmail.Mail`, defined once as `APP_ID` in `src/config.rs`. The display name is
  "CosmicMail", and the crate, binary and package are all `cosmicmail`. The upstream name
  `cosmic-ext-mail` isn't used anywhere. Ask before renaming anything a user can see.
- Linux (COSMIC) is the main target. Linux-only code is gated with `#[cfg(target_os = "linux")]`.

## How work is done

1. **Every piece of work is planned and approved before any code is written.** In order:
   1. **Make a branch** for the work from a freshly fetched `origin/main`
      (`git fetch origin && git switch -c <name> origin/main`).
   2. **Get the full picture from the maintainer:** what problem it solves, what "done" looks like,
      constraints, and what's out of scope.
   3. **Do your homework before asking anything:** read this file, **review the past plans in
      `plans/`** for anything relevant (earlier decisions, failed attempts, related features), and
      read the code the work will touch.
   4. **Ask your questions in one numbered list**, pointing to what you found. Where there's a real
      design choice, give your recommendation. Repeat until nothing important is unclear.
   5. **Write the plan** in `plans/` (see [Plans](#plans)) and ask the maintainer to approve it.
   6. **Only once it's approved, build it.** Stick to the plan, record decisions and failed attempts
      in it as you go, and tick off its acceptance criteria. If the plan turns out to be wrong, stop
      and check with the maintainer before changing course.

   Agents with the maintainer's `/kickoff` skill can use it to follow these steps.
2. **One branch and one PR per piece of work.** The plan is committed in the same PR.
3. **Commit or push only when asked.** The maintainer tests and merges PRs. Never merge a PR.
4. **No AI attribution anywhere:** no "Generated with…" lines and no `Co-Authored-By` trailers in
   commits, PR descriptions or release notes.
5. **Commit messages** use conventional prefixes (`feat:`, `fix:`, `build:`, `chore:`, `docs:`),
   then a short summary, then a body saying what changed and why, in plain words.
6. **PR descriptions** explain the change for a reader who hasn't seen the work, and end with how
   to test it.

## Plans

Past plans are the project's memory. Before starting new work, list `plans/` and read every plan
related to it, plus the few most recent. They record why things were built the way they were, what
was tried and failed, and what was deliberately left out. Follow earlier decisions unless there's a
reason to change them, and if there is, say so in the new plan.

- Saved in `plans/` as `YYYYMMDD_{slug}.md`, e.g. `plans/20261216_mail_management.md`. Use an
  existing plan as the template.
- Committed with the PR they describe.
- Short: context, approach, out of scope, acceptance criteria, decisions and history.
- Acceptance criteria name the exact tests that must pass, new and existing, as
  `module::path::test_name`, plus the command that runs them.
- **Decisions & history** records each decision with its date and reason, and every failed attempt
  with its evidence (error messages, timings).
- If the plan turns out to be wrong during the build, stop and check with the maintainer, then update
  the plan.

## Building and running

- Toolchain: rustup stable. The distro's `rustc` is too old (`mail-parser` needs 1.98 or newer). In a
  non-login shell, run `source ~/.cargo/env` first. Build dependencies are listed in `README.md`.
- `just run` builds a release binary and runs it inside an `app-app.cosmicmail.Mail-*.scope`
  systemd scope. Keep the scope: the Secret portal keys the account store by the systemd unit, so
  without it a terminal launch can't decrypt accounts made from the launcher.
- **The app is single-instance.** If a copy is already running (often the installed
  `/usr/bin/cosmicmail`), `just run` builds, hands over to that copy and exits, and you see the
  old build. Before assuming a change is missing, check with `pgrep -af cosmicmail`.
- Closing the window doesn't quit: CosmicMail keeps running to check mail and shows a tray icon. Quit from
  the tray or the app menu.
- `sudo just install` installs the app, desktop entry and icons under `/usr`. It needs the
  maintainer's password, so agents can't run it.
- A harmless future-incompatibility warning for `imap-proto` appears on every build. Ignore it.

## Before opening a PR

- `cargo test --release --locked` passes.
- `just check` (clippy, pedantic) adds no new warnings. There are existing warnings, so compare the
  count with `main` rather than expecting zero.
- `cargo build --release --locked` works with `--locked` (no unexpected `Cargo.lock` churn).
- The change has been run with `just run` and looked at, or the PR says it hasn't.
- No CI runs tests on PRs (CI builds the release AppImage, `.deb` and `.rpm` from tags, and
  regenerates Flatpak sources on `main`), so these checks are on you. The release workflow can be
  run by hand on a branch (`workflow_dispatch`) to build and install-test the packages without
  publishing.

## Code layout

- `src/app.rs`: the application model, top-level messages and window handling. `src/app/` holds
  the sidebar, keyboard shortcuts and tray icon.
- `src/features/mailbox/`: folders, the message list, sync and caching. `remote.rs` is IMAP,
  `graph.rs` is Microsoft Graph, and `actions.rs` holds the optimistic changes (move, delete, read,
  star) that update the list at once and roll back if the server refuses.
- `src/features/accounts/`: accounts, sign-in and connections, built on the accounts library.
- `src/features/composer/`, `reader/` and `email/`: writing, reading and rendering mail (HTML mail
  is rendered with Servo).
- `i18n/<lang>/cosmicmail.ftl`: Fluent strings. `resources/`: desktop entry, metadata and
  icons. `flatpak/`: the Flatpak manifest.

## Conventions

- **Every user-facing string goes through `fl!`** and gets an entry in both `i18n/en` and `i18n/sv`.
- User-facing text and docs use British English ("colour").
- Each source file starts with `// SPDX-License-Identifier: GPL-3.0-only`.
- Errors that only matter for debugging are printed with a `mail:` prefix (`eprintln!`). The
  README tells users to look for those lines.
- Write tests for new behaviour next to the code, in the module's `tests` block.
- **New installed files** (icons, data) must be added in every place that installs them: the
  `install` and `uninstall` recipes in the `justfile`, the `.deb` and `.rpm` asset lists in
  `Cargo.toml`, `flatpak/app.cosmicmail.Mail.json`, and the `appimage` recipe.
- **New dependencies:** prefer small crates. Check that `Cargo.lock` only gains what you expect;
  `cargo update -p <crate>` can move libcosmic along with it.

## The accounts library

The app depends on CosmicMail's fork of
[cosmic-ext-accounts](https://github.com/CosmicMail/cosmic-ext-accounts), pinned by `rev` in
`Cargo.toml`.

- Library changes go to the fork first, then bump the pinned `rev`.
- Pin a commit that is on a branch of the fork. A commit left behind by an amend or rebase can be
  deleted by GitHub, which would break the build.
- After bumping, check that only the `accounts` entry changed in `Cargo.lock`.

## Accounts and stored data

- Accounts live in `~/.local/share/app.cosmicmail.Mail/accounts.enc`, encrypted with a key derived
  from the Secret portal and the app ID. Changing the app ID or the launch identity makes the store
  unreadable, and users would have to add their accounts again.
- Mail is cached under `~/.cache/app.cosmicmail.Mail/`. Settings are in
  `~/.config/cosmic/app.cosmicmail.Mail/`.
- OAuth client IDs are kept in the source on purpose, as upstream and Thunderbird do.
