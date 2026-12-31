import { sha256 } from "@noble/hashes/sha2";
import * as Base64 from "effect/encoding/Base64";
import * as Base64Url from "effect/encoding/Base64Url";
import * as Result from "effect/Result";


const encoder = new TextEncoder();
const hash = (value: string | Uint8Array) =>
  sha256(typeof value === "string" ? encoder.encode(value) : value);

export function hostKeyThumbprint(publicKeyPem: string): string | null {
  const body = publicKeyPem
    .replace(/\\n/gu, "\n")
    .replace(/-----(BEGIN|END) PUBLIC KEY-----/gu, "")
    .replace(/\s+/gu, "");
  if (body.length === 0) return null;
  const der = Base64.decode(body);
  return Result.isSuccess(der) ? Base64Url.encode(hash(der.success)) : null;
}

export function hostRequestAddressDigest(address: string): string {
  return Base64Url.encode(hash(`s1-host-request-address-v1:${address.trim().toLowerCase()}`));
}
