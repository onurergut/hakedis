#!/usr/bin/env bash
# Yerel tek düğümlü CosmWasm zinciri (wasmd) kurar ve başlatır.
# Kullanım: WASMD=/yol/wasmd ./devnet/start.sh
set -euo pipefail

WASMD=${WASMD:-wasmd}
DIR="$(cd "$(dirname "$0")" && pwd)"
HOME_DIR="${WASMD_HOME:-$DIR/.wasmd}"
CHAIN_ID=hakedis-local
W="$WASMD --home $HOME_DIR"

if [ ! -d "$HOME_DIR/config" ]; then
  $W init devnet --chain-id "$CHAIN_ID" >/dev/null 2>&1
  $W config set client chain-id "$CHAIN_ID" >/dev/null
  $W config set client keyring-backend test >/dev/null
  $W keys add validator --keyring-backend test >/dev/null 2>&1
  ADDR=$($W keys show validator -a --keyring-backend test)
  $W genesis add-genesis-account "$ADDR" 1000000000000stake
  $W genesis gentx validator 1000000000stake --chain-id "$CHAIN_ID" --keyring-backend test >/dev/null 2>&1
  $W genesis collect-gentxs >/dev/null 2>&1

  CFG="$HOME_DIR/config/config.toml"
  APP="$HOME_DIR/config/app.toml"
  # Hızlı bloklar, tarayıcıdan RPC erişimi (CORS) ve işlem indeksleme
  sed -i '' 's/^timeout_commit = .*/timeout_commit = "1s"/' "$CFG"
  sed -i '' 's/^cors_allowed_origins = .*/cors_allowed_origins = ["*"]/' "$CFG"
  sed -i '' 's/^indexer = .*/indexer = "kv"/' "$CFG"
  sed -i '' 's/^minimum-gas-prices = .*/minimum-gas-prices = "0stake"/' "$APP"
  # REST API'yi aç (ilk "enable = false" [api] bölümündedir)
  sed -i '' '/^\[api\]/,/^\[/ s/^enable = false/enable = true/' "$APP"
  sed -i '' 's/^enabled-unsafe-cors = false/enabled-unsafe-cors = true/' "$APP"
fi

exec $W start --log_level warn
