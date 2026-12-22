# Development

peelbit is a single Rust binary. It needs Rust 1.89 or newer. Lua 5.4 is compiled in, so there is nothing else to install.

## Tasks

`make help` lists them:

| Target | |
| --- | --- |
| `make build`, `make build-release` | Build in debug or release mode |
| `make test` | Run the tests |
| `make lint` | Check formatting and run Clippy with warnings as errors |
| `make ci` | `lint` and `test`, as before a commit |
| `make fmt` | Format the code |
| `make audit` | Check dependencies for security advisories, with `cargo audit` |
| `make deny` | Check advisories, licenses, bans and sources, with `cargo deny` |
| `make run CONFIG=file` | Render a config |
| `make examples` | Render every example into `out/NAME` |
| `make demo` | Render every example and update the images in `demo/` |
| `make install`, `make uninstall` | Install the binary, man page and completions into `PREFIX`, `~/.local` by default |
| `make install-cargo`, `make uninstall-cargo` | Install with `cargo install` into `~/.cargo/bin` |
| `make install-skill` | Install the AI skill into `SKILL_DIR`, `~/.claude/skills/labels` by default |
| `make release`, `make release VERSION=x.y.z` | Release the version in `Cargo.toml` or a new one. See [CI and releases](#ci-and-releases). |
| `make publish-check`, `make publish` | Check or publish the crates on crates.io, by hand. See [CI and releases](#ci-and-releases). |
| `make clean` | Remove build output and `out/` |

## How a run works

1. [config.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/src/config.rs) reads TOML, or runs the Lua script, into the schema, then checks every block.
2. The label preset is resolved into a size and resolution, and [layout.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/src/layout.rs) splits the label into cells.
3. Icons are loaded and the font is opened, once for the run.
4. [block.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/src/block.rs) draws each distinct item into its cell size, walking the block tree: rows and columns, borders, tables, and the leaves from [text.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/src/text.rs), [icons.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/src/icons.rs), [codes.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/src/codes.rs) and [image.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/src/image.rs).
5. [main.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit/src/main.rs) fills the labels with items, `layout.rs` centers each in its cell and draws the cut marks, and [output.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/src/output.rs) writes the PNGs and the preview.
6. With `--print`, each label is turned to the print head and sent by [protocol.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-niimbot/src/protocol.rs) over [link.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-niimbot/src/link.rs).

Everything is drawn into a [Bitmap](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-protocol/src/bitmap.rs): one byte per printer dot, 0 for blank and 255 for ink, so layout works in whole dots from the start.

The Cargo workspace splits into four crates under `crates/`:

| Crate | File | |
| --- | --- | --- |
| `peelbit-protocol` | `lib.rs`, `bitmap.rs` | Shared `PrinterDriver` and `Link` traits, `Bitmap`, `Paper`, `Feed`, `to_head` |
| `peelbit-render` | `config.rs` | Config schema, validation, Lua, presets |
| `peelbit-render` | `layout.rs` | Cell grid, placing items in cells, cut marks |
| `peelbit-render` | `block.rs` | Block tree layout: rows, columns, borders, reverse video, tables, lines |
| `peelbit-render` | `text.rs` | Pixel and outline fonts, accent composition |
| `peelbit-render` | `pixel.rs` | Text grid parsing for pixel icons and fonts |
| `peelbit-render` | `icons.rs`, `svg.rs` | Icon sources, SVG rendering, suggestions for unknown icon names |
| `peelbit-render` | `npm.rs` | Pinned npm packages for icon sets: download, SHA-512 check, cache, tarball reading |
| `peelbit-render` | `image.rs` | PNG loading, resampling, dithering |
| `peelbit-render` | `codes.rs` | QR codes, Data Matrix codes, barcodes |
| `peelbit-render` | `output.rs` | Label PNGs and the preview |
| `peelbit-niimbot` | `protocol.rs` | Niimbot protocol and print job |
| `peelbit-niimbot` | `ble.rs` | Bluetooth Low Energy (GATT) link and BlueZ discovery on Linux |
| `peelbit-niimbot` | `link.rs` | Bluetooth RFCOMM and BLE on Linux, serial ports on Unix and Windows |
| `peelbit-niimbot` | `scan.rs` | Bluetooth discovery for `--scan` on Linux |
| `peelbit` | `main.rs` | Command line, the run, summary and JSON, output file names |
| `peelbit` | `user.rs` | User config file (`config.toml`), named printers, defaults and custom presets |
| `peelbit` | `select.rs` | The label lists of `--labels` |

The built-in presets, pixel icons and pixel font are in [crates/peelbit-render/assets](https://github.com/claudiosanches/peelbit/tree/main/crates/peelbit-render/assets) and compiled into the binary.

## Conventions

- Every function, struct, enum and field has a doc comment, with `# Arguments` and `# Errors` sections where they apply. Clippy's `missing_docs_in_private_items` lint enforces it.
- Code comments explain what the code does not show. They do not repeat it.
- Errors use `anyhow` with context that names the file and the block, so a message says where the problem is.
- A config field that does not apply to a block is an error, never ignored. New fields need a rule in `Block::validate`.
- Commits follow Conventional Commits: `feat:`, `fix:`, `docs:`, `chore:`, `refactor:`, `test:`.
- Pages in `docs/` link to each other by relative path, and to anything outside `docs/` by its GitHub URL, so the links also work when the pages are built as a website.
- `README.md` links only by full URL, with pictures from `raw.githubusercontent.com`, because crates.io shows it as the `peelbit` crate's page and resolves relative links inside `crates/peelbit/`.

## Checking a change

Tests cover the layout rules, the encoders and the protocol framing. [examples.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit/tests/examples.rs) renders every example and fails if any differs, dot for dot, from its image in `demo/`. [skill.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit/tests/skill.rs) renders every config in the AI skill and fails on an error or a warning, or a preset the skill does not name. Some things need a look as well:

- **Rendering.** When the examples test fails, run `make demo`, then look at the images git reports as changed. Commit them with the change if the new output is right.
- **Codes.** A code can render and still not scan. Decode the label PNGs with a reader such as [zxing-cpp](https://github.com/zxing-cpp/zxing-cpp). The PNGs are transparent, so put them on white first, and enlarge them so each module is several pixels:

  ```python
  import sys
  import zxingcpp
  from PIL import Image

  for path in sys.argv[1:]:
      img = Image.open(path).convert("RGBA")
      flat = Image.alpha_composite(Image.new("RGBA", img.size, "white"), img).convert("L")
      flat = flat.resize((flat.width * 4, flat.height * 4), Image.NEAREST)
      for r in zxingcpp.read_barcodes(flat):
          print(path, r.format.name, r.text)
  ```

  Run it with `pip install zxing-cpp pillow`, as `python decode.py out/label-*.png`.

## CI and releases

[ci.yml](https://github.com/claudiosanches/peelbit/blob/main/.github/workflows/ci.yml) runs `make lint`, the tests on Linux, macOS and Windows, and a check with Rust 1.89, the oldest supported, on every push to `main` and every pull request.

Every change a user would notice gets a line under `## [Unreleased]` in [CHANGELOG.md](https://github.com/claudiosanches/peelbit/blob/main/CHANGELOG.md), in the [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) groups: Added, Changed, Deprecated, Removed, Fixed and Security.

To release, run `make release` for the version in `Cargo.toml`, or `make release VERSION=0.2.0` for a new one. It needs a clean tree and entries under Unreleased. It moves them under the version and today's date, points the links at the bottom of the changelog at the new tag, sets the version in `Cargo.toml` and `Cargo.lock`, commits, and tags `v0.2.0`. Then push the commit and the tag:

```
git push origin HEAD v0.2.0
```

The tag runs [release.yml](https://github.com/claudiosanches/peelbit/blob/main/.github/workflows/release.yml). It stops unless the tag matches the version in `Cargo.toml` and the changelog has entries for it. It builds peelbit for Linux on x86_64 and ARM64, macOS on Apple silicon and Intel, and Windows on x86_64, and publishes a GitHub release with the version's changelog entries as its notes. Each archive holds the binary, the man page, completion scripts and the changelog.

Publishing to crates.io is done by hand, after the release is tagged. Log in once with `cargo login` and a token from [crates.io](https://crates.io/settings/tokens), then, on the release commit:

```
make publish-check
make publish
```

`make publish-check` packages and builds the four crates as crates.io would, without uploading. `make publish` stops unless `HEAD` is tagged with the version in `Cargo.toml`, then uploads `peelbit-protocol`, `peelbit-niimbot`, `peelbit-render` and `peelbit`, in that order, since each needs the ones before it. A version cannot be replaced once published, only yanked.

## Adding things

- **Anything a user would notice:** add a line under Unreleased in [CHANGELOG.md](https://github.com/claudiosanches/peelbit/blob/main/CHANGELOG.md).
- **A preset:** add a table to [presets.toml](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/assets/presets.toml), with the printer's `feed` and head width, and a row to the presets tables in [config.md](config.md#label) and [skill.md](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit/assets/skill.md).
- **A pixel icon:** add a grid to [pixel-icons.toml](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/assets/pixel-icons.toml). Name it after the Material Symbols icon it stands for, so switching `icons.source` keeps configs working. Keep it at 9 pixels or less, which a test checks.
- **A pixel font glyph:** see [Pixel icons and fonts](pixel-art.md#fonts).
- **A newer icon package:** change the version in `PACKAGES` in `npm.rs`, and its `sha512` to the hex of the `dist.integrity` that `https://registry.npmjs.org/NAME/VERSION` lists. Render the examples to check nothing moved.
- **A barcode type:** add it to `Symbology` in `config.rs`, with its name and the data it accepts, then to `encode` in `codes.rs`. Check it decodes, and add it to the table in [config.md](config.md#barcodes).
- **A block field:** add it to `Spec`, give it a rule in `Block::validate`, use it in `block.rs`, and document it in the block fields tables of [config.md](config.md#block-fields) and [skill.md](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit/assets/skill.md).
- **A printer:** the protocol is documented by the [NiimBlue project](https://printers.niim.blue/interfacing/proto/). Models differ in their print sequence and image packets, which live in `Printer::job` and `send_row`.

## The Niimbot protocol

Every packet is `55 55`, a command byte, a length byte, the data, a checksum, and `aa aa`. The checksum is the XOR of the command, the length and every data byte. Each request gets a reply with its own command byte, listed below. A reply to a setting carries `01` for success.

Before a job, peelbit reads the model with `40 08` and looks it up in `MODELS`, which gives the sequence, density range, resolution and which way labels feed. It then reads the roll's RFID tag with `1a 01`, answered by `1b`: an 8 byte id, the barcode and serial number as strings with a length byte first, the total and used label counts as 2-byte numbers, and the label type. A single byte means no tag. The D110 sequence:

| Step | Request | Data | Reply |
| --- | --- | --- | --- |
| Density | `21` | density | `31` |
| Label type | `23` | the roll, from `paper`: `01` gaps, `05` transparent, and [others](https://printers.niim.blue/other/label-types/) | `33` |
| Start the job | `01` | `01` | `02` |
| Per page: clear | `20` | `01` | `30` |
| Start the page | `03` | `01` | `04` |
| Page size | `13` | rows, then columns, each 2 bytes big-endian | `14` |
| Quantity | `15` | `00 01` | `16` |
| Each row | `84` blank, `85` bitmap | row number, 3 count bytes, repeat, bits | none |
| End the page | `e3` | `01` | `e4` |
| Status, until the page is done | `a3` | `01` | `b3` |
| End the job, until it answers `01` | `f3` | `01` | `f4` |

The B1 sequence differs in three steps. The job start carries the page count and five more bytes: `00 02 00 00 00 00 00` for two pages. There is no clear or quantity step, and the page size has the copies as a third 2-byte number. Status is polled once, after the last page, until it reports every page done.

The D110M_V4 sequence (protocol version 4+, negotiated via `c1`/`c2` and `a5`/`b5`) sends label type before density, a 9-byte job start with page count, color and clarity/speed mode, a one-way status packet and 13-byte page size per page (with no page-start packet), status polling once at the end, and a trailing one-way heartbeat (`dc 01`) after job end.

Rows run across the head, first dot in the high bit of the first byte, with 1 for ink, padded to a whole byte. `40` with a key reads printer information: `08` model, `09` firmware, `0a` battery, `0b` serial, `0c` hardware.
