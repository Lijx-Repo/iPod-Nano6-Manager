# NOTICE

## Base repository and fork

- Base repository: <https://github.com/tinaut1986/ipodkit>
- Base revision: `df0bb04ea62678fc3800a1926acd712700461e03`
- Fork maintainer: `Lijx-Repo`
- Fork license: MIT + NO CLAUDE License (MITNC-1.0), SPDX `LicenseRef-MITNC-1.0`
- Fork license source: <https://github.com/the-shop/mitnc/blob/v1.0/LICENSE>

This repository is a modified fork. The original `ipodkit` CLI, database parser,
writer, SQLite integration and upstream documentation remain under their original
MIT license. The upstream MIT terms and copyright notice are preserved verbatim in
`LICENSES/MIT-upstream.txt` and continue to apply to the upstream code and
documentation.

Fork-specific changes are licensed under the MIT + NO CLAUDE License (MITNC-1.0)
to the extent of the fork maintainer's rights. They include the corrected HashAB
integration, empty-library templates, structural repair after clearing the
library, the `ipodkit-list` command, the native Windows GUI and PowerShell build
scripts, portable MSVC compilation of the bundled HashAB C sources, native
Windows Rust/MSVC release builds, Windows USBSTOR/AppleIPod driver selection,
the traditional desktop menus with integrated help and about windows, and the
portable release packaging scripts.

## HashAB implementation

- Repository: <https://github.com/dstaley/hashab>
- Imported revision: `f80d46432204c6238cad7d8ca3b3dd52ea66836b`
- License: The Unlicense
- Location: `third_party/hashab`

The vendored implementation is used to compute and verify HashAB signatures for
sixth- and seventh-generation iPod nano devices. It is validated by the upstream
project against 100 public vectors and the original `libhashab32.so`.

## AI-assisted development attribution

- Coding agent: Codex
- Model: Deepseek v4.1 flash 1214

This attribution records the agent and model used to implement and validate the
fork-specific changes at the maintainer's request. It does not alter the license
of any third-party component.

## Data exclusion

No real iPod music database, track, artwork image, serial-number file or device
backup is included in this repository. The small numeric templates under
`assets/` contain only format header fields required to initialize an emptied
nano 6G library.
