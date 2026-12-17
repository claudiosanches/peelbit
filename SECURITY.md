# Security Policy

## Reporting a vulnerability

Please report security issues privately through GitHub's security advisory form for this repository:

https://github.com/claudiosanches/peelbit/security/advisories/new

Do not open a public issue for an unpatched vulnerability. Include a description of the problem, how to reproduce it, and any affected versions.

## Security model

peelbit is a local command-line tool that renders user-supplied configs and optionally communicates with a local label printer. Two boundaries are explicitly enforced:

- **Lua config sandbox:** Lua configs run in an embedded Lua 5.4 VM (`mlua`) with `os`, `io`, `package`, `debug`, `dofile`, `loadfile` and `load` removed. Execution is capped at 64 MB of memory and 10 seconds of wall-clock time. A Lua config can only inspect the `data` table passed via `--data` and return a label table; it cannot read arbitrary files, run commands, or access the network.
- **Icon set downloads:** Material Symbols and Phosphor Icons are downloaded once on demand from the npm registry (`registry.npmjs.org`) over HTTPS and verified against pinned SHA-512 checksums in `crates/peelbit-render/src/npm.rs` before any file is extracted into the cache directory (`~/.cache/peelbit`).

### Out of scope

- **TOML/CLI file paths:** Paths passed on the command line (`--out`, `--data`, `PEELBIT_CONFIG`) or referenced in a config (`image`, `icon` `.svg`, `text.font`, `icons.pixel_file`) are read or written with the user's normal filesystem permissions.
- **Local printer transports:** Bluetooth (RFCOMM / BlueZ BLE) and serial port communication relies on the operating system's pairing and device permissions.
