.PHONY: build test fmt lint deploy-testnet bindings

CONTRACT_WASM := target/wasm32v1-none/release/sendhome_vault.wasm

build:
	stellar contract build

test:
	cargo test

fmt:
	cargo fmt --all

lint:
	cargo fmt --all -- --check
	cargo clippy --all-targets -- -D warnings

deploy-testnet:
	./scripts/deploy-testnet.sh

bindings: build
	mkdir -p ../sendhome-api/src/generated/contracts/vault ../sendhome-web/src/generated/contracts/vault
	stellar contract bindings typescript \
		--wasm $(CONTRACT_WASM) \
		--output-dir ../sendhome-api/src/generated/contracts/vault \
		--overwrite
	stellar contract bindings typescript \
		--wasm $(CONTRACT_WASM) \
		--output-dir ../sendhome-web/src/generated/contracts/vault \
		--overwrite
