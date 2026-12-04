# Publishing a Cusage release

The release workflow builds installers and tests the bundled CLI on native runners for Windows x64, Apple Silicon and Intel macOS, and Linux x86_64 and arm64. The release index verifies every platform update signature against the public key in the desktop configuration before creating the update feed. Packaging templates live in `packaging/`.

## Publish

For a release with a new user-facing feature, add its first stable version to the release list in `ui/welcome.js`. Supply the highlight in all seven languages in `ui/welcome-locales.js` and link it to the relevant walkthrough and destination. Keep earlier entries so someone who skips a version can see its highlights on the next upgrade.

1. Update the workspace package version in `Cargo.toml` and the matching `version` in `crates/desktop/tauri.conf.json`. Refresh and commit `Cargo.lock` and the release changes. Run the checks in [CONTRIBUTING.md](../CONTRIBUTING.md).
2. Push the release commit to `main`. Create an annotated tag matching both version fields, such as `git tag -a v1.2.3 -m 'Cusage 1.2.3'`, then `git push origin v1.2.3`.
3. Watch **Actions → Publish Cusage**. Each platform stages the companion CLI, builds the native bundles, verifies their contents and uploads build artifacts. The Windows job also tests the local Chocolatey package. The publishing job collects the complete set, checks signatures, creates `latest.json` and `SHA256SUMS`, uploads to a draft and publishes it.
4. Check the public release. Download a native installer and the updater manifest. Confirm that the five platform URLs in the manifest point to that tag. For a stable release, verify the generated `Casks/cusage.rb` on the default branch. Its architecture-specific hashes pin the published DMGs.

To retry a failed run, rerun the failed jobs or dispatch **Publish Cusage** with the existing tag. For a correction to shipped code, publish a new version. Prerelease tags use a suffix such as `-beta.1`. The stable updater uses GitHub’s latest stable release. The generated `.nupkg` can be installed from a release download or mirrored to your own Chocolatey source.

If hosted Apple Silicon capacity cancels the bundle job before a runner starts, launch **Recover Apple Silicon release** from `main`. Supply the tag, its successful **Build Cusage** run on `main`, and the tagged **Publish Cusage** run whose four other platform bundles passed. The recovery workflow checks their commit and artifact digests, repackages the tested native Apple Silicon executables on a hosted Intel Mac, then uses the standard signature verification, release publisher and Homebrew update.

## Signing and access

The release jobs use `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` from the repository’s Actions secrets. Only `publish` needs a write-capable workflow token. Pull requests run the ordinary build and tests without signing secrets. Keep release/tag permissions and workflow edits restricted to trusted maintainers.

Keep a recoverable, encrypted offline backup of the signing key and its password. On a fork, generate a new updater key with the Tauri signer, configure your own secrets and update both `crates/desktop/updater.pub` and the matching key in `tauri.conf.json`. Update the hard-coded release origin and the feed URL to your own repository as well. For an existing installation to trust a replacement key, ship the new public key in a transitional release signed by the old key. If the old key is lost, distribute a fresh installer and communicate that manual installation is required.

Updater signatures are independent of macOS Developer ID signing/notarization and Windows Authenticode. The first-party release configuration currently signs updates and leaves OS publisher certificates unconfigured. [Tauri updater documentation](https://v2.tauri.app/plugin/updater/)
