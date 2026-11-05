export const contract_address =
  process.env.NEXT_PUBLIC_CONTRACT_ADDRESS ??
  "neutron1x7977j9cz76g275e5ahx0t69yjagdfrptj28mf38xxn5nmky82mqah882h";

export const rpc_url = process.env.NEXT_PUBLIC_RPC_URL ?? "https://rpc.pion.rs-testnet.polypore.xyz";

export const backend_url = process.env.NEXT_PUBLIC_BACKEND_URL ?? "http://localhost:8080";

// Chain settings. Defaults point to Neutron testnet; set the NEXT_PUBLIC_* variables to use another
// CosmWasm chain (e.g. the local devnet in devnet/).
export const chain_id = process.env.NEXT_PUBLIC_CHAIN_ID ?? "pion-1";
export const chain_name = process.env.NEXT_PUBLIC_CHAIN_NAME ?? "Neutron Testnet";
export const rest_url = process.env.NEXT_PUBLIC_REST_URL ?? "https://rest-falcron.pion-1.ntrn.tech";
export const bech32_prefix = process.env.NEXT_PUBLIC_BECH32_PREFIX ?? "neutron";
export const fee_denom = process.env.NEXT_PUBLIC_FEE_DENOM ?? "untrn";
export const gas_price_amount = process.env.NEXT_PUBLIC_GAS_PRICE ?? "0.025";

// Code ids of the contracts instantiated from the UI.
export const cw20_base_code_id = Number(process.env.NEXT_PUBLIC_CW20_BASE_CODE_ID ?? 10880);
export const token_reward_code_id = Number(process.env.NEXT_PUBLIC_TOKEN_REWARD_CODE_ID ?? 10961);

// Block explorer base url. When empty (local devnet), links point to the REST API instead.
export const explorer_url =
  process.env.NEXT_PUBLIC_EXPLORER_URL ?? "https://neutron.celat.one/pion-1";

export const txUrl = (hash: string) =>
  explorer_url ? `${explorer_url}/txs/${hash}` : `${rest_url}/cosmos/tx/v1beta1/txs/${hash}`;

export const contractUrl = (address: string) =>
  explorer_url
    ? `${explorer_url}/contracts/${address}`
    : `${rest_url}/cosmwasm/wasm/v1/contract/${address}`;
