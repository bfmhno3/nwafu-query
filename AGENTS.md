# AGENTS.md

## Project overview

`nwq` is a Rust tool that searches notices (通知公告) of Northwest A&F University (NWAFU): the school portal, administrative departments and all colleges, with far stronger search than the sites' own. Data is hybrid: GitHub Actions crawls daily and publishes a prebuilt SQLite index; `nwq sync` downloads it; `nwq crawl` remains for maintainers and offline use. Users are students; the binary is `nwq`. Status: pre-alpha. Check the roadmap in `docs/design.md` before assuming a feature exists.

## Repository layout

- `crates/nwq-core` — domain model (Source, Notice, Attachment) and query language. Pure, no I/O.
- `crates/nwq-store` — SQLite index: schema, migrations, upserts, query compilation to SQL.
- `crates/nwq-crawl` — source catalog, HTTP fetching, list/detail parsing, incremental crawling.
- `crates/nwq` — clap CLI, output formatting, sync.
- Dependency direction: `nwq → nwq-crawl → nwq-store → nwq-core`. Never add an edge against it.
- `crates/nwq-crawl/sources.toml` is the source catalog.
- `docs/design.md` must be updated in the same change that alters architecture, data model, query language or CLI.

## Dev environment

- `nix develop` provides the toolchain (from `rust-toolchain.toml`), just, cog, cargo-edit, sqlite. Flakes only see git-tracked files: `git add` new files before `nix develop`.
- `.envrc` (`use flake`) enables direnv; `direnv allow` loads the devShell automatically.
- Without Nix: rustup + just + cocogitto + cargo-edit.
- Run `just setup` once (installs the commit-msg hook). `just` lists recipes; prefer a recipe over raw cargo.

## Build and test commands

- `just check` (= CI) must pass before every commit.
- `just fmt | lint | test | build | install`; `just run <args>` runs the CLI.
- One crate: `cargo test -p nwq-store`. One test: `cargo test -p nwq-core <path::to::test>`.
- `Cargo.lock` is committed and CI uses `--locked`: dependency changes include the lockfile.

## Code style

- Edition 2024, stable, rustfmt defaults; `unsafe` is forbidden.
- Crates inherit `[workspace.package]` and `[workspace.lints]`.
- Third-party deps go in `[workspace.dependencies]` and are referenced with `dep.workspace = true`.
- Libraries use `thiserror`; only `nwq` uses `anyhow`.
- No `unwrap`/`expect` outside tests except documented invariants.
- `nwq-core` has no I/O.
- Language: code, comments and commits in English; CLI help (clap doc comments), messages, README and design doc in Simplified Chinese.

## Testing instructions

- Unit tests beside code; integration tests in `crates/<crate>/tests/`.
- Parsers are tested against saved HTML in `crates/nwq-crawl/tests/fixtures/<source-id>/`. Adding or changing a source or preset requires fixtures and a test.
- Tests never hit the network. Live checks are manual: `just run crawl --src <id> --max-pages 1`.
- Store tests use `Connection::open_in_memory`.
- Query-language changes need parser tests (string → AST) and store tests (query → matching IDs).

## Crawling etiquette

- User-Agent: `nwq/<version> (+https://github.com/bfmhno3/nwafu-query)`.
- One request per host at a time, ≥500 ms apart.
- Retry only on timeout/5xx, with backoff.
- Never fetch login-protected systems or bypass access control.
- During development crawl one source with `--max-pages`.

## Security considerations

- Fetched HTML is untrusted: never execute it, shell out with it, or render it as HTML.
- SQL only with bound parameters, including FTS5 `MATCH` strings; never `format!` user input into SQL.
- `sync` verifies SHA-256 before atomically replacing the index.
- No secrets in the repo; CI uses only `GITHUB_TOKEN`.

## Commit messages

- Conventional Commits 1.0.0, enforced by `cog verify` (hook) and `cog check` (CI).
- Format `<type>(<scope>): <summary>`: imperative, lowercase, no period, ≤72 chars.
- Types: feat fix perf refactor docs test build ci chore style revert. Scope optional; allowed list is `scopes` in `cog.toml`.
- Breaking change = `!` + `BREAKING CHANGE:` footer. This covers CLI flag/output changes and index schema changes.
- One logical change per commit.
- Examples: `feat(crawl): add span-date list preset`, `fix(store): escape double quotes in fts5 match terms`, `feat(cli)!: rename --src to --source`.

## Versioning and releases

- SemVer; single version in `[workspace.package].version`; tags `vX.Y.Z`.
- Never edit versions or `CHANGELOG.md` by hand.
- `just release` (`cog bump --auto`) runs `just check`, sets the version, updates lockfile and changelog, commits `chore(version): …` and tags. Pushing is manual: `git push --follow-tags`. Pushing the `vX.Y.Z` tag runs `.github/workflows/release.yml`, which publishes the binaries.
- On 0.x `cog bump --auto` never reaches 1.0.0 (breaking → minor); 1.0.0 is a deliberate `cog bump --major`.
- Index `SCHEMA_VERSION` (nwq-store, `PRAGMA user_version`) is separate: any schema change increments it, adds a migration and is a breaking commit.

## Pull requests

- Title in Conventional Commits form (it becomes the squash commit).
- `just check` green.
- Update `docs/design.md`/README when behavior changes.
