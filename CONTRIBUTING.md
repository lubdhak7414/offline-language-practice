# Contributing

Thanks for looking. This is an offline English-practice app: conversation
practice and interview practice, running on the user's machine, with one optional online screen.

## Scope

English only, on purpose. The speech recognition model, the voice, and the
grammar rules are all English-specific, and "add another language" means
finding, licensing, hashing and shipping a new model for each subsystem.
Multi-language support is out of scope; a fork is a reasonable answer.

Anything that sends user audio, transcripts or review history off the machine
is out of scope, with one exception: the optional Live conversation screen
(docs/live-conversation.md). It is off by default, needs the user's own API
key and a recorded consent, and sends audio only while a session runs. The
other network requests are downloading model files from a pinned URL and,
only if the user opts in (or presses Check now), asking this repository's
GitHub Releases for a newer version. Keep it that way: a new request needs
the same opt-in and a SECURITY.md entry, a new Live provider host needs both
plus a consent version bump, and nothing may add a remote origin to the
Content Security Policy. Network code belongs in Rust, not the web view.

## Getting set up

Requires Rust 1.90 or newer, Node 22.22.2 or newer, and `cmake` (the
bundled espeak build needs it). On Linux also install the Tauri system
dependencies listed in `.github/workflows/ci.yml`.

On Cargo 1.100 and newer, a fresh build panics in the `ort-sys` build script
until these directories exist (add `release` for release builds):

```bash
mkdir -p src-tauri/target/debug/build/examples src-tauri/target/debug/build/deps
```

```bash
npm install
./scripts/download-models.sh   # ~456 MB; or let the app fetch them on first run
npm run tauri dev
```

One terminal is enough — `beforeDevCommand` starts Vite.

On Linux with an NVIDIA GPU under Wayland, WebKitGTK's DMA-BUF renderer can
crash the window at launch. If that happens:

```bash
WEBKIT_DISABLE_DMABUF_RENDERER=1 npm run tauri dev
```

## Before you push

```bash
just check      # or the four commands below
```

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked --all-targets
npm test
```

CI runs exactly these, plus a cross-platform compile on Linux, macOS and
Windows, and a check that `package.json`, `tauri.conf.json` and `Cargo.toml`
all report the same version.

## House rules

These exist because breaking them has already cost real debugging time.

**Clippy warnings are errors.** The crate is built as `staticlib`/`cdylib`
too, so an unreferenced `pub` item is a hard error, not a warning. A helper
written "for the next commit" will fail the build.

**The minimum Rust version is 1.90**, the highest any dependency needs. CI
builds on exactly that version, so a dependency bump that raises it fails
until `rust-version` in `src-tauri/Cargo.toml` is raised too.

**No `ALTER TABLE` after migration 4.** SQLite has no
`ADD COLUMN IF NOT EXISTS`, and a partially-failed migration re-runs. Extend
the schema with sidecar tables and `LEFT JOIN`. Every statement must be
`CREATE TABLE IF NOT EXISTS`, `CREATE INDEX IF NOT EXISTS` or
`INSERT OR IGNORE`. A new `MIGRATION_N_SQL` in `db.rs` must also be
registered in the `Migration` vec in `lib.rs::run`.

**Deletes remove children explicitly.** `PRAGMA foreign_keys` is per
connection and the SQL plugin owns the pool, so cascade cannot be relied on.
Delete child rows first, in one transaction.

**Never fabricate a score.** Pronunciation is only scored where a reference
text exists. Open-ended answers show "Not scored for free speaking" rather
than a number that means nothing.

**Adding a backend command means touching four files.** `lib.rs` (the command
plus its entry in `generate_handler!`), then `src/ipc/types.ts`,
`src/ipc/commands.ts` and `src/ipc/mock.ts`. `contract.test.ts` fails
otherwise, by design. Nothing outside `src/ipc/` may call `invoke` or
`listen`.

**Built-in prompts are letters only.** A read-aloud target in
`prompts_seed.rs` must be plain A-Z and apostrophes (write numbers and times
as words), because the recogniser cannot produce digits or accents and the
prompt could never match. A test enforces it. Use American spelling in the
wording, add new ids at the end of their category, and never reuse or renumber
one: practice history refers to prompts by id.

**A new screen or state gets an accessibility check.** `src/test/axe.ts` has
`expectNoA11yViolations(container)`; call it in the component test. After
changing colours in `tokens.css`, run `node scripts/contrast.mjs`.

**Every phase stays green without model files.** New logic belongs in pure
modules or in-memory SQLite tests. Tests that need the network are
`#[ignore]`d and named `network_*`; run them with `just test-net`.

## Models

Model URLs are pinned to immutable commits and verified by sha256. The same
values live in `src-tauri/src/download.rs` and `scripts/download-models.sh`;
if you re-pin a revision, update both and run `just test-net`, which is the
only check that the pinned URLs still resolve to the bytes the catalog
expects. See SECURITY.md for why this is strict.

The voice needs espeak-ng's data directory at runtime. An English subset is
vendored in `src-tauri/resources/espeak-ng-data/` and bundled with the app;
its format is tied to the espeak-ng version inside `espeak-rs-sys`, so after
bumping `piper-rs` or `espeak-rs-sys` re-run `./scripts/vendor-espeak-data.sh`
and the `real_models` tests.

## License

The project is GPL-3.0-or-later (see LICENSE and the README's License
section for why). By contributing you agree that your contribution is
licensed the same way. A new dependency must be under a GPL-3.0-compatible
license; `cargo deny` enforces the list in `src-tauri/deny.toml`.

## Commits and pull requests

Conventional-style subjects (`feat(srs):`, `fix(ui):`, `ci:`) in the
imperative mood. Say what changed and why; the diff already says how.
A change a user would notice also gets a line under `## [Unreleased]` in
CHANGELOG.md.

Adding a UI change? `scripts/screenshot.sh` regenerates
`docs/screenshot.png` headlessly (Linux, needs weston).

Small PRs get reviewed faster. If you are planning something large, open an
issue first so the design can be argued about before you write it.
