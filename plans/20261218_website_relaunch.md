# Website relaunch: real screenshots and a new design

## Context
cosmicmail.app has three problems. The mock app window on the home page was invented and looks
nothing like CosmicMail, which misleads visitors. The style is generic and looks AI-made: a starfield,
glows, cursor spotlights, tilting cards, scroll reveals, the Space Grotesk and Inter pairing, and space
puns ("Your inbox, among the stars.", "Ready for liftoff?"). And the download section still says
packages are "coming", though 0.3.0 shipped on 2026-12-17 with `.deb`, `.rpm` and AppImage builds.

The maintainer wants a site that is beautiful but not cookie-cutter, and shows the real app. Real
screenshots must not show the maintainer's own mail. The work is in `CosmicMail/website` on branch
`relaunch`; this plan sits in the app repo, as the rebranding plan did.

## Approach
**Real screenshots, with invented mail**
- The maintainer's own screenshot is never published, edited or blurred.
- `tools/screenshots/` in the website repo holds a small IMAP server (`imap_server.py`, Python
  standard library only, 127.0.0.1, TLS) and the invented mail it serves (`mail.py`). Docker,
  Podman and Dovecot aren't installed and need sudo, so the server is written for the job. It covers
  every IMAP command the app sends (checked against `src/features/mailbox/remote.rs`).
- Two accounts for an invented person, Robin Ellis, a designer: a personal one (`ellis.example`) and
  a work one (`northlight.example`). Every address uses the reserved `.example` domain, so nothing can
  belong to a real person or company. The mail includes threads, stars, unread mail, attachments and
  three HTML newsletters with no remote images. Dates are relative to the server's start, so the mail
  always looks recent.
- `screenshots.sh server` makes a local CA and starts the server; `screenshots.sh app` runs the app
  in its usual systemd scope with its own data, cache and config folders (the desktop theme is linked
  in) and trusts the CA through `SSL_CERT_FILE`. The maintainer's real accounts and mail are never read.
- The app is shown in dark mode. Shots: the main three-pane view, the reader with an HTML mail, the
  composer, a thread, and the tray. They are saved as WebP, at full size and 1200 pixels wide.

**Design**
- Product first: a large real screenshot near the top, and a real shot for each feature. No drawn
  imitations of the app.
- References from the maintainer: thunderbird.net (favourite), code.visualstudio.com,
  openai.com/codex and apple.com/os. Common ground: a calm page, big confident type, the product at
  large size, plenty of space, and very little decoration.
- The current blue is kept (#6C8FCF, #4B75C4, #8DC1E6, deep navy), used with restraint.
- New type pairing, self-hosted, with licences checked. No Space Grotesk or Inter.
- No starfield, cursor spotlight or space imagery. Motion is kept for the product itself: the hero
  window settles flat as you scroll, and the tour changes screens. Reduced motion is respected.
- Plain, specific copy with no puns. A shortlist of straplines goes to the maintainer to choose from.
- Two or three contrasting hero drafts are shown to the maintainer before the full site is built.

**Page structure**: header (logo, Download, GitHub); hero (name, strapline, a Download 0.3.0 button
that suggests `.deb`, `.rpm` or AppImage, and the main screenshot); features with real shots;
download (every 0.3.0 file, install commands, checksums, build from source); a short privacy section
and footer. The privacy page is restyled to match.

## Out of scope
- A blog, translations of the site, and analytics.
- Changes to the app itself.
- Screenshots for the app's README and AppStream metadata (they can reuse these later).

## Acceptance criteria
- [x] `tools/screenshots/screenshots.sh server` and `app` run the real app against the invented mail,
      and the real account store (`~/.local/share/app.cosmicmail.Mail/accounts.enc`) is unchanged.
- [x] Every app image on the site is a real screenshot from that setup. None shows real mail.
- [x] The old mock window, starfield, orbit, spotlight, tilt and space copy are gone
      (`grep -iE "starfield|orbit|liftoff|among the stars|spotlight|tilt" -r index.html privacy assets`
      finds nothing, except `cosmic-ext-orbit`, the upstream project's GitHub organisation, in the
      footer credit).
- [x] The download section links to the 0.3.0 `.deb`, `.rpm` and AppImage files and shows install
      commands.
- [x] The pages look right served locally (`python3 -m http.server`) on desktop and narrow widths,
      in Firefox and Chromium, and with reduced motion on.
- [ ] The site makes no third-party requests, and Lighthouse accessibility scores 95 or more.
      No third-party requests: checked. Lighthouse isn't installed and wasn't run; see below.
- [x] The maintainer has chosen a hero draft and a strapline.
- Tests: this work changes no app code, so it adds no Rust tests and needs none to pass.

## Decisions & history
- 2026-12-17: The deb/rpm plan left the website redesign and screenshots, including a fake-mail
  screenshot account, to their own plan. Nothing was started until this plan.
- 2026-12-18: The maintainer rejected the current site as generic and AI-made-looking, the strapline
  as weak, and the mock app window as untrue. They chose a local IMAP server with invented mail for
  screenshots, the app in dark mode, keeping the blue, and agreed the out-of-scope list. Reference
  sites as listed above, with thunderbird.net as the favourite.
- 2026-12-18: Docker, Podman and Dovecot aren't installed, and installing them needs sudo, so a small
  IMAP server was written in Python's standard library. Python 3.14 rejected the first test CA with
  `CA cert does not include key usage extension`; the CA now has `basicConstraints` and `keyUsage`.
  The app can only take accounts through its form (the accounts library's environment variables cover
  OAuth client IDs only), so the test accounts are added by hand once; they stay in `work/profile`.
- 2026-12-18: A full-screen capture with `cosmic-screenshot --interactive=false` caught the
  maintainer's other windows (private messages). It was looked at once, then deleted, and
  full-screen capture is not used again: the maintainer takes window shots (Print Screen, window mode).
  An interactive run started from the agent's shell saved nothing.
- 2026-12-18: COSMIC's window shots are opaque, with the window shadow flattened onto white, so they
  showed a white box on the dark site. `tools/screenshots/crop_window.py` crops to the window (the
  shadow is neutral grey of 167 or lighter; the window is darker, and a focused window's border is a
  strong colour) and makes the rounded corners transparent; the site draws its own shadow.
- 2026-12-18: In the Hearthside newsletter the app's dark-mode reader darkened the light yellow and
  cream book spines into the background; they were changed to mid-tones.
- 2026-12-18: Three hero drafts made (in the website repo's `drafts/`, not to be committed): A
  Desktop (centred, Schibsted Grotesk), B Editorial (Newsreader serif, shot off the right edge), C
  Statement (Fira Sans Compressed, Pop!_OS's typeface, values first).
- 2026-12-18: The maintainer liked A and B and asked for far more "wow". `drafts/v2.html` merges
  them: A's huge centred headline and window, which settles flat as the page scrolls; B's serif
  tour, with the real window held in place while screens change and a highlight moves to each part
  described. The maintainer confirmed the app's teal accent stays in the shots.
- 2026-12-18: Window-mode shots flatten the app's translucent background onto white, so they look
  washed-out grey; region captures keep the real dark look (titlebar about rgb 47,48,59 rather than
  117,116,115). The composer and attachments shots were taken as region captures, so
  `crop_window.py` now crops to the teal focus border when it finds one. The first four shots are to
  be retaken the same way so the tour matches.
- 2026-12-18: The maintainer retook every shot as a region capture and added the account panel,
  rail tickets (starred) and bulk selection; the tray shot was dropped. The tour now has eight
  steps: add an account, sidebar, threads, HTML mail, attachments, starred, composer, bulk actions.
  The old window-mode shots are kept in `work/shots/old/` but no longer used.
- 2026-12-18: Feedback on v2: the maintainer really likes it. Strapline changed to "A mail client
  crafted for COSMIC." (COSMIC in capitals, as System76 writes it). Sans-serif throughout: Newsreader
  dropped, Schibsted Grotesk only. The tour felt empty, so each step is now a glass card with an icon
  badge on a rail that fills as you scroll, a gradient border on the active card, and feature tags.
- 2026-12-18: Built on the website's `relaunch` branch from v2. Changes from the plan: WebP only,
  with no PNG fallbacks, because every current browser shows WebP and the PNGs would add 4 MB to the
  repo that nobody downloads; and the "no glow or tilt" rule gave way to the maintainer's request
  for more "wow", applied only to the product shots and the tour. Schibsted Grotesk is self-hosted
  as a 49 KB Latin woff2 with its OFL. The Open Graph image was redrawn from a real shot. The
  privacy policy's text is unchanged; only its page was restyled.
- 2026-12-18: Checks. Chrome at 2550x1322: all eight tour steps highlight the right part of their
  shot; the page makes 12 requests, all to the site itself, and logs no errors. Firefox (headless)
  at 420 px wide, and at 1440x900 with reduced motion on, for both pages. Chrome's window couldn't be
  narrowed (COSMIC tiles it), so narrow widths were checked in Firefox only. Lighthouse isn't
  installed and needs a download from npm, so it wasn't run; instead every image has alt text, every
  link and button has a name, ids are unique and headings run in order. The faint grey measured
  3.97 to 4.43 against the backgrounds, under the 4.5 needed for small text, so it was lightened to
  `#808da6` (4.9 or more). Steps not being read were dimmed with opacity, which made their text
  fail contrast too; they are now dimmed by colour instead.
