#!/usr/bin/env bash
set -euo pipefail

NETWORK="testnet"
RPC_URL="https://soroban-testnet.stellar.org"
NETWORK_PASSPHRASE="Test SDF Network ; September 2015"
IDENTITY_NAME="${SENDHOME_DEPLOYER_IDENTITY:-sendhome-deployer}"
WASM_PATH="target/wasm32v1-none/release/sendhome_vault.wasm"

echo "==> Ensuring Stellar CLI testnet identity '${IDENTITY_NAME}' exists and is funded..."
if ! stellar keys address "${IDENTITY_NAME}" >/dev/null 2>&1; then
  stellar keys generate "${IDENTITY_NAME}" --network "${NETWORK}" --fund
else
  stellar keys fund "${IDENTITY_NAME}" --network "${NETWORK}" || true
fi

DEPLOYER_ADDR="$(stellar keys address "${IDENTITY_NAME}")"
echo "    Deployer address: ${DEPLOYER_ADDR}"

echo "==> Building SendHomeVault Soroban contract..."
stellar contract build

echo "==> Deploying to Stellar ${NETWORK}..."
CONTRACT_ID="$(stellar contract deploy \
  --wasm "${WASM_PATH}" \
  --source-account "${IDENTITY_NAME}" \
  --network "${NETWORK}")"

echo "    Deployed Contract ID: ${CONTRACT_ID}"

mkdir -p deployments
DEPLOYED_AT="$(date -u +"%Y-%m-%dT%H:%M:%SZ")"
cat > deployments/testnet.json <<EOF
{
  "network": "${NETWORK}",
  "networkPassphrase": "${NETWORK_PASSPHRASE}",
  "rpcUrl": "${RPC_URL}",
  "deployer": "${DEPLOYER_ADDR}",
  "contracts": {
    "sendhome_vault": "${CONTRACT_ID}"
  },
  "deployedAt": "${DEPLOYED_AT}"
}
EOF

echo "==> Wrote deployments/testnet.json"
cat deployments/testnet.json
