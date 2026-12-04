#!/usr/bin/env bash
# Yerel ağda bir adrese (ör. Keplr cüzdanı) test token'ı gönderir.
# Kullanım: WASMD=/yol/wasmd ./devnet/fund.sh wasm1... [miktar]
set -euo pipefail

WASMD=${WASMD:-wasmd}
DIR="$(cd "$(dirname "$0")" && pwd)"
W="$WASMD --home ${WASMD_HOME:-$DIR/.wasmd}"
AMOUNT=${2:-1000000000stake}

$W tx bank send validator "$1" "$AMOUNT" --chain-id hakedis-local --keyring-backend test \
  --fees 0stake -y -o json >/dev/null
sleep 2
$W query bank balances "$1" -o json
