# Contributing to SendHome Contracts

Thank you for contributing to SendHome!

## Local Setup

1. Install Rust (`rustup`) with the `wasm32v1-none` target:
   ```bash
   rustup target add wasm32v1-none
   ```
2. Install the Stellar CLI (`stellar` v28+):
   ```bash
   cargo install --locked stellar-cli
   ```
3. Run formatting, lints, and unit tests:
   ```bash
   make fmt && make lint && make test
   ```

## Claiming an Issue

1. Check `ISSUES.md` or the GitHub Issues tab for an unassigned issue.
2. Comment on the issue to ask for assignment before starting work.
3. Create a branch from `main` using `<type>/<short-description>` (e.g., `feat/partial-earmark-release`).

## Conventional Commits

We use [Conventional Commits](https://www.conventionalcommits.org/):
- `feat(vault): ...` — new contract capability
- `fix(vault): ...` — bug fix
- `test(vault): ...` — unit or scenario tests
- `docs: ...` — documentation updates
- `chore: ...` / `ci: ...` / `build: ...` — tooling and workflows

## Pull Request Checklist

- [ ] `make fmt` produces no diff
- [ ] `make lint` (`cargo clippy --all-targets -- -D warnings`) passes with 0 warnings
- [ ] `make test` passes all unit and scenario tests
- [ ] `make build` compiles the Soroban WASM cleanly
- [ ] PR description links the issue with `Closes #N`
