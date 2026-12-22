import { BaseAccount } from "cosmjs-types/cosmos/auth/v1beta1/auth.js";

/**
 * Reads the account number and sequence of an encoded BaseAccount without losing precision.
 * Cosmos SDK 0.54+ assigns pseudorandom 64-bit account numbers, which do not fit a JS number.
 */
export function decodeSequence(value: Uint8Array): { accountNumber: bigint; sequence: number } {
  const account = BaseAccount.decode(value);
  return {
    accountNumber: BigInt(account.accountNumber.toString()),
    sequence: Number(account.sequence.toString()),
  };
}
