# Rebranding: CosmicMail name, new envelope icon and a blue website

## Context
CosmicMail is moving from the violet envelope with a golden planet ring to a new icon: a blue open envelope holding a letter, with an @ on the front (`resources/icons/icon.png`, 801 × 756, from the maintainer). The new icon should be used everywhere the old one is: the app icon, the About page, the README, the tray (as a symbolic version) and the website. The website, cosmicmail.app, also moves from violet and gold to a blue colour scheme taken from the icon. The app's display name changes from "Mail" to "CosmicMail".

## Approach
Two repos, so two branches and two PRs, both named `rebranding`. This plan covers both and is committed in this repo; the website PR links to it.

**App (CosmicMail/CosmicMail)**
- **App icon:** recreate `icon.png` as an SVG with the same shapes and gradients, so it stays sharp at every size. It replaces `resources/icons/hicolor/scalable/apps/icon.svg`, padded to a square canvas. The install paths don't change, so the `justfile`, the Flatpak manifest, the AppImage recipe, the AppStream metadata and the About page (which embeds this file) pick it up as they are.
- **Tray icon:** a new hand-drawn monochrome SVG replaces `resources/icons/hicolor/symbolic/apps/icon-symbolic.svg`. It shows the open envelope with the letter and two lines of text, without the @, which is unreadable at 16 px. Its shapes line up with whole pixels at 16 px.
- **README:** `resources/logo.svg` becomes the new icon, with new alt text.
- `resources/icons/icon.png` is kept as the source artwork.
- **Name:** the `app-title` string becomes "CosmicMail" in English and Swedish. The launcher entry, the AppStream metadata (both generated from it by `build.rs`), the window title, the About page, the tray and notifications all read it. Messages that name the app ("Quit Mail", "Open Mail", "Update Mail and try again" and others) say CosmicMail. The launcher gains the keywords Mail, Email and Inbox (Swedish: E-post, Mail, Inkorg), so searching for "mail" still finds it. `AGENTS.md` records the new name.

**Website (CosmicMail/website)**
- **Colours:** the same dark layout, recoloured blue in `assets/css/site.css`. A deep navy background; the icon's blues (#6C8FCF, #4B75C4) replace the violets; the letter-line blue (#8DC1E6) replaces the gold for buttons, links on hover and focus rings. Hard-coded violet and gold `rgba()` values change to match, and `theme-color` follows the new background.
- **Logo:** `assets/img/logo.svg` becomes the new icon, which updates the header, footer and favicon. A 32 px PNG favicon and a 180 px Apple touch icon are added.
- **Hero:** the animated orbit SVG is replaced by the new icon with a gentle float. The animation is switched off when the visitor's system asks for reduced motion. The leftover orbit styles are removed.
- **Images:** `og.png` (1200 × 630), `cosmicmail-avatar-512.png` and `cosmicmail-logo-1024.png` are made again from the new icon.
- **Name:** the mock app window on the home page is titled CosmicMail.

## Out of scope
- IDs: the app ID `app.cosmicmail.Mail` and the binary `cosmic-ext-mail` stay as they are. Changing the app ID would make stored accounts unreadable.
- New screenshots.
- Colours inside the app, which follow the system's COSMIC theme.
- The GitHub organisation's avatar, which only the maintainer can change. The 512 px PNG is made for uploading.

## Acceptance criteria
- [ ] The app icon in the launcher, the window and the About page is the new envelope, after `sudo just install`.
- [ ] The tray shows the new symbolic envelope in the panel's colour, readable at 16 px in light and dark panels.
- [x] The README shows the new icon.
- [ ] The launcher, window title, About page and tray menu say CosmicMail, and searching the launcher for "mail" finds it, after `sudo just install`. The generated desktop entry passes `desktop-file-validate`, and the metadata passes `appstreamcli validate`.
- [ ] `just appimage` still finds the icon (the recipe checks `squashfs-root/app.cosmicmail.Mail.svg`).
- [x] The website uses the new icon in the header, footer, hero and favicon, with no violet or gold left (`grep -iE "8576ff|4f3fd6|f5a524|ffd27a|133, 118, 255|79, 63, 214|245, 165, 36" -r assets index.html privacy` finds nothing).
- [x] The website's pages look right served locally (`python3 -m http.server`), on a desktop and a narrow window, and the hero doesn't move with reduced motion turned on.
- [x] `og.png`, the avatar and the 1024 logo show the new icon.
- [x] `cargo build --release --locked` works and `just check` adds no new warnings.
- [x] Tests that must pass (`cargo test --release --locked`): all existing tests (40 passed). This work changes artwork and styling only, so it adds no Rust tests.

## Decisions & history
- 2026-12-16: The maintainer chose the new icon everywhere, a blue website and a symbolic tray icon made from the new icon. They accepted the recommendations: the same dark website layout recoloured rather than a light theme; the hero orbit replaced by the icon with a float that respects reduced motion; one plan for both repos with a PR in each; names and IDs unchanged.
- 2026-12-16: The maintainer asked for the icon to be recreated as an SVG with its gradients if possible, rather than installed as PNGs at fixed sizes. A draft SVG was traced from measurements of `icon.png` and rendered with `resvg` 0.45.1 (the renderer COSMIC uses) next to the original at 800, 64, 32 and 16 px; it matched closely at every size. So the SVG replaces the PNG idea.
- 2026-12-16: Symbolic icon, first draft: at 16 px the flap broke into small arrows either side of the letter, and the letter merged with the pocket into a dark triangle, because the letter wasn't cut where it enters the pocket. Second draft: one flap shape behind the letter with a gap around it, and the letter cut along the pocket's edge. It read well at 24, 32 and 128 px, but at 16 px the flap's tip was a stray dot and the lines blurred, because they fell between pixels. Third draft: the letter, its lines and the gaps were moved onto whole pixels, which made 16 px crisp. The @ is left out because it can't be read at 16 px.
- 2026-12-16: Built. Besides the named violets and golds, the site had dark violet tints hard-coded in the app preview, the privacy orbit and the terminal; they were moved to matching navy blues so no purple is left. CSS variables were renamed to match (`--violet` to `--blue`, `--gold` to `--sky`), as were the `gold` classes in the HTML. The hero keeps the existing `float` and `pulse` animations used elsewhere, and the hero's own float (`drift`) is covered by the site's existing reduced-motion rule, which switches off all animation.
- 2026-12-16: The share image is drawn as an SVG and rendered with `resvg`, using the site's own fonts. The site's fonts are variable WOFF2 files, which `resvg` can't read, and the Space Grotesk file names itself "Space Grotesk Light", so the first render fell back to a serif. Fixed-weight TTF copies (Space Grotesk Bold, Inter Regular) were made with fontTools, for rendering only.
- 2026-12-16: `just appimage` couldn't be run here: `zsyncmake` isn't installed, and installing it needs the maintainer's password. The icon keeps the same path and declared size (128 × 128), so the recipe should be unaffected, but this criterion is unchecked. The launcher and tray criteria also wait for the maintainer to run `sudo just install`, because both read the installed icon theme.
- 2026-12-16: After the build, the maintainer decided to make the app's name officially CosmicMail, replacing the plan's earlier "names unchanged". Only the display name changes; the app ID and binary stay, since changing the app ID would make stored accounts unreadable. "Mail" is kept where it means email rather than the app: the "Mail accounts" settings page, and two errors about an account's mail service or mail access permission. The five renamed messages with no Swedish translation fall back to English, as before. The generated desktop entry passes `desktop-file-validate`, and the metadata passes `appstreamcli validate` (info notes only).
