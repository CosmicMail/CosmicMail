# Signed apt and dnf repository at packages.cosmicmail.app

## Context
Since 0.3.0, each release has a `.deb` and an `.rpm`, but users have to download every new version
by hand. The maintainer wants a tagged release to reach users through their normal updates:
`sudo apt update && sudo apt full-upgrade` on Pop!_OS, Ubuntu and Debian, and `sudo dnf upgrade` on
Fedora. The packaging plan (`plans/20261217_deb_rpm_packages.md`) left a signed apt/dnf repository
for later because there was no signing key yet. This plan adds it.

Pushing a tag must do everything: build, sign, publish the GitHub release, and update the
repository.

## Approach
**Hosting**
- The repository is served by GitHub Pages from the app repo (`CosmicMail/CosmicMail`), with the
  custom domain `packages.cosmicmail.app`. The maintainer has already added the DNS record, and it
  resolves to GitHub Pages. The site (`cosmicmail.app`) stays on the website repo's own Pages.
- Pages is deployed by the release workflow from an Actions artifact, not from a branch. Each release
  rebuilds the whole repository from scratch, so old packages never pile up in git.
- The repository holds the **last 3 versions**: the release being built plus the two newest earlier
  ones, downloaded from GitHub Releases. That's about 470 MB, well under Pages' 1 GB limit. Only
  versions from 0.3.1 on qualify, because 0.3.0's `.rpm` files aren't signed and dnf would refuse
  them.

**Layout**
```
packages.cosmicmail.app/
  index.html               a short page saying what this is, linking to cosmicmail.app
  cosmicmail.asc           the public key
  cosmicmail.sources       the apt source file (the same one the .deb installs)
  cosmicmail.repo          the dnf and zypper repo file (the same one the .rpm installs)
  deb/dists/stable/        InRelease, Release, Release.gpg, main/binary-{amd64,arm64}/Packages(.gz)
  deb/pool/main/c/cosmicmail/*.deb
  rpm/repodata/            repomd.xml, signed as repomd.xml.asc
  rpm/*.rpm                both architectures; dnf picks the right one
```
- apt: one suite, `stable`, with component `main`, because one `.deb` serves every supported system.
  The indexes are made with `apt-ftparchive`, and `Release` is signed as both `InRelease` and
  `Release.gpg`.
- dnf: indexed with `createrepo_c`, and `repomd.xml` is signed. Each `.rpm` is also signed itself
  (`rpmsign`), so `gpgcheck=1` and `repo_gpgcheck=1` both hold.
- Building the repository is a script, `packaging/build-repository.sh`, which CI runs. It takes a
  folder of packages, a GPG key and an output folder, so it can also be run by hand.

**The packages set up the repository themselves**
- The `.deb` installs `/etc/apt/sources.list.d/cosmicmail.sources`, a deb822 file with the public key
  written into its `Signed-By` field (apt has supported that since 2.3.10; Ubuntu 24.04 has 2.7 and
  Debian 13 has 3.0).
  - `cargo-deb` treats files under `/etc` as config files, so dpkg updates the file with the package,
    keeps a user's own changes, and removes it on `apt purge`.
  - With the key inside the source file, there's no separate key file that `apt remove` could delete
    while the source stays behind, which would make `apt update` fail.
  - No install scripts are needed.
- The `.rpm` installs `/etc/yum.repos.d/cosmicmail.repo` (`config = "noreplace"`), which points at
  `https://packages.cosmicmail.app/cosmicmail.asc` for the key. dnf asks once to import it.
- **openSUSE:** zypper doesn't read `/etc/yum.repos.d`. Rather than put a second file on every Fedora
  system, the README gives openSUSE users one command:
  `sudo zypper addrepo https://packages.cosmicmail.app/cosmicmail.repo`. The same `.repo` file works
  for zypper.
- `cosmicmail.sources` is generated from the committed public key (`packaging/cosmicmail.asc`) by the
  `package-binary` recipe, so the key is only stored once. `cosmicmail.repo` is committed as is.
- People who prefer to add the repository before installing get the exact same files from
  `packages.cosmicmail.app`. Because the files are identical, installing the package afterwards
  doesn't prompt about a changed config file.

**The signing key** (the maintainer makes it; the private key and passphrase never pass through an
agent)
- RSA 4096, for signing only, with no expiry. The revocation certificate is kept offline.
- Stored as two secrets on a GitHub environment called `release`, which only tag runs may use:
  `PACKAGE_SIGNING_KEY` (the armored private key) and `PACKAGE_SIGNING_PASSPHRASE`.
- The steps:
  ```sh
  gpg --quick-generate-key "CosmicMail Packages <hello@cosmicmail.app>" rsa4096 sign never
  FPR=$(gpg --list-keys --with-colons "CosmicMail Packages" | awk -F: '/^fpr/ {print $10; exit}')
  # Public key, for the repo (give the file to the agent, or commit it):
  gpg --armor --export "$FPR" > packaging/cosmicmail.asc
  # Secrets for CI (the passphrase is asked for interactively):
  gpg --armor --export-secret-keys "$FPR" | gh secret set PACKAGE_SIGNING_KEY -R CosmicMail/CosmicMail --env release
  gh secret set PACKAGE_SIGNING_PASSPHRASE -R CosmicMail/CosmicMail --env release
  # Backup, kept offline (password manager or USB stick), with the revocation certificate:
  gpg --armor --export-secret-keys "$FPR" > cosmicmail-packages-private.asc
  cp ~/.gnupg/openpgp-revocs.d/"$FPR".rev cosmicmail-packages-revoke.asc
  ```

**Release workflow** (`.github/workflows/release.yml`). The existing build and install-test jobs
don't change. After them:
1. `repository` signs the `.rpm` files and builds the repository. A tag run uses the real key from
   the `release` environment, and fails if it isn't the committed `packaging/cosmicmail.asc`. A
   `workflow_dispatch` run uses a throwaway key generated in the job, so the whole pipeline can be
   tried on a branch without the real key. The job downloads the two newest earlier releases'
   packages (0.3.1 or newer), adds this run's, runs `build-repository.sh`, and uploads the result
   as the Pages artifact. It also uploads the signed packages for `publish`.
2. `repository-test` checks the built repository in clean containers: Ubuntu 24.04 and 26.04,
   Debian 13, Fedora 44 and 45, and openSUSE Tumbleweed. Each one:
   - installs the package by hand, as a new user would;
   - points the repository file that the package installed at the built repository through a
     `file:` URL;
   - checks that `apt update`, `dnf makecache` or `zypper refresh` verifies the signatures;
   - checks that `apt install cosmicmail` / `dnf install cosmicmail` / `zypper install cosmicmail`
     resolves to this version from the repository.
3. `publish` (tags only), after the repository tests pass, publishes the GitHub release as before,
   with the signed `.rpm` files. The release and the repository have identical files, and
   `SHA256SUMS` matches both.
4. `deploy-repository` (tags only) deploys Pages once the release is published. A broken key or
   repository is never published to users.

**Settings changed by the agent** (the maintainer agreed to this on 2026-12-18)
- Turn on GitHub Pages for `CosmicMail/CosmicMail`, with source "GitHub Actions", the custom domain
  `packages.cosmicmail.app`, and HTTPS enforced once the certificate is issued.
- Allow tags to deploy to the `github-pages` environment. By default only the default branch can,
  which would block a release.
- Create the `release` environment, limited to tags.

**Docs**
- `README.md`: the install section says that installing the `.deb` or `.rpm` also turns on updates
  through apt or dnf. It gives the commands for adding the repository first, and the zypper command.
- **Website** (`CosmicMail/website`, a separate PR on its own branch, made as part of this work): the
  download section says the same thing, in the site's style. That PR should be merged after 0.3.1 is
  out and `packages.cosmicmail.app` serves the repository.

## Out of scope
- Tagging 0.3.1: the maintainer runs `just tag 0.3.1` after merging.
- Making the key and setting the secrets: the maintainer does that, following the steps above.
- Moving 0.3.0 users across: nobody is using it yet (maintainer, 2026-12-18).
- Beta or nightly channels, an AppImage update feed, Flathub, Snap, AUR, Launchpad PPA and COPR.
- A zypper repo file inside the `.rpm`.

## Acceptance criteria
- [x] `just deb` and `just rpm` build packages that contain the repository file
      (`dpkg-deb -c`, `rpm -qlp`): in the `.deb` it's a conffile (`dpkg-deb -I` → `conffiles`), in the
      `.rpm` a `%config(noreplace)` (`rpm -qp --configfiles`). The `.sources` file's key matches
      `packaging/cosmicmail.asc`.
- [x] `packaging/build-repository.sh` passes `shellcheck` and, given the local packages and a
      throwaway key, writes the layout above. `gpgv` verifies `InRelease`, `Release.gpg` and
      `repomd.xml.asc`. (This needs `apt-utils`, `createrepo-c` and `rpm` installed here; if they
      aren't, it's checked in CI only and recorded below.) Checked in CI; `shellcheck` wasn't run,
      but `bash -n` passes on every script.
- [x] A `workflow_dispatch` run of the release workflow on this branch is green: builds, install tests,
      signing with the throwaway key, repository build and every `repository-test` container. Nothing
      is published or deployed.
- [ ] `actionlint` passes, if it can be run (it couldn't last time; see the packaging plan).
- [x] Pages is on with `packages.cosmicmail.app`, tags may deploy to `github-pages`, and the `release`
      environment exists, limited to tags.
- [x] `cargo build --release --locked` works, `just check` adds no warnings over `main`, and
      `cargo test --release --locked` passes all existing tests. No Rust code changes, so there are
      no new tests.
- [ ] After the maintainer tags 0.3.1 (maintainer check):
      - `https://packages.cosmicmail.app/cosmicmail.asc` is served over HTTPS.
      - On the maintainer's Pop!_OS 26.04, `sudo apt install ./cosmicmail_0.3.1-1_amd64.deb` installs
        the source file, and `sudo apt update` reads the repository without warnings.
      - A later release then arrives with `sudo apt full-upgrade`.
- [x] The website PR is open, with the repository instructions.

## Decisions & history
- 2026-12-18: The maintainer chose their own repository on GitHub Pages over a hosted service
  (Cloudsmith) or Launchpad/COPR. Launchpad and COPR build from source, which the SpiderMonkey and
  Servo build makes painful, and a PPA builds offline.
- 2026-12-18: The maintainer agreed:
  - The packages add the repository when they're installed, as VS Code does.
  - Both apt and dnf get a repository, and apt has a single `stable` suite.
  - Keep the last 3 versions.
  - An RSA 4096 key with no expiry and an offline revocation certificate. An expiry date would break
    every user's updates if renewal were forgotten.
  - CI tests in containers, plus the maintainer's own upgrade test after release.
  - The version is 0.3.1.
  - The website change is part of this work.
- 2026-12-18: The agent chose (left to it by the maintainer):
  - Pages on the app repo rather than a separate `CosmicMail/packages` repo. The release workflow
    can deploy directly, with no access token across repos.
  - openSUSE gets a documented `zypper addrepo` command rather than a second repo file in the `.rpm`.
- 2026-12-18: `packages.cosmicmail.app` resolves to GitHub Pages (185.199.108–111.153). The app
  repo had no Pages site yet (`gh api repos/CosmicMail/CosmicMail/pages` → 404).
- 2026-12-18: The key goes inside the `.sources` file rather than in
  `/usr/share/keyrings/cosmicmail.gpg`. A keyring file would be removed by `apt remove`, but the
  source file in `/etc` stays until purge, so `apt update` would then fail on a source with a missing
  key.
- 2026-12-18: `.rpm` signing moves from the build jobs to a `sign` job. Only that job and the
  repository job need the key, and the build jobs keep running on branches without it.
- 2026-12-18: The packaging plan said `workflow_dispatch` only works for workflows on the default
  branch. `release.yml` is on `main` now, so `gh workflow run release.yml --ref package-repository`
  runs this branch's version of the file.
- 2026-12-18: None of `apt-ftparchive`, `createrepo_c`, `rpmsign`, `podman` or `docker` is installed
  here, only `gpg`. Local checks are limited to what those allow; CI does the rest.
- 2026-12-18: The build order changed from the plan. The repository is now built and tested **before**
  the release is published, not after, and signing moved into the repository job. If the repository
  fails, the whole release waits, so the GitHub release and `packages.cosmicmail.app` never disagree.
- 2026-12-18: The settings were changed through the API:
  - Pages was turned on with `build_type=workflow` and the domain `packages.cosmicmail.app`. GitHub
    reports the domain as verified, and the certificate was still pending at the time.
  - A tag policy (`*`) was added to `github-pages`, next to the existing `main` policy.
  - The `release` environment was created, allowing tags (`*`) only.
- 2026-12-18: The maintainer made the key: RSA 4096, no expiry, fingerprint
  `1BFD A262 1E66 268C C40B 5897 99E9 2300 A7CC 54AC`. `PACKAGE_SIGNING_KEY` and
  `PACKAGE_SIGNING_PASSPHRASE` are set on `release`. Only the public key is committed.
- 2026-12-18: Local checks, with a throwaway key:
  - With apt 3.2 here and a `file:` repository signed by the same key, the generated `.sources` file
    gives a clean `apt-get update` and the right candidate. Signed with a different key, it's
    refused ("NO_PUBKEY … is not signed").
  - A `.deb` built with `cargo deb` lists `/etc/apt/sources.list.d/cosmicmail.sources` in
    `conffiles`.
  - The `.rpm` side couldn't be checked here (no rpm tools), so CI checks it with
    `rpm -qp --configfiles`.
  - `shellcheck` isn't installed, so it wasn't run.
- 2026-12-18: `install`/`uninstall` in the `justfile`, the Flatpak and the AppImage deliberately don't
  get the repository files. Only the `.deb` and `.rpm` update through a package manager.
- 2026-12-18: Website PR: CosmicMail/website#4, to merge after 0.3.1 is out.
- 2026-12-18: First trial run (50318501572): everything up to the repository job passed. That job
  failed with `sign-rpms.sh: line 25: unexpected EOF while looking for matching '`. The apostrophe in
  `${SIGNING_KEY:?…key's…}` opens a quote even inside double quotes. It was reworded, and `bash -n`
  now passes on every script.
- 2026-12-18: Second trial run (50323025304): all 20 jobs passed, and publish and deploy were skipped
  as they should be. Neither earlier release qualified, as expected ("Earlier releases kept:" was
  empty).
  - `rpmkeys` reports "digests signatures OK" for both `.rpm` files.
  - `gpgv` verifies `InRelease`, `Release.gpg` and `repomd.xml.asc`.
  - apt (Ubuntu 24.04 and 26.04, Debian 13) reads the repository through the installed source file
    with no warnings, and after `apt remove` installs 0.3.0-1 from the repository.
  - dnf (Fedora 44 and 45) imports the key from `gpgkey` and installs from the repository.
  - zypper (Tumbleweed) does the same.
  - Installing the downloaded `.rpm` on Fedora logs a harmless "NOKEY" notice, because the key isn't
    imported until dnf first uses the repository.
- 2026-12-18: `actionlint` wasn't run: it isn't installed, and downloading it needs the maintainer's
  OK. The two trial runs are the real check.
