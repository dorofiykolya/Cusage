# Reporting a security issue

Use [GitHub private vulnerability reporting](https://github.com/dorofiykolya/Cusage/security/advisories/new) for account mix-ups, credential exposure, update verification failures or other vulnerabilities. Describe the affected release, operating system and minimum steps to reproduce with synthetic data. A maintainer can ask for additional details in the private report.

For ordinary bugs and feature requests, use the [issue tracker](https://github.com/dorofiykolya/Cusage/issues/new/choose). The latest published release is the supported version. Installed packages, account folders, browser profiles, the SQLite database and updater signing keys can contain private material. Keep them off public issue threads.

Cusage delegates sign-in to official Claude clients. Its browser connector reads selected fields from authenticated settings pages in profiles the user pairs. The signed update feed uses a public verification key compiled into the client. Maintainers keep the corresponding private signing key outside the repository.
