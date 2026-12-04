import type { Coin } from "@cosmjs/amino";

import { HakedisClient } from "@/ts/hakedis/Hakedis.client";

/**
 * Funds to send with a commit message: the deposit the contract requires (refunded when the
 * commitment is revealed), or none if the contract has no deposit configured.
 */
export async function commitmentFunds(client: HakedisClient): Promise<Coin[]> {
  const config = await client.config();
  return config.commitment_deposit ? [config.commitment_deposit] : [];
}
