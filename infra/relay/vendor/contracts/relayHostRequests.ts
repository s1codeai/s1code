import * as Schema from "effect/Schema";

import { EnvironmentId, TrimmedNonEmptyString } from "./baseSchemas.ts";

export const RelayHostRequestStatus = Schema.Literals([
  "pending",
  "approved",
  "linked",
  "rejected",
  "cancelled",
  "expired",
]);
export type RelayHostRequestStatus = typeof RelayHostRequestStatus.Type;

export const RelayHostRequestId = TrimmedNonEmptyString.check(
  Schema.isPattern(/^hr_[A-Za-z0-9_-]{16,64}$/u),
);
export type RelayHostRequestId = typeof RelayHostRequestId.Type;

const ShortText = (max: number) => TrimmedNonEmptyString.check(Schema.isMaxLength(max));

export const RelayHostRequestReported = Schema.Struct({
  hostName: ShortText(128),
  platform: ShortText(32),
  arch: ShortText(32),
  version: ShortText(64),
});
export type RelayHostRequestReported = typeof RelayHostRequestReported.Type;

export const RelayHostRequestObserved = Schema.Struct({
  country: Schema.NullOr(Schema.String),
  city: Schema.NullOr(Schema.String),
  asOrganization: Schema.NullOr(Schema.String),
});
export type RelayHostRequestObserved = typeof RelayHostRequestObserved.Type;

export const RelayHostRequest = Schema.Struct({
  requestId: RelayHostRequestId,
  status: RelayHostRequestStatus,
  environmentId: EnvironmentId,
  environmentPublicKey: TrimmedNonEmptyString,
  hostKeyThumbprint: TrimmedNonEmptyString,
  managedTunnelsEnabled: Schema.Boolean,
  reported: RelayHostRequestReported,
  observed: Schema.NullOr(RelayHostRequestObserved),
  createdAt: TrimmedNonEmptyString,
  lastSeenAt: TrimmedNonEmptyString,
  expiresAt: TrimmedNonEmptyString,
  decidedAt: Schema.NullOr(TrimmedNonEmptyString),
});
export type RelayHostRequest = typeof RelayHostRequest.Type;

export const RelayListHostRequestsResponse = Schema.Struct({
  requests: Schema.Array(RelayHostRequest),
});
export type RelayListHostRequestsResponse = typeof RelayListHostRequestsResponse.Type;

export const RelayHostRequestParams = Schema.Struct({ requestId: RelayHostRequestId });

export const RelayApproveHostRequestPayload = Schema.Struct({
  hostKeyThumbprint: TrimmedNonEmptyString,
});
export type RelayApproveHostRequestPayload = typeof RelayApproveHostRequestPayload.Type;


const HostProofClaims = {
  iss: TrimmedNonEmptyString,
  aud: TrimmedNonEmptyString,
  sub: TrimmedNonEmptyString,
  jti: TrimmedNonEmptyString,
  iat: Schema.Int,
  exp: Schema.Int,
  environmentId: EnvironmentId,
  environmentPublicKey: TrimmedNonEmptyString,
} as const;

export const RelayHostRequestCreateProofPayload = Schema.Struct({
  ...HostProofClaims,
  action: Schema.Literal("create"),
  address: ShortText(320),
  managedTunnelsEnabled: Schema.Boolean,
  reported: RelayHostRequestReported,
});
export type RelayHostRequestCreateProofPayload = typeof RelayHostRequestCreateProofPayload.Type;

export const RelayHostRequestActionProofPayload = Schema.Struct({
  ...HostProofClaims,
  action: Schema.Literals(["poll", "cancel"]),
  requestId: RelayHostRequestId,
});
export type RelayHostRequestActionProofPayload = typeof RelayHostRequestActionProofPayload.Type;

export const RelayHostRequestProofRequest = Schema.Struct({ proof: TrimmedNonEmptyString });
export type RelayHostRequestProofRequest = typeof RelayHostRequestProofRequest.Type;

export const RelayHostRequestHostView = Schema.Struct({
  requestId: RelayHostRequestId,
  status: RelayHostRequestStatus,
  expiresAt: TrimmedNonEmptyString,
  challenge: Schema.NullOr(TrimmedNonEmptyString),
});
export type RelayHostRequestHostView = typeof RelayHostRequestHostView.Type;

export const RelayHostRequestInvalidReason = Schema.Literals([
  "invalid_proof",
  "invalid_address",
  "key_mismatch",
]);
export type RelayHostRequestInvalidReason = typeof RelayHostRequestInvalidReason.Type;

export class RelayHostRequestInvalidError extends Schema.TaggedError<RelayHostRequestInvalidError>()(
  "RelayHostRequestInvalidError",
  {
    code: Schema.Literal("host_request_invalid"),
    reason: RelayHostRequestInvalidReason,
    traceId: TrimmedNonEmptyString,
  },
  { httpApiStatus: 400 },
) {
  override get message(): string {
    return `Host request is invalid: ${this.reason}`;
  }
}

export class RelayHostRequestNotFoundError extends Schema.TaggedError<RelayHostRequestNotFoundError>()(
  "RelayHostRequestNotFoundError",
  {
    code: Schema.Literal("host_request_not_found"),
    traceId: TrimmedNonEmptyString,
  },
  { httpApiStatus: 404 },
) {
  override get message(): string {
    return "Host request not found";
  }
}

export class RelayHostRequestConflictError extends Schema.TaggedError<RelayHostRequestConflictError>()(
  "RelayHostRequestConflictError",
  {
    code: Schema.Literal("host_request_conflict"),
    status: RelayHostRequestStatus,
    traceId: TrimmedNonEmptyString,
  },
  { httpApiStatus: 409 },
) {
  override get message(): string {
    return `Host request is already ${this.status}`;
  }
}

export class RelayHostRequestRateLimitedError extends Schema.TaggedError<RelayHostRequestRateLimitedError>()(
  "RelayHostRequestRateLimitedError",
  {
    code: Schema.Literal("host_request_rate_limited"),
    traceId: TrimmedNonEmptyString,
  },
  { httpApiStatus: 429 },
) {
  override get message(): string {
    return "Too many pending host requests for this address";
  }
}
