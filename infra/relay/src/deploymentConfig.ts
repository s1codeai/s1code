import type { ManagedEndpointCleanupMode } from "./Config.ts";
import type { RelayManagedEndpoint } from "../vendor/contracts/relay.ts";
import * as Schema from "effect/Schema";

export const RELAY_ZONE_NAME = "s1code.dev";

const DNS_LABEL_MAX_LENGTH = 63;
const MANAGED_ENDPOINT_HASH_LENGTH = 16;
const MANAGED_ENDPOINT_TUNNEL_PREFIX = "s1coderelay-managedendpoint";
export const PRODUCTION_STAGE = "prod";
export const MAINTENANCE_CRON = "0 * * * *";
export const MAINTENANCE_WINDOW_MS = 60 * 60 * 1_000;

export function maintenancePolicy(
  stage: string,
  requested: ManagedEndpointCleanupMode,
  requestedLegacy: ManagedEndpointCleanupMode,
) {
  const managedEndpointCleanupMode = stage === PRODUCTION_STAGE ? "dry-run" : requested;
  const legacyManagedEndpointCleanupMode = stage === PRODUCTION_STAGE ? "dry-run" : requestedLegacy;
  return {
    managedEndpointCleanupMode,
    legacyManagedEndpointCleanupMode,
    canRelease: managedEndpointCleanupMode === "enabled" || legacyManagedEndpointCleanupMode === "enabled",
  };
}

export const RELAY_WORKER_PLACEMENT = { region: "aws:ap-southeast-1" } as const;

export const RELAY_WORKER_OBSERVABILITY = {
  enabled: true,
  logs: { enabled: true, invocationLogs: false, headSamplingRate: 0.01 },
} as const;

export class RelayPublicDomainLabelTooLongError extends Schema.TaggedError<RelayPublicDomainLabelTooLongError>()(
  "RelayPublicDomainLabelTooLongError",
  {
    stage: Schema.String,
    label: Schema.String,
    maxLength: Schema.Number,
  },
) {
  override get message(): string {
    return `Relay stage '${this.stage}' produces custom domain label '${this.label}' (${this.label.length} characters), exceeding the DNS label limit of ${this.maxLength}.`;
  }
}

function normalizeZoneName(zoneName: string): string {
  return zoneName
    .trim()
    .toLowerCase()
    .replace(/^\.+|\.+$/g, "");
}

function isDnsName(name: string): boolean {
  return (
    name.length > 0 &&
    name.length <= 253 &&
    name
      .split(".")
      .every(
        (label) =>
          label.length > 0 &&
          label.length <= DNS_LABEL_MAX_LENGTH &&
          /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/u.test(label),
      )
  );
}

function stableSuffix(hash: string): string {
  return hash.toLowerCase().slice(0, MANAGED_ENDPOINT_HASH_LENGTH);
}

function appendDnsSafeSuffix(prefix: string, suffix: string): string {
  const truncatedPrefix = prefix
    .slice(0, DNS_LABEL_MAX_LENGTH - suffix.length - 1)
    .replace(/-+$/g, "");
  return `${truncatedPrefix}-${suffix}`;
}

function relayStageSlug(stage: string): string {
  return stage
    .toLowerCase()
    .replaceAll(/[^a-z0-9-]/g, "-")
    .replaceAll(/-+/g, "-")
    .replace(/^-+|-+$/g, "");
}

export function relayResourceNameForStage(name: string, stage: string): string {
  return `${name}-${relayStageSlug(stage)}`;
}

export function relayPublicDomainForStage(stage: string, zoneName: string): string {
  const stageSlug = relayStageSlug(stage);
  const relayLabel = stage === PRODUCTION_STAGE ? "relay" : `relay-${stageSlug}`;
  if (relayLabel.length > DNS_LABEL_MAX_LENGTH) {
    throw new RelayPublicDomainLabelTooLongError({
      stage,
      label: relayLabel,
      maxLength: DNS_LABEL_MAX_LENGTH,
    });
  }
  return `${relayLabel}.${normalizeZoneName(zoneName)}`;
}

export function managedEndpointDigestInput(
  stage: string,
  userId: string,
  environmentId: string,
): string {
  return `${stage}:${userId}:${environmentId}`;
}

export function managedEndpointHostname(stage: string, baseDomain: string, hash: string): string {
  const label = appendDnsSafeSuffix(relayStageSlug(stage), stableSuffix(hash));
  return `${label}.${normalizeZoneName(baseDomain)}`;
}

export function isManagedEndpointHostname(hostname: string, baseDomain: string): boolean {
  const normalizedHostname = normalizeZoneName(hostname);
  const normalizedBaseDomain = normalizeZoneName(baseDomain);
  return (
    hostname === normalizedHostname &&
    isDnsName(normalizedHostname) &&
    isDnsName(normalizedBaseDomain) &&
    normalizedHostname.endsWith(`.${normalizedBaseDomain}`)
  );
}

export function managedEndpointForHostname(hostname: string): RelayManagedEndpoint {
  return {
    httpBaseUrl: `https://${hostname}/`,
    wsBaseUrl: `wss://${hostname}/ws`,
    providerKind: "cloudflare_tunnel",
  };
}

export function managedEndpointTunnelNamePrefix(stage: string): string {
  return `${MANAGED_ENDPOINT_TUNNEL_PREFIX}-${relayStageSlug(stage)}-`;
}

export function managedEndpointTunnelName(stage: string, hash: string): string {
  return `${managedEndpointTunnelNamePrefix(stage)}${stableSuffix(hash)}`;
}

export const MANAGED_ENDPOINT_KEY_PATTERN = new RegExp(
  `^[0-9a-f]{${MANAGED_ENDPOINT_HASH_LENGTH}}$`,
);

export function managedEndpointTunnelNameForKey(stage: string, endpointKey: string): string {
  return `${managedEndpointTunnelNamePrefix(stage)}${endpointKey}`;
}
