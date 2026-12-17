# DEB and RPM packages, and dropping the name cosmic-ext-mail

## Context
CosmicMail is only offered as an AppImage, built when a tag is pushed, or built from source. Most COSMIC
users are on Pop!_OS or Fedora and expect a `.deb` or `.rpm`. Tagging a release should also produce
those, for Pop!_OS 24.04 and 26.04 and Fedora 44 and 45, and for other distros where that's easy. A
signed apt/dnf repository comes later; this work gets the packages right first. Flathub is on hold
(see Decisions).

The upstream name `cosmic-ext-mail` also goes. The maintainer doesn't want it anywhere in the app,
so the crate, the binary and the package are all called `cosmicmail`.

## Approach
**Rename to `cosmicmail`**
- `Cargo.toml` `name = "cosmicmail"`, so the binary is `cosmicmail` and the library crate is
  `cosmicmail` (`use cosmicmail::…` in `src/features/reader/`).
- `i18n/<lang>/cosmic_ext_mail.ftl` becomes `cosmicmail.ftl`. Both `fl!` and `build.rs` (xdgen) find
  the file by the crate's name.
- `justfile` `name`, `resources/app.desktop` `Exec`, the metainfo `<binary>`, the Flatpak manifest,
  `AGENTS.md` and `README.md` are updated. The README keeps its credit and link to the upstream
  project, which is upstream's name, not ours.
- The app ID `app.cosmicmail.Mail` doesn't change, so settings, the mail cache, single-instance
  handover and the account store stay as they are. The Secret portal keys the store by the systemd
  unit that the launcher derives from the desktop file name (checked on 2026-12-17: the running app is
  in `app-app.cosmicmail.Mail@….service`), not by the binary name.
- The accounts library's store entry name (`cosmic-ext-orbit/accounts/store/v1`) isn't touched:
  changing it would make every existing account store unreadable.

**Packaging** (in `Cargo.toml` metadata, built with `cargo-deb` and `cargo-generate-rpm`)
- Package `cosmicmail`. It contains the binary, desktop entry, metainfo (in `share/metainfo`), the
  colour and symbolic icons, and the licence.
- Dependencies: shared libraries are found automatically (`dpkg-shlibdeps` for the `.deb`, the ELF
  reader built into `cargo-generate-rpm` for the `.rpm`). The libraries the app loads at runtime,
  which the automatic search can't see, are declared by hand: Wayland client, Wayland EGL and EGL.
  The `.rpm` names them by soname (`libEGL.so.1()(64bit)`) so it works on Fedora and openSUSE alike.
  Recommends: `xdg-desktop-portal` (sign-in, secrets, notifications) and the Vulkan loader.
- Built on Ubuntu 24.04 (glibc 2.39). That one build runs on every newer target: Pop!_OS 24.04 and
  26.04, Debian 13, Fedora 44 and 45, openSUSE Tumbleweed.
- `just deb` and `just rpm` recipes build the packages locally into `dist/`.

**Release workflow** (`.github/workflows/release.yml`)
- On a tag: build the AppImage, plus `.deb` and `.rpm` packages for x86_64 (on `ubuntu-24.04`) and
  aarch64 (on `ubuntu-24.04-arm`).
- Install test: each x86_64 package is installed in clean `ubuntu:24.04`, `ubuntu:26.04`,
  `debian:13`, `fedora:44`, `fedora:45` and `opensuse/tumbleweed` containers. Each test checks that
  the package manager resolves the dependencies, `ldd` finds every library, and the runtime-loaded
  libraries are present. The aarch64 packages get the same test in `ubuntu:24.04` and `fedora:45` on
  the Arm runner.
- Publishing waits for the x86_64 builds and tests. If the aarch64 job fails, the release still goes
  out without the Arm packages. `SHA256SUMS` covers every file.
- `workflow_dispatch` runs the builds and tests without publishing, to try the workflow on a branch.

**Other changes**
- `just install` puts the metainfo in `share/metainfo` (it used `share/appdata`), and
  `just uninstall` removes it.
- The README's install section leads with downloading the `.deb` or `.rpm`. Building from source
  moves below that.

## Out of scope
- A signed apt/dnf repository and GPG signing. They come next. The maintainer has no key yet, and
  this plan doesn't need one.
- Flathub, Snap and the AUR. Submitting to the distributions' own repositories is a possible later
  step.
- The website redesign and new screenshots, which get their own plan in `CosmicMail/website`.
- Systems older than Ubuntu 24.04 (Ubuntu 22.04, Debian 12).
- Tagging the first release: the maintainer runs `just tag 0.3.0`.

## Acceptance criteria
- [x] `cosmic-ext-mail` / `cosmic_ext_mail` appear nowhere in the repo except the README's credit to
      upstream, past plans and `Cargo.lock`'s dependency entries (`git grep -n -i "cosmic.ext.mail"`).
- [x] `just deb` and `just rpm` build packages whose file lists (`dpkg-deb -c`, `rpm -qlp`) hold
      `/usr/bin/cosmicmail`, the desktop entry, `/usr/share/metainfo/app.cosmicmail.Mail.metainfo.xml`,
      both icons and the licence, with the dependencies described above (`dpkg-deb -I`, `rpm -qp --requires`).
- [x] The generated desktop entry passes `desktop-file-validate`, and `appstreamcli validate` reports
      no errors.
- [ ] The release workflow parses (`actionlint`, if available; not run, see Decisions) and runs green:
      packages for both architectures, and every install test passes. GitHub only offers
      `workflow_dispatch` for workflows on the default branch, so this is run on `main` after
      merging and before tagging, or else it's proven by the first tag.
- [ ] The `.deb` installs on the maintainer's Pop!_OS 26.04 with `sudo apt install ./cosmicmail_*.deb`
      and launches from the launcher with existing accounts still readable (maintainer check).
- [x] `cargo build --release --locked` works, `just check` adds no new warnings over `main`, and
      `Cargo.lock` only changes this package's own name.
- Tests that must pass (`cargo test --release --locked`):
  - [x] all existing tests (44 passed and 2 ignored before this work; 45 passed and 2 ignored after)
  - [x] new `i18n::tests::english_strings_load`: the renamed `cosmicmail.ftl` is found, and `fl!("app-title")`
        is "CosmicMail" (this catches a broken rename, which would otherwise only show at runtime)

## Decisions & history
- 2026-12-17: Flathub was checked first and put on hold. Its rules don't allow "COSMIC" in a
  third-party app's name, require building SpiderMonkey from source, and don't allow AI-written
  manifests or AI-opened PRs. Another COSMIC mail client (Postnova) was told it was "way too new" at
  two weeks old. Revisit around February or March 2027.
- 2026-12-17: The maintainer chose `.deb`/`.rpm` files on GitHub Releases first, and their own signed
  repository later. The targets are Pop!_OS 26.04 and 24.04 and Fedora 45 and 44, mainly x86_64 with
  aarch64 as well. The package is called `cosmicmail`. No Snap or AUR.
- 2026-12-17: The maintainer accepted the recommendations: the website is a separate piece of work;
  the first packaged version is `0.3.0`; Ubuntu 24.04 is the oldest supported system; the README leads
  with downloads; the fake-mail screenshot account belongs to the website work. They asked for this to
  be built straight away.
- 2026-12-17: The maintainer asked for the name `cosmic-ext-mail` to go completely, overriding the
  recommendation to keep the binary name. Before making the change it was checked that the account
  store, settings and single-instance handover depend on the app ID, not the binary.
- 2026-12-17: Building on Pop!_OS 26.04 here links against glibc 2.43, which 24.04 (2.39) doesn't
  have, so the packages are built on Ubuntu 24.04 in CI.
- 2026-12-17: The binary loads Wayland, EGL and Vulkan at runtime, and also X11 and
  xkbcommon-x11 for the fallback (seen with `strings`). Automatic dependency detection misses these,
  so Wayland and EGL are declared by hand, and Vulkan is recommended. X11 isn't declared: COSMIC runs
  on Wayland.
- 2026-12-17: While renaming, `appstreamcli validate` flagged `<binaries>` inside `<provides>` as an
  unknown type. AppStream expects `<binary>` directly under `<provides>`, so that was fixed. The desktop
  entry's `%F` and empty `MimeType=` were removed, since the app opens no files.
- 2026-12-17: `cargo-deb` 3.8.0 and `cargo-generate-rpm` 0.21.1 (pinned in CI). Both package one
  copy of the binary stripped with `strip --strip-unneeded` (210 MB down to 156 MB). That's the same
  kind of stripping `cargo-deb` does by default, and `cargo-generate-rpm` doesn't strip at all. The
  built packages are about 41 MB (`.deb`) and 45 MB (`.rpm`).
- 2026-12-17: A local build here gives `Depends: libc6 (>= 2.43)`, which confirms that release
  packages must be built on Ubuntu 24.04. The `.rpm`'s automatic dependencies come from `ldd`, so
  they also list indirect libraries (brotli, bz2, png) by soname. That's harmless: every target ships
  them.
- 2026-12-17: Added `homepage = "https://cosmicmail.app"` to `Cargo.toml`, so the `.deb` links to the
  website rather than to GitHub.
- 2026-12-17: The packages' `Maintainer` is `CosmicMail <hello@cosmicmail.app>`, confirmed by the
  maintainer, who is setting up the address. The maintainer chose to release first and test the
  `.deb` on their machine afterwards.
- 2026-12-17: `actionlint` couldn't be run: downloading it was blocked in this session. The workflow
  was only checked to be valid YAML, so its first `workflow_dispatch` run is the real test.
- 2026-12-17: `just check`: 78 warnings on this branch and 78 on `main`.

