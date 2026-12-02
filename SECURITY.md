# Reporting a security issue

Use [GitHub private vulnerability reporting](https://github.com/dorofiykolya/Cusage/security/advisories/new) for account mix-ups, credential exposure, update verification failures or other vulnerabilities. Describe the affected release, operating system and minimum steps to reproduce with synthetic data. A maintainer can ask for additional details in the private report.

For ordinary bugs and feature requests, use the [issue tracker](https://github.com/dorofiykolya/Cusage/issues/new/choose). The latest published release is the supported version. Installed packages, account folders, browser profiles, the SQLite database and updater signing keys can contain private material. Keep them off public issue threads.

Cusage delegates sign-in to official Claude clients. Its browser connector reads selected fields from authenticated settings pages in profiles the user pairs. The signed update feed uses a public verification key compiled into the client. Maintainers keep the corresponding private signing key outside the repository.

Imported Claude Chat text is stored in the local SQLite database as plaintext. Downloaded privacy exports and text files you save can contain personal or workplace conversations. Removing an entry from Cusage only removes the local library record. Manage exported files, backups and originals in Claude separately. Cusage does not upload transcripts. For a cloud conversation, you choose when to attach the saved text in Claude. For a coding session, the official Claude Code client uses the selected transcript when you continue. Use synthetic conversations when reporting a chat issue.
