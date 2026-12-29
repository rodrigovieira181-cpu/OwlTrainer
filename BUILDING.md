# Building OwlTrainer

OwlTrainer is a Rust workspace (`core` + `loader`) that produces a single
`owltrainer.dll` for **Tequila's native version**. The classic version is
not a build target and is not guaranteed to work.

## Toolchain

- Rust stable with the `x86_64-pc-windows-gnu` target
  (`rustup target add x86_64-pc-windows-gnu`).
- A MinGW-w64 / llvm-mingw toolchain on `PATH` for linking (UCRT variant).
- On Windows, the MSVC target should also work; releases are cross-compiled
  with windows-gnu.

## Build

The core embeds the vehicle catalog, shipped data (locations, clothes,
scenarios) and preview photos, so two features and two paths are required:

```sh
# 1. Core
MK_VEHICLES=$PWD/resources/vehicles.names.txt \
MK_VEHICLE_CACHE=$PWD/resources/vehicles.cache.txt \
cargo build --release --target x86_64-pc-windows-gnu \
  -p mktrainervi-core --features local_vehicles,shipped

# 2. Loader with the core embedded
MK_CORE=$PWD/target/x86_64-pc-windows-gnu/release/mktrainervi_core.dll \
cargo build --release --target x86_64-pc-windows-gnu \
  -p mktrainervi --features embed
```

The loader produces `target/x86_64-pc-windows-gnu/release/mktrainervi.dll`;
releases ship it renamed to `owltrainer.dll`.

Notes:

- Without the `shipped` feature, Known Locations, the clothes catalogue and
  scenarios silently vanish. Always build with `local_vehicles,shipped`.
- Preview photos live in `core/assets/photos.bin` (built from the thumbnails
  in `assets/previews/` by `tools/owl04_assets.py`); ratings, radio library
  and weapon data are the `core/assets/*.txt` files beside it.
- `cargo check --release --target x86_64-pc-windows-gnu --all-targets`
  before packaging; `tools/release_check.py` validates a release zip.
