import {
  bech32_prefix,
  chain_id,
  chain_name,
  fee_denom,
  gas_price_amount,
  rest_url,
  rpc_url,
} from "@/utils/consts";

const gasPrice = Number(gas_price_amount);

const currency = {
  coinDenom: fee_denom.replace(/^u/, "").toUpperCase(),
  coinMinimalDenom: fee_denom,
  coinDecimals: 6,
};

/** Chain description suggested to Keplr when connecting the wallet. */
export const chainInfo = {
  chainId: chain_id,
  chainName: chain_name,
  rpc: rpc_url,
  rest: rest_url,
  bip44: {
    coinType: 118,
  },
  bech32Config: {
    bech32PrefixAccAddr: bech32_prefix,
    bech32PrefixAccPub: bech32_prefix + "pub",
    bech32PrefixValAddr: bech32_prefix + "valoper",
    bech32PrefixValPub: bech32_prefix + "valoperpub",
    bech32PrefixConsAddr: bech32_prefix + "valcons",
    bech32PrefixConsPub: bech32_prefix + "valconspub",
  },
  currencies: [currency],
  feeCurrencies: [
    {
      ...currency,
      gasPriceStep: {
        low: gasPrice,
        average: gasPrice,
        high: gasPrice * 2,
      },
    },
  ],
  stakeCurrency: currency,
};
