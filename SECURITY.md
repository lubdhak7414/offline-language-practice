# Security

## Reporting a vulnerability

Report privately through GitHub's [Security Advisories](../../security/advisories/new)
rather than a public issue. Expect an acknowledgement within a week.

Please include what you did, what happened, and what you expected. A proof of
concept helps; a working exploit is not required and is not expected.

## What this app does and does not do

It is an offline desktop app by default. It has no account, no server, no
telemetry, and no analytics. Practice audio, transcripts and review history
stay in a local SQLite database. Nothing in Practice, Review or Progress is
transmitted.

The app makes network requests in exactly three situations. The first is
downloading model files, during first-run onboarding or from Settings. Those
requests go to `huggingface.co` over HTTPS. The second is checking for
updates, which is **off unless you turn it on**, plus pressing Settings →
Check now. That request goes to `github.com` over HTTPS. The third is the
optional Live conversation screen, described next. Everything else —
speech recognition, speech synthesis, grammar checking, scheduling — runs
on-device with the network off.

## Live conversation (optional, online)

Live conversation is off by default and invisible until you turn it on in
Settings, accept a notice, and save your own API key for Google Gemini or
OpenAI. It does not score pronunciation and never writes to practice
attempts, sessions, reviews or statistics.

- **When audio leaves the device.** Only while a live session runs. The
  app opens a secure WebSocket (`wss://`) to the provider you chose, sends
  your microphone audio, and plays back the spoken reply. A banner reading
  "Live: audio is leaving this device" with a Stop button shows on every
  screen for as long as a session runs. Nothing is sent at startup, from
  other screens, or when no session is running.
- **Hosts.** `generativelanguage.googleapis.com` (Gemini) or
  `api.openai.com` (OpenAI), whichever you chose. The Test key button in
  Settings sends one HTTPS request to the same host with your key, so you can
  check it works; it sends no audio.
- **What the provider receives.** Your key (the Gemini connection carries it
  as a `key=` parameter in the connection address, the OpenAI one as an
  `Authorization` header; both are UNVERIFIED against live providers until
  the release spike), the model name from Settings, a short built-in
  instruction describing the scenario you picked (conversation or interview),
  and your microphone audio for the session. It sends back audio, transcripts
  and usage figures. What the provider does with that content is governed by
  your agreement with them; the in-app notice says Google's free tier may use
  content to improve its products, which is also UNVERIFIED against current
  terms. You are billed by the provider, and the longest-session limit in
  Settings (1 to 30 minutes, default 10) stops every session.
- **Consent.** Turning the feature on is not enough. A start is refused
  until you accept the notice, and the acceptance is stored as a version
  number. When the notice text changes, the version rises and you are asked
  again. Turning the feature off, or withdrawing consent, ends a running
  session at once.
- **Limits.** One session at a time. A session ends at the time cap, after
  120 seconds of silence, when the provider ends it, or when you press Stop.
- **No recording.** Audio is not saved by the app. Transcripts are held in
  memory for the session and are not written to the database. Audio,
  transcripts and keys are never logged. Provider error text is scrubbed of
  keys before it reaches the screen.
- **Where the key is kept.** In your operating system's keychain (macOS
  Keychain, Windows Credential Manager, or Secret Service such as GNOME
  Keyring or KWallet on Linux). If no keychain is usable, the key is held in
  memory for that run only, the app says so, and you enter it again next time.
  There is no plaintext file. The key is never in the SQLite database,
  `app_settings`, a backup, the diagnostics report, a log, or the app's
  preferences as the web view sees them; the web view can save or remove a
  key but cannot read one back. The Rust side reads it only when you start a
  session or press Test key. The keychain backends on macOS and Windows have
  not been exercised by the maintainer, and the Linux backend has not been
  tested against a real Secret Service yet.

Settings → Diagnostics can save a text report to a file you choose, for
attaching to a bug report. It is written locally and never sent by the app.
It holds the version, platform, model status, settings and counts of decks,
cards, reviews and practice attempts. It leaves out recordings, transcripts,
card and prompt text, the microphone's name, and any API key.

## Model integrity

Model files are large binaries that get loaded into the inference runtime, so
where they come from matters.

Every URL is pinned to an immutable upstream commit, never a branch. This is
not hypothetical: an earlier version of `scripts/download-models.sh` fetched
from `resolve/main/…`, and that URL now returns 404 because the upstream
repository reorganized its directories. A branch reference is a promise
upstream never made.

Every file has a hard-coded sha256 that is verified before the file is
installed. Downloads land in `<name>.part` and are only renamed into place
after the hash matches, so an interrupted or tampered download can never be
mistaken for a complete one. There is no flag to skip verification — a
silently wrong model produces silently wrong output, which is worse than no
model at all.

The same hashes appear in `src-tauri/src/download.rs` and
`scripts/download-models.sh`. Re-pinning a revision means updating both.

## Code signing

Releases are **not code-signed**, on any platform. This is a deliberate,
documented choice rather than an oversight:

- **macOS.** Gatekeeper blocks unsigned and un-notarized apps. Notarization
  requires an Apple Developer account at $99/year, with no fee waiver for
  individuals. Until that exists, macOS users should build from source, or
  knowingly accept the risk: since macOS 15 (Sequoia), Control-click → Open
  no longer bypasses Gatekeeper; open the app once, then choose System
  Settings → Privacy & Security → Open Anyway. The equivalent from a
  terminal is `xattr -d com.apple.quarantine /Applications/<app>.app`.
- **Windows.** Microsoft's own signing service (Artifact Signing, from
  $9.99/month) accepts individual developers only in the United States and
  Canada. A signature no longer buys an instant pass either: EV certificates
  stopped bypassing SmartScreen, and signed files still warn until
  reputation builds. Expect a SmartScreen warning: "More info" then "Run
  anyway". On Windows 11 with Smart App Control turned on, unsigned files
  are blocked outright and there is no "Run anyway". That check covers
  every executable, not only downloads, so building from source does not
  help either: those users cannot run the app until releases are signed. Free signing for open-source
  projects (SignPath Foundation) is the planned route once releases have a
  download history, which it requires.
- **Linux.** Unsigned AppImage and `.deb` artifacts are normal.

What is offered instead of a signature is verifiable provenance. Every release
publishes a `SHA256SUMS` file, and every artifact carries a
[build attestation](https://docs.github.com/actions/security-guides/using-artifact-attestations)
tying it to the exact workflow run and commit that produced it:

```bash
sha256sum -c SHA256SUMS --ignore-missing
gh attestation verify <file> --repo <owner>/<repo>
```

That proves the binary came from this repository's CI, which is a stronger
claim than most code signatures make. It does not prove the code is safe.

## Automatic updates

Off by default. When you turn on "Check for a new version each time the app
starts" (Settings, or the model-download step of setup), the app fetches
`https://github.com/lubdhak7414/offline-language-practice/releases/latest/download/latest.json`
once per launch. "Check now" does the same once, when pressed. The request
contains no information about you or your practice; GitHub sees your IP
address and a `tauri-plugin-updater` user agent, as with any connection. The
decision is enforced in the app's Rust code, not in its web view.

Updates are signed with a minisign key held only in this repository's CI
secrets. The app carries the public key, rejects any download whose signature
does not verify, and rejects a signature made for a different version than
the one announced (`requireSignedVersion`). An update is installed only when
you press Install.

- **AppImage, macOS, Windows (NSIS or MSI):** the app downloads, verifies and
  installs the update, then restarts. On Windows the installer closes the app
  and reopens it.
- **.deb and .rpm:** the app tells you a new version exists but does not
  install it. Your package manager owns those files, and installing a package
  needs root, which the app will not ask for.
- **macOS:** run the app from `/Applications` after removing the quarantine
  flag (see Code signing). A copy launched straight from Downloads runs from a
  read-only location and cannot update itself.

`latest.json` and every `.sig` file are listed in `SHA256SUMS` and covered by
the build attestation, like the installers. Only published, non-pre-release
releases are ever offered: GitHub's `releases/latest` does not resolve to a
draft or a pre-release.

## Hardening in the app

- A Content Security Policy is enforced in both dev and release builds
  (`app.security.csp` in `src-tauri/tauri.conf.json`). `object-src` is
  `none`, `frame-ancestors` is `none`, and `connect-src` does not include
  any remote origin — the webview cannot reach the network at all. Model
  downloads, update checks and the Live conversation connection all happen
  in Rust, not in the webview, so Live conversation did not change the
  policy: no `wss:` or other remote origin was added, and none should be.
  The Live screen's capabilities and plugin permissions are unchanged too.
- The web view holds no updater capability. `updater:*` permissions are not
  granted; checks and installs go through the app's own Rust commands.
- The frontend holds no SQL capability. `sql:*` permissions are deliberately
  not granted; every database access goes through the app's own Rust
  commands, which use bound parameters throughout.
- Restores never swap a database file underneath an open connection. A
  validated backup is staged and installed before the SQL plugin opens its
  pool, and the previous database is rotated aside rather than overwritten.
