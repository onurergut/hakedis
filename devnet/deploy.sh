#!/usr/bin/env bash
# Doğrulayıcıyı (sahte ya da RECLAIM_WASM ile gerçek), Hakediş kontratını ve ödül kontrat
# kodlarını yerel zincire yükler.
# Kullanım: WASMD=/yol/wasmd [RECLAIM_WASM=/yol/reclaim.wasm] ./devnet/deploy.sh   (start.sh çalışırken)
set -euo pipefail

WASMD=${WASMD:-wasmd}
DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$DIR/.." && pwd)"
W="$WASMD --home ${WASMD_HOME:-$DIR/.wasmd}"
# CARGO_TARGET_DIR ayarlıysa derleme çıktıları oraya yazılır (ör. harici disk).
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
WASM_DIR="$TARGET_DIR/wasm32-unknown-unknown/release"
# Taahhüt depozitosu (spam önleme); boş bırakılırsa depozito istenmez.
DEPOSIT_AMOUNT=${DEPOSIT_AMOUNT:-1000000}
DEPOSIT_DENOM=${DEPOSIT_DENOM:-stake}
# Rust 1.82+ WASM'a bulk-memory ekler; wasmvm bunu kabul etmez, bu yüzden 1.81 kullanılır.
TOOLCHAIN=${TOOLCHAIN:-+1.81.0}
TX="--chain-id hakedis-local --from validator --keyring-backend test --gas auto --gas-adjustment 1.5 --fees 0stake -y -o json"

json() { python3 -I -c "import sys,json; d=json.load(sys.stdin); print($1)"; }

wait_tx() {
  for _ in $(seq 1 30); do
    if out=$($W query tx "$1" -o json 2>/dev/null); then echo "$out"; return; fi
    sleep 1
  done
  echo "tx $1 bulunamadı" >&2; exit 1
}

store() {
  local hash; hash=$($W tx wasm store "$1" $TX | json "d['txhash']")
  wait_tx "$hash" | json "[a['value'] for e in d['events'] if e['type']=='store_code' for a in e['attributes'] if a['key']=='code_id'][0]"
}

instantiate() {
  local hash; hash=$($W tx wasm instantiate "$1" "$2" --label "$3" --no-admin $TX | json "d['txhash']")
  wait_tx "$hash" | json "[a['value'] for e in d['events'] if e['type']=='instantiate' for a in e['attributes'] if a['key']=='_contract_address'][0]"
}

build() { RUSTFLAGS='-C link-arg=-s' cargo $TOOLCHAIN build --release --target wasm32-unknown-unknown --lib "$@" >/dev/null; }

# Ödül kontratı hakedis'i "library" özelliğiyle derler ve hakedis.wasm'ın üzerine yazar;
# bu yüzden ana kontrat en son, tek başına derlenir.
(cd "$ROOT" && build -p hakedis-token-reward && build -p hakedis)
# devnet kontratları ayrı hedef klasöründe derlenir: cdylib çıktılarının adı özetsizdir ve
# kök çalışma alanının hakedis derlemesiyle çakışır.
DEVNET_WASM="$TARGET_DIR/devnet/wasm32-unknown-unknown/release"
(cd "$DIR/mock-verifier" && CARGO_TARGET_DIR="$TARGET_DIR/devnet" build)
(cd "$DIR/cw20-base" && CARGO_TARGET_DIR="$TARGET_DIR/devnet" build)

if [ -n "${RECLAIM_WASM:-}" ]; then
  # Gerçek Reclaim doğrulayıcısı (github.com/reclaimprotocol/cosmwasm-sdk-onchain-integration).
  # cosmwasm-std 1.5 kullandığı için Rust 1.77.2 ile, "vanilla" özelliğiyle derlenmelidir: 1.78+
  # dlmalloc'u bu sürümün bellek bölgesi işleyişinde panik üretir. Kilitte bnum 0.8.1 gerekir.
  # Epoch 1'e Reclaim'in herkese açık attestor'ı eklenir.
  VERIFIER_CODE=$(store "$RECLAIM_WASM")
  OWNER=$($W keys show validator -a --keyring-backend test)
  VERIFIER=$(instantiate "$VERIFIER_CODE" "{\"owner\":\"$OWNER\"}" reclaim-verifier)
  EPOCH='{"add_epoch":{"witness":[{"address":"0x244897572368eadf65bfbc5aec98d8e5443a9072","host":"wss://attestor.reclaimprotocol.org:444/ws"}],"minimum_witness":"1"}}'
  wait_tx "$($W tx wasm execute "$VERIFIER" "$EPOCH" $TX | json "d['txhash']")" >/dev/null
else
  VERIFIER_CODE=$(store "$DEVNET_WASM/hakedis_mock_verifier.wasm")
  VERIFIER=$(instantiate "$VERIFIER_CODE" '{}' mock-verifier)
fi
HAKEDIS_CODE=$(store "$WASM_DIR/hakedis.wasm")
TREASURY=$($W keys show validator -a --keyring-backend test)
if [ -n "$DEPOSIT_AMOUNT" ]; then
  DEPOSIT="{\"amount\":\"$DEPOSIT_AMOUNT\",\"denom\":\"$DEPOSIT_DENOM\"}"
else
  DEPOSIT=null
fi
HAKEDIS=$(instantiate "$HAKEDIS_CODE" \
  "{\"verifier_address\":\"$VERIFIER\",\"commitment_delay_min_height\":1,\"commitment_delay_max_height\":100,\"commitment_deposit\":$DEPOSIT,\"treasury\":\"$TREASURY\"}" hakedis)
CW20_CODE=$(store "$DEVNET_WASM/devnet_cw20_base.wasm")
TOKEN_REWARD_CODE=$(store "$WASM_DIR/hakedis_token_reward.wasm")

echo "VERIFIER=$VERIFIER"
echo "HAKEDIS=$HAKEDIS"
echo
echo "# frontend/.env.local içine:"
cat <<ENV
NEXT_PUBLIC_RPC_URL=http://localhost:26657
NEXT_PUBLIC_REST_URL=http://localhost:1317
NEXT_PUBLIC_CHAIN_ID=hakedis-local
NEXT_PUBLIC_CHAIN_NAME=Hakedis Local
NEXT_PUBLIC_BECH32_PREFIX=wasm
NEXT_PUBLIC_FEE_DENOM=stake
NEXT_PUBLIC_GAS_PRICE=0.025
NEXT_PUBLIC_EXPLORER_URL=
NEXT_PUBLIC_CONTRACT_ADDRESS=$HAKEDIS
NEXT_PUBLIC_CW20_BASE_CODE_ID=$CW20_CODE
NEXT_PUBLIC_TOKEN_REWARD_CODE_ID=$TOKEN_REWARD_CODE
ENV
