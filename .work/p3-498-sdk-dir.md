# p3-498-sdk-dir

## Goal
#498: the Rust plugin SDK reports a directory opened as a file as notRegular on Windows.

## Status
- open_plain: a failed open of an existing non-file is NotRegular.

## Next step
- Windows roots test; review; land; close #498.

## Blockers/questions
- None.

## Last verification
- Linux fin-plugin-sdk 43 passed; clippy x86_64-pc-windows-gnu clean.
