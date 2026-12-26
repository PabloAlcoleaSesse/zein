# Contributing to Zein Editor

Thank you for your help. This file tells you how to build, test and send a change.

## Build and run

You need Rust 1.90 or newer, Go 1.26 or newer, and a C compiler. Keep cgo enabled.

```sh
cargo build --release
./target/release/zein path/to/file
```

## Test

Run these checks before you open a pull request:

1. `cargo clippy --workspace --all-targets -- -D warnings`
2. `cargo test`
3. `go test -C crates/tui ./...`
4. `cargo build --release`
5. `python3 -I scripts/e2e.py "$PWD/target/release/zein"`

Use the absolute path to the binary in step 5. Do not run `cargo` while the e2e script runs.
The script needs Python 3 and a Unix system.

## Format the code

- Run `cargo fmt -p <crate>` for `zein-core`, `zein-syntax`, `zein-lsp` and `zein-plugin`.
- Run `gofmt -w crates/tui/*.go` for the Bubble Tea interface.
- Do not run `cargo fmt` on `zein-tui`. It has long lines on purpose.

## Rules for a change

- Keep a change small and about one topic.
- Add or update a test for a bug fix or a new behavior. Write the test first and make sure that it fails.
- Use [Conventional Commits](https://www.conventionalcommits.org/) for commit messages and pull request titles. Example: `fix(core): keep CRLF on save`.
- Do not commit secrets, tokens, `.env` files or personal data.
- Do not change the license or the dependency list without a reason in the pull request.
- Write English text in simple words and short sentences. Use the active voice.

## Report a bug or ask for a feature

Open an issue and fill in the template. For a security problem, read `SECURITY.md`. Do not open a public issue.

## License

You agree that your work uses the same license as the project: MIT OR Apache-2.0.
