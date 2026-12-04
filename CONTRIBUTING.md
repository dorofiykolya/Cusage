# Contributing to Cusage

Cusage is a Rust desktop application and CLI with a static web interface and a Chromium extension. Start with an issue if a change affects account identity, data collection or update distribution. A small fix can go straight into a pull request.

## Run a development build

Install a current stable Rust toolchain (minimum 1.92), platform prerequisites from the [Tauri setup guide](https://v2.tauri.app/start/prerequisites/) and a Chromium-based browser. On Debian or Ubuntu, install the development packages for GTK 3, WebKitGTK 4.1, X11 and OpenSSL, along with a C compiler and pkg-config. The CI workflow lists the distribution-specific packages. Windows builds use Visual Studio C++ Build Tools and WebView2. macOS builds use Xcode Command Line Tools.

From the repository root run:

```sh
cargo build --locked --workspace
cargo run --locked -p cusage-desktop
```

The first command builds both executables into the same directory. The GUI locates its CLI companion there. Set `CUSAGE_DATA_DIR` to a new absolute directory when testing with disposable accounts. Browser native messages run under the environment inherited by the browser, which must point at that same directory for an isolated end-to-end test.

## Project layout

| Location | Responsibility |
|---|---|
| `crates/core` | SQLite, account identity, Claude Code profiles, shared language settings and the native messaging protocol |
| `crates/cli` | Terminal commands, localized help and machine-readable output |
| `crates/desktop` | Tauri commands, terminal integration, workspace launching and updates |
| `ui` | Account list, settings, display preferences and CLI guide |
| `extension` | Browser pairing and collection of visible Usage and Billing fields |
| `extension/tests` | Synthetic pages and browser regression tests |
| `scripts`, `packaging`, `.github/workflows` | Verification, packaging and release automation |

## Verify a change

```sh
cargo fmt --all -- --check
cargo test --locked --release --workspace
cargo build --locked --release --workspace
node --test extension/tests/worker.test.mjs extension/tests/browser.test.mjs extension/tests/locales.test.mjs tests/dashboard.test.mjs
python3 scripts/smoke.py
```

Chat synchronization tests use three disposable Claude Code profiles and a fake local client. The GUI and scheduler share the same five-minute checks and SQLite journal. Set `CUSAGE_DATA_DIR` when exercising the CLI against a fixture. This keeps its account inventory separate and prevents it from registering a timer for your normal installation. You can test a due check in that environment with `cusage chats code sync tick`. Use `cusage chats code sync history` to inspect the run, then `cusage chats code sync history --run ID --json` for individual changes. When testing removal, check separately for archiving, explicit deletion in Cusage, disappearance after an external edit and an unreadable profile. Only an explicit deletion generates a confirmed deletion event.

On Windows use `py` for Python. The browser tests require Node 20+ and Chrome, Chromium or Edge. Set `CUSAGE_TEST_BROWSER` if the executable lives outside the usual locations. The smoke test runs against the compiled CLI, uses a temporary data directory and checks account separation and browser messages.

The in-app walkthrough uses translated text in `ui/guide-locales.js` and screenshots of the same interface in `ui/guide-images`. After changing a pictured control, run `node scripts/guide-images.mjs` with the same test browser. It uses synthetic accounts for all seven languages and prints the image dimensions used by `ui/guide.js`.

Each animated lesson in `ui/lesson-scenes.js` pairs a read-only illustration with an action and its outcome. Put its captions in `ui/lesson-locales.js` and route the final button to an existing screen in `ui/guided-actions.js`. Use fictional accounts. Test the lesson from first launch and its contextual help button, including keyboard controls and reduced motion. Release highlights are maintained in the [release guide](docs/releases.md).

For a change to native Desktop session routing, run `python3 tests/macos/desktop_session_routing.py` in a logged-in macOS desktop session with Xcode Command Line Tools. It builds two temporary AppKit receiver processes with the same bundle ID, checks that a mismatched executable is rejected and verifies that the selected process alone receives the synthetic session link. The test uses its own data and runs independently of Claude Desktop.

For a collector change, add a minimal synthetic fixture reproducing the layout. Verify that missing fields display as unknown and that a changed identity cannot update a previously bound account. Keep tokens, cookies, session transcripts, real email addresses and unredacted invoices out of fixtures and issues.

For a user-facing change, update the relevant language catalogs and verify at least one long translation, keyboard navigation and both color themes. Command names, JSON keys, account IDs and workspace paths are stable interfaces for existing scripts.

## Pull requests

Describe the user-visible change, how to reproduce the original behavior and the checks you ran. Include a screenshot for interface changes using synthetic accounts. Keep each change focused so it can be reviewed and reverted independently. Contributions are accepted under the project's [MIT license](LICENSE).
