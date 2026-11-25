# Vendored crates

## candle-core 0.11.1 (patched)

Copy of `candle-core` 0.11.1 from crates.io with a single fix in
`src/quantized/metal.rs` (`QMetalStorage::fwd`, marked `PALETTIER PATCH`).

The Metal quantized matmul (`mul_mm` path, more than one row) passed the offset of a
freshly built contiguous layout (always 0) to the kernel instead of the input's own
`start_offset`. Inputs coming out of `narrow` (as in the FLUX DiT, where
`attn.narrow(1, txt_len, …)` feeds `img_attn.proj`) were read from the wrong rows, so
FLUX produced noise on Apple Silicon while it worked on CPU.

Wired through `[patch.crates-io]` in the workspace `Cargo.toml`. Remove this folder and
the patch entry once an upstream candle release includes the fix.
