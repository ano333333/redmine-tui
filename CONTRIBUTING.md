# Contributing to redmine-tui

This document is for contributors. For app usage, see [README.md](README.md) or [README.ja.md](README.ja.md). 日本語版は [CONTRIBUTING.ja.md](CONTRIBUTING.ja.md) です。

## Development environment

Requirements:

- Rust toolchain compatible with edition 2024
- Docker and Docker Compose v2 for local Redmine, container integration tests, and E2E tests
- Nix (optional)

Enter the provided development shell with:

```sh
nix develop
```

It provides Rust, Cargo, Clippy, `cargo-insta`, LLVM coverage tools, `cargo-mutants`, Trunk, and actionlint.

## Local Redmine

The Compose setup is for local development and testing only. Start Redmine with:

```sh
docker compose -f compose.redmine.yml up -d
```

Open <http://localhost:8080/>. The default local login is `admin / admin`.

To stop Redmine:

```sh
docker compose -f compose.redmine.yml down
```

To remove all local Redmine data, including the database and uploaded files:

```sh
docker compose -f compose.redmine.yml down -v
```

The Compose configuration accepts `REDMINE_IMAGE` (default `redmine:6.1`), `REDMINE_DB_IMAGE` (default `mysql:8.0`), `REDMINE_PORT` (default `8080`), and the `REDMINE_DB_*` and `REDMINE_SECRET_KEY_BASE` settings defined in `compose.redmine.yml`. For example:

```sh
REDMINE_PORT=18080 docker compose -f compose.redmine.yml up -d
```

Seed the local instance from `datas/`:

```sh
cargo xtask seed-redmine
```

Seeding resets the local test data before inserting fixtures. To inspect generated SQL without changing the database:

```sh
cargo xtask seed-redmine --dry-run
```

For a non-default Compose project name, pass `--project-name <name>`. The compatibility wrapper `scripts/seed-redmine-test-data.sh` is also available.

Fixture changes can affect `datas/`, `xtask/src/seed_redmine.rs`, `docker/redmine/fresh_test_data.sql`, and `tests/redmine_seeder_files_test.sh`; keep these in sync and run the seeder file check.

## Checks and tests

Run the standard suite:

```sh
cargo test
```

Run the same test rule check as CI.

```sh
cargo xtask check-test-rules
```

The check scans Rust files under `src/`, `xtask/src/`, and `crates/fixture-data/src/`. A string literal with a `datas` path component fails the check. Production code in the sample image loader and Redmine seeder can reference those paths. The check skips Redmine container tests, E2E tests, and dedicated checks marked with `#[ignore = "fixture consistency"]`.

The E2E scenario files directly under `tests/e2e/` are checked separately, excluding `tests/e2e/support/`. Using `testty` or low-level PTY calls, or calling an operation inside a loop, fails the check. Operations are the trait methods in `tests/e2e/support/operations.rs`. The rules themselves are in [tests/e2e/AGENTS.md](tests/e2e/AGENTS.md).

The assertion check applies to code marked with `#[test]`, `#[tokio::test]`, or `#[cfg(test)]` and files or directories named `tests`, `*_tests`, or `*test_support`. The check warns when the second argument to `assert_eq!` or `assert_ne!` is a lowercase variable or a field, index, or method access on that variable. Warnings do not fail CI. The check does not expand macros or trace data flow. Review test-only accessors and tests of type guarantees manually.

After changing design documents (`docs/architecture` and `docs/adrs/`), run the same check as CI.

```sh
cargo xtask check-docs
```

For Markdown and HTML files under `docs/` (excluding `docs/assets/`), the check confirms that each file has a counterpart with the same name, that headings appear in the same order with the same level and text, and that local link targets exist. HTML files must load `docs/assets/doc.css` and must not contain a `<style>` element. `href` and `src` of every element, including `<script>`, are checked. HTML is parsed as HTML5 with scripting disabled, so the contents of `<template>` are ignored and `<noscript>` is checked like other elements. A `<link>` with `disabled`, `alternate`, or a `type` other than `text/css`, or inside `<noscript>`, does not count as loading the stylesheet. HTML with a `<base>` element that has `href` fails, because links are checked relative to the file. Markdown is parsed as CommonMark: headings are compared by their rendered text, and reference-style link definitions are checked too. Raw HTML in Markdown fails, except comments. Local links that point outside the repository or start with `/` fail. External URLs and in-page anchors are not checked. Link paths are percent-decoded before they are checked, and a path that ends with `/` must be a directory. `media` on `<link>` is not considered. The writing rules for `docs/` are in [AGENTS.md](AGENTS.md).

Run the same layer dependency check as CI.

```sh
cargo xtask check-architecture
```

The check scans Rust files under `src/`. It fails on dependencies that break the layers in the "層と依存" section of [docs/architecture.md](docs/architecture.md), and on dependencies that `widget.rs`, `src/widgets/`, and `focus_state.rs` must not have ([src/components/AGENTS.md](src/components/AGENTS.md)), and reports each one with its file position and rule. The rules and exceptions are in `xtask/src/check_architecture.rs`. The check skips items, `impl` and trait members, fields, variants, match arms, statements, and expressions marked with `#[test]`, `#[tokio::test]`, or `#[cfg(test)]` or limited to the `container-tests` or `e2e-tests` features, and files declared with `#[cfg(test)]`. It still checks code behind other features.

Common layers must not use the client implementations (the HTTP client, the native file client, and the demo clients) and must use the traits in `clients` instead. A Widget is a type that implements `Widget`, `StatefulWidget`, `WidgetRef`, or `StatefulWidgetRef` anywhere under `src/`. In `focus_state.rs`, the check reports a struct literal or tuple constructor of a Widget, a call to its `default`, and a call to any of its associated functions that take no receiver and return `Self` or the type. Widget and FocusState files must not call a method or associated function named `dispatch`, whatever the receiver is. Widget files must not depend on `clients`, and must not use `std::io::stdin`, `stdout`, `stderr`, their handle types, or `print!`, `println!`, `eprint!`, `eprintln!`, and `dbg!`. The check counts the `crossterm` that `ratatui` re-exports and the `ratatui` functions that set up the terminal through crossterm as crossterm, the sockets under `std::os::*::net` as network, and `std::env::set_current_dir`, `set_var`, and `remove_var` as process. Reading environment variables is allowed. An exception allows only the exact paths it lists, so `stores/terminal_image.rs` can use the image types and the functions that decode and encode in memory, but not `image::open` or `Picker::from_query_stdio`.

The check does not resolve names. It expands `use` aliases (including `use crate as x`, `use std as x`, and `extern crate x as y`), nested groups, `super`, and `self` from the file position, but it does not follow re-exports to the original definition, so the rules list re-exported names such as `DefaultRedmineClient` separately. A glob does not tell which names it brings in. A path of two or more segments is also tried under each glob in the file, so `use crate::*;` followed by `components::App` is reported, but a single name brought in by a glob is checked only through the glob itself. In Widget and FocusState files, `Dispatcher` and `RequestSink` are matched by name wherever they come from. Widgets are matched by the last segment of the type name, so another type with the same name counts as a Widget. For a file placed with `#[path]`, it resolves `super` from the file position. Names imported with `use` are not scoped within a file. It reads raw identifiers such as `r#components` without the `r#`. A macro body made of expressions separated by `,` or `;`, such as `format!` and `vec!`, is checked like code outside the macro. In other macro bodies, it picks up `a::b` sequences without expanding the macro. In `#[serde(...)]`, it checks the paths written as strings in `with`, `serialize_with`, `deserialize_with`, `default`, `skip_serializing_if`, `getter`, `from`, `try_from`, `into`, and `remote`. It cannot see macros called without `use` or dependencies decided by type inference, such as `exists()` called on a `Path` value, `save()` called on an `image::DynamicImage` value, a client trait method called on a value whose type is not written in the Widget file, or a FocusState calling a function that returns a Widget. Review those manually.

Snapshot tests use `cargo-insta`:

```sh
cargo insta test
```

Review snapshot changes before accepting them. Run the fixture consistency check with:

```sh
bash tests/redmine_seeder_files_test.sh
```

The script runs the embedded demo and seed SQL checks marked with `#[ignore = "fixture consistency"]`. It checks the generated SQL without starting Docker.

### Redmine client integration tests

Real-Redmine client tests are in `src/clients/redmine/default_tests/container/`. They require Docker and run through `xtask`:

```sh
cargo xtask test-redmine-client
```

The task starts a temporary Redmine Compose project on a random host port, re-seeds before each test, runs the module serially, and removes the containers and volumes on completion. It supplies `REDMINE_TUI_TEST_BASE_URL` and `REDMINE_TUI_TEST_PROJECT_NAME`; running the feature tests directly with Cargo is intentionally rejected. `wiremock` tests cover responses that are difficult to produce with a real Redmine and run under normal `cargo test`.

### End-to-end tests

E2E scenarios live in `tests/e2e/` and require Docker:

```sh
cargo xtask test-e2e
```

The task starts Redmine, re-seeds for each scenario, and runs the native app in a PTY. Scenarios check both the terminal screen and Redmine API. Text editing uses a fake editor configured through `VISUAL`.

### Coverage

Generate a combined coverage report for unit tests and E2E scenarios. Docker is required:

```sh
cargo xtask coverage
```

The HTML report is written to `target/llvm-cov-target/llvm-cov/html`. Arguments are passed through to `cargo llvm-cov report` (for example, `cargo xtask coverage --summary-only`). Because the E2E app is terminated by a signal, coverage is collected in LLVM continuous mode.

### Mutation testing

`cargo-mutants` checks whether unit tests detect small changes to the code. A full run takes a long time, so narrow it to the files you changed:

```sh
cargo mutants -j 4 --file src/stores/issue_journals.rs
```

Results are written to `mutants.out/`. `missed.txt` lists mutants that no test caught.

To summarize a result and compare it with a previous run, use `cargo xtask mutants-report`. Mutants are matched by file and change, ignoring line numbers:

```sh
# First run: omit --previous.
cargo xtask mutants-report mutants.out
# Later runs: cargo-mutants moves the previous result to mutants.out.old.
cargo xtask mutants-report mutants.out --previous mutants.out.old
```

The `Mutation testing` workflow runs all mutants weekly and writes this report, compared with the previous run, to the job summary.

### Web build and demo

The Web build uses wasm32 and Trunk. To run the demo locally:

```sh
nix develop -c trunk serve --port 8081
```

The demo uses `DemoRedmineClient`, which embeds fixtures and keeps edits in memory; it does not use a real Redmine connection.

## Project structure

- `src/`: Rust application
- `tests/e2e/`: PTY-driven E2E scenarios
- `xtask/`: development commands, fixture seeding, and Pages builds
- `datas/`: local YAML fixtures
- `compose.redmine.yml`: local Redmine setup
- `docker/redmine/fresh_test_data.sql`: test database reset SQL
- `.github/workflows/`: CI and GitHub Pages workflows
- `docs/architecture.md` and `docs/adrs/`: architecture guidance and decision records

Read [docs/architecture.md](docs/architecture.md) and relevant ADRs before making architectural changes. Existing ADRs record past decisions; add a new ADR when documenting a new architectural decision rather than rewriting historical records.

## CI

`.github/workflows/ci.yml` runs unit/build checks, Redmine client integration tests, E2E tests, and the Web build in separate jobs. The unit job includes formatting, workspace build and tests, and fixture checks.
