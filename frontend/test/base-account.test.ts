import assert from "node:assert/strict";
import { test } from "node:test";

import authTypes from "cosmjs-types/cosmos/auth/v1beta1/auth.js";
import Long from "long";

import { decodeSequence } from "../utils/base-account.ts";

const encode = (accountNumber: string, sequence: number) =>
  authTypes.BaseAccount.encode(
    authTypes.BaseAccount.fromPartial({
      address: "wasm1test",
      accountNumber: Long.fromString(accountNumber, true),
      sequence: Long.fromNumber(sequence, true),
    }),
  ).finish();

test("reads 64-bit account numbers without losing precision", () => {
  for (const number of ["9433521034204004098", "18446744073709551615"]) {
    assert.deepEqual(decodeSequence(encode(number, 3)), {
      accountNumber: BigInt(number),
      sequence: 3,
    });
  }
});

test("reads small account numbers", () => {
  assert.deepEqual(decodeSequence(encode("0", 0)), { accountNumber: BigInt(0), sequence: 0 });
});
