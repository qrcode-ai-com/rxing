# qrcode-ai-rxing

`qrcode-ai-rxing` is a fork of [rxing](https://github.com/rxing-core/rxing), the Rust port of
the ZXing barcode library. It exists so that crates published on crates.io can use changes
that rxing has on its `main` branch, or that are proposed upstream, before rxing publishes
them. crates.io does not accept git dependencies, so these changes are published here under
another package name.

The library keeps the name `rxing`. Code that depends on it still writes `use rxing::...`.

## Upstream base

- Repository: [rxing-core/rxing](https://github.com/rxing-core/rxing), branch `main`.
- Commit: [`4ea77b413629174d4d501f0eae3fa411ba7c53c3`](https://github.com/rxing-core/rxing/commit/4ea77b413629174d4d501f0eae3fa411ba7c53c3)
  (30 November 2026), version 0.10.0. The latest rxing on crates.io was 0.9.4 when this
  fork was made.
- This package started at the upstream version, 0.10.0. Version 0.10.1 adds changes 6 and 7
  below, version 0.10.2 adds changes 9 to 11, version 0.10.3 adds changes 12 and 13, version
  0.10.4 adds change 14, version 0.10.5 adds changes 15 and 16, version 0.10.6 makes change 14
  stricter, and nothing else. The `rust-version` is the upstream one, 1.95.

## Changes from the upstream base

Each change is merged as it was proposed upstream, without rebasing or squashing.

1. Strip the 2D linkage flag from GS1 DataBar values:
   [rxing-core/rxing#140](https://github.com/rxing-core/rxing/pull/140), commit
   `b7fcde57f23b700d0b5edb49843eb56ff26e0089`.
2. Return tied PDF417 barcode values in ascending order:
   [rxing-core/rxing#141](https://github.com/rxing-core/rxing/pull/141), commit
   `7e8fec5a3237855f74c6c09635470bbdde2703c9`.
3. Add a GS1 DataBar Limited reader, with the new format `BarcodeFormat::RSS_LIMITED`:
   [rxing-core/rxing#142](https://github.com/rxing-core/rxing/pull/142), commit
   `a0d3b5cfe9620b83b700ba799e8b8f3b9220c029`.
4. `wasm_support` without `chrono`: on `wasm32-unknown-unknown` the result timestamp is read
   through `js-sys` instead of chrono, as proposed in
   [rxing-core/rxing#143](https://github.com/rxing-core/rxing/issues/143), commit
   `e7ce66029be33b96c0855342f97148d49e11cb92`.
5. Packaging only: the package is named `qrcode-ai-rxing` with `[lib] name = "rxing"`, its
   repository and description point to this fork, the README starts with a pointer to this
   file, the CI workflow selects the package by its new name, and `rxing-cli` in
   `crates/cli` depends on the renamed package and is not published from this fork.
   Since 0.10.2 the package also leaves out the `.github` folder.
6. Faster Reed-Solomon decoding with the same decisions (since 0.10.1): the field product
   without a division, a Chien search limited to the block's own positions, and the
   Euclidean algorithm on reused buffers:
   [rxing-core/rxing#144](https://github.com/rxing-core/rxing/pull/144), commits
   `30029af47e4d86218a8a9049d7b8b5cf5876436f` and `39ee4560724d8c28054176ccefb99995dc96ce9b`.
7. Refuse a corrected Reed-Solomon block that is not a codeword (since 0.10.1). Beyond the
   correction capacity, a locator of degree 0 used to accept a block with no correction although
   its syndromes are not zero:
   [rxing-core/rxing#145](https://github.com/rxing-core/rxing/pull/145) (on top of #144),
   commits `6ffacedf4510f195f64d5814cafd7cc53c516e0e` and `da080d76cbcfaa907fbc38eb27db1dc67cd9d9b2`.
8. CI only: `.github/workflows/publish.yml` publishes the package to crates.io (see
   Publishing below). It changes no source file.
9. Compare a QR finder pattern with the patterns near it (since 0.10.2), not with all those
   found before it, in both QR readers. The patterns found and their order are the same. Not
   proposed upstream yet.
10. Read a Telepen symbol that has other bars on its left (since 0.10.2). The place of its last
    bar was taken for a length, so the count of its pixels went below zero: a panic where
    overflow is checked, and a wrong right edge elsewhere. Not proposed upstream yet.
11. Refuse what a reader cannot count (since 0.10.2), with an error in place of a panic: a pair of
    zero codewords or an ECI codeword of 0 in Data Matrix, a MaxiCode number cut by the end of the
    message, a MaxiCode bullseye in an image smaller than a symbol, an empty Code 39 with its check
    digit asked, an Aztec bit stream shorter than five bits. Not proposed upstream yet.
12. Look for a guard of an EAN or UPC symbol after the digit it follows (since 0.10.3). The search
    went on to the end of the row. A row that leaves a turned symbol by a corner could so take the
    guard of another symbol: the right number at a wrong place, or a wrong number made of two
    halves. The middle and the last guard now start where the digit before them ends, and are as
    wide as its modules say. Not proposed upstream yet.
13. Read a Data Matrix whose sides are bent, as on a bottle turned aside (since 0.10.3). When no
    straight grid is read, the modules are laid between four curves that follow the traced sides.
    They are decoded only when nine tenths of the border are as they should be. Not proposed
    upstream yet.
14. Read a guard of an EAN or a UPC-A at its place when its pattern is gone (since 0.10.4). Blur
    closes the space of the last guard before those of the digits, and a speck cuts a bar in two.
    Change 12 refused such rows, and upstream reads them only when bars further along look like a
    guard. The guard is now also the runs that end so many modules after the digit before it, with
    light after the last one. A middle guard closed by blur and the end of a UPC-E are refused
    without their pattern, as before. A last guard closed by blur also needs a space thinner than a
    module and light five modules wide (since 0.10.6): on a sharp print, any wide bar passed for
    one, and a row through a turned ITF could give a wrong EAN-13 or UPC-A. Not proposed upstream
    yet.
15. Read the half codeword of a Micro QR version M1 or M3 as the high half of its byte (since
    0.10.5). It was read as the low half, so an intact M1 of four or five digits spent its one
    correction on it, and was lost at its first wrong module. Not proposed upstream yet.
16. Read a corrected M1 only when the rest of it is that of an M1 (since 0.10.5): one to five
    digits then zeros, and its format, timing and finder patterns in place. Its two check
    codewords detect errors and correct none, and one random block in fifty passed as corrected:
    the corner of a blurred QR Code read as a few digits. Not proposed upstream yet.

Nothing else differs from the upstream base.

## Using it

```toml
[dependencies]
rxing = { package = "qrcode-ai-rxing", version = "0.10.6", default-features = false, features = [
  "decoders",
  "full_barcode_format_support",
] }
```

The features are the same as rxing's. Cargo settings that name a package, such as
`[profile.release.package.<name>]` or `[patch]`, use the package name, `qrcode-ai-rxing`.

## Publishing

A release is published by the `Publish` workflow, dispatched by hand on a
`qrcode-ai-rxing-*` branch. crates.io knows this repository, `publish.yml` and the
`release` environment as the package's Trusted Publisher: the run trades its OIDC token
for a short-lived crates.io token, and no token is stored on any machine. GitHub offers a
workflow for dispatch only from the default branch, so `main` carries the same
`publish.yml` on top of the upstream base, and nothing else.

Each release is tagged `qrcode-ai-rxing-v<version>` on the commit that the package's
`.cargo_vcs_info.json` names.

- 0.10.1 was published from `16588dd0bdece60ff7ff402fe074e22c3defa109` (run 49153964804).
  Its library sources are byte for byte those of `759ff98d35af67d8c4f87874e3edd0f99bda94fe`,
  the commit that was qualified (450 files compared). The package also carries the
  `.github/workflows` files, left out from the next version, and the `Cargo.lock` that
  `cargo package` writes.

## Lifecycle

This fork follows rxing's releases. When rxing publishes a release, it is merged here if
that release still lacks one of the changes above. Once a published rxing release contains
all of them, this crate will be retired, and its dependents should move back to `rxing`.

Bugs in rxing itself belong in the [upstream repository](https://github.com/rxing-core/rxing).

## License

Apache-2.0, as upstream. Copyright remains with the ZXing authors, the zxing-cpp
contributors and the rxing contributors.
