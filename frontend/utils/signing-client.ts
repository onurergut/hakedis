import { SigningCosmWasmClient } from "@cosmjs/cosmwasm-stargate";
import { Decimal } from "@cosmjs/math";
import type { OfflineSigner } from "@cosmjs/proto-signing";
import { Comet38Client } from "@cosmjs/tendermint-rpc";

import { decodeSequence } from "@/utils/base-account";
import { chain_id, fee_denom, gas_price_amount } from "@/utils/consts";

const BASE_ACCOUNT = "/cosmos.auth.v1beta1.BaseAccount";

/**
 * Cosmos SDK 0.54+ assigns pseudorandom 64-bit account numbers. CosmJS 0.33 reads them as a JS
 * number and throws ("Number can only safely store up to 53 bits"), so they are read as a bigint
 * here. Signing is unaffected: it only passes the value to BigInt().
 *
 * The CometBFT 0.38 client is chosen explicitly: CosmJS falls back to the 0.34 protocol for
 * versions it does not know (e.g. 0.39) and then fails to decode transaction results.
 */
export class HakedisSigningClient extends SigningCosmWasmClient {
  static async forSigner(rpcUrl: string, signer: OfflineSigner): Promise<HakedisSigningClient> {
    return new HakedisSigningClient(await Comet38Client.connect(rpcUrl), signer, {
      gasPrice: { denom: fee_denom, amount: Decimal.fromUserInput(gas_price_amount, 3) },
    });
  }

  override async getSequence(address: string) {
    const account = await this.forceGetQueryClient()
      .auth.account(address)
      .catch((error) => {
        if (/NotFound|not found/i.test(String(error))) return null;
        throw error;
      });
    if (!account) {
      throw new Error(`Wallet ${address} has no funds on this chain yet`);
    }
    if (account.typeUrl !== BASE_ACCOUNT) return super.getSequence(address);

    const { accountNumber, sequence } = decodeSequence(account.value);
    // CosmJS 0.33 types the account number as number
    return { accountNumber: accountNumber as unknown as number, sequence };
  }
}

/** Signing client for the connected wallet (Keplr). */
export async function connectSigningClient(rpcUrl: string): Promise<HakedisSigningClient> {
  const signer = window.getOfflineSigner?.(chain_id);
  if (!signer) throw new Error("No signer available");
  return HakedisSigningClient.forSigner(rpcUrl, signer);
}
