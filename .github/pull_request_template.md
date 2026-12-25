## What changed

<!-- Describe the change in a few short sentences. -->

## How you tested it

<!-- List the commands that you ran and what you saw. -->

## What you did not test

<!-- Say what you could not check. -->

## Checklist

- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [ ] `cargo test` passes
- [ ] `python3 -I scripts/e2e.py "$PWD/target/release/zein"` passes
- [ ] The title uses Conventional Commits
- [ ] The change has no secrets and no personal data
