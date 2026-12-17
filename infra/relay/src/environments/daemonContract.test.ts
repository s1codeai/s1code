import { readFileSync } from "node:fs";
import { describe, expect, it } from "@effect/vitest";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import { AuthEnvironmentScope } from "../../vendor/contracts/auth.ts";
import * as Signature from "effect/crypto/Signature";
import * as SecureRandom from "effect/crypto/SecureRandom";
import * as TestClock from "effect/testing/TestClock";
import {
  RelayEnvironmentLinkProofPayload,
  RelayCloudEnvironmentHealthProofPayload,
  RelayEnvironmentHealthResponseProofPayload,
  RelayCloudMintCredentialProofPayload,
  RelayEnvironmentMintResponseProofPayload,
} from "../../vendor/contracts/relay.ts";
import {
  RELAY_LINK_PROOF_TYP,
  RELAY_HEALTH_REQUEST_TYP,
  RELAY_HEALTH_RESPONSE_TYP,
  RELAY_MINT_REQUEST_TYP,
  RELAY_MINT_RESPONSE_TYP,
  verifyRelayJwt,
} from "../../vendor/shared/relayJwt.ts";

const fixture = JSON.parse(
  readFileSync(new URL("../../fixtures/connect-v1.json", import.meta.url), "utf8"),
) as {
  environmentId: string;
  environmentPublicKey: string;
  relayIssuer: string;
  cloudMintPublicKey: string;
  challenge: string;
  linkProof: string;
  exchange: { form: { subject_token: string }; tokenType: string; expiresIn: number; scope: string };
  revoke: { ticketStatus: number; code: string };
  health: {
    issuedAt: number;
    request: string;
    response: { proof: string; descriptor: unknown; checkedAt: string };
  };
  mint: {
    issuedAt: number;
    request: string;
    response: { proof: string; credential: string; expiresAt: string };
  };
};

describe("daemon Connect wire contract", () => {
  it.effect("accepts the host SPKI, signed registration and nonce-bound callback replies", () =>
    Effect.gen(function* () {
      yield* TestClock.setTime(fixture.health.issuedAt * 1000);
      const host = {
        publicKey: fixture.environmentPublicKey,
        issuer: `s1-env:${fixture.environmentId}`,
        audience: fixture.relayIssuer,
      };
      const broker = { publicKey: fixture.cloudMintPublicKey, issuer: host.audience, audience: host.issuer };
      const link = yield* verifyRelayJwt(RelayEnvironmentLinkProofPayload, {
        ...host,
        typ: RELAY_LINK_PROOF_TYP,
        token: fixture.linkProof,
      });
      expect(link.challenge).toBe(fixture.challenge);
      expect(link.environmentPublicKey).toBe(host.publicKey);
      expect(link.descriptor.environmentId).toBe(fixture.environmentId);
      expect(link.scopes).toEqual(["managed_tunnels"]);
      const check = yield* verifyRelayJwt(RelayCloudEnvironmentHealthProofPayload, {
        ...broker,
        typ: RELAY_HEALTH_REQUEST_TYP,
        token: fixture.health.request,
      });
      const health = yield* verifyRelayJwt(RelayEnvironmentHealthResponseProofPayload, {
        ...host,
        typ: RELAY_HEALTH_RESPONSE_TYP,
        token: fixture.health.response.proof,
      });
      expect(health.requestNonce).toBe(check.nonce);
      expect(health.descriptor).toEqual(fixture.health.response.descriptor);
      expect(health.checkedAt).toBe(fixture.health.response.checkedAt);
      yield* TestClock.setTime(fixture.mint.issuedAt * 1000);
      const mint = yield* verifyRelayJwt(RelayCloudMintCredentialProofPayload, {
        ...broker,
        typ: RELAY_MINT_REQUEST_TYP,
        token: fixture.mint.request,
      });
      const issued = yield* verifyRelayJwt(RelayEnvironmentMintResponseProofPayload, {
        ...host,
        typ: RELAY_MINT_RESPONSE_TYP,
        token: fixture.mint.response.proof,
      });
      expect(issued.requestNonce).toBe(mint.nonce);
      expect(issued.clientProofKeyThumbprint).toBe(mint.cnf.jkt);
      expect(issued.credential).toBe(fixture.mint.response.credential);
      expect(fixture.exchange.form.subject_token).toBe(issued.credential);
      expect(fixture.exchange.tokenType).toBe("DPoP");
      const grants = fixture.exchange.scope.split(" ");
      expect(grants.every(Schema.is(AuthEnvironmentScope))).toBe(true);
      expect(grants).toContain("preview:read");
      expect(grants).toContain("preview:operate");
      expect(fixture.revoke).toEqual({ ticketStatus: 401, code: "invalid_credential" });
      expect(issued.exp).toBe(Math.floor(Date.parse(fixture.mint.response.expiresAt) / 1000));
    }).pipe(Effect.provide(Signature.layerWebCrypto), Effect.provide(SecureRandom.layerWebCrypto)),
  );
});
