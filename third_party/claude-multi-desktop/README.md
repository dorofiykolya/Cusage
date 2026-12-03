# claude-multi-desktop

Cusage incorporates the macOS launcher, icon and diagnostic shell routines from [jackson-cmd/claude-multi-desktop 0.1.3](https://github.com/jackson-cmd/claude-multi-desktop/tree/9e0d41915bf616caeb60208ee8725140deee10d8). The upstream contributors’ [MIT license](LICENSE) applies to this code. The script and notice are embedded in the application and CLI.

Cusage maintains its own integration. The Rust interface validates input, restricts profile locations, serializes mutations, and handles live session discovery and moving launchers to Trash. Generated launchers start the installed Claude executable with an explicit Desktop profile and the shared ordinary Code directory. The helper is an internal implementation detail of `cusage desktop`.
