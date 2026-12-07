import {
  MANAGED_ENDPOINT_KEY_PATTERN,
  managedEndpointTunnelNamePrefix,
} from "./deploymentConfig.ts";

const PREVIEW_STAGE_PATTERN = /^pr-[1-9][0-9]*$/u;

export function isPreviewStage(stage: string): boolean {
  return PREVIEW_STAGE_PATTERN.test(stage);
}

export function isPreviewTunnelName(name: string, stage: string): boolean {
  if (!isPreviewStage(stage)) return false;
  const prefix = managedEndpointTunnelNamePrefix(stage);
  return name.startsWith(prefix) && MANAGED_ENDPOINT_KEY_PATTERN.test(name.slice(prefix.length));
}

export function isPreviewTunnelRecordName(
  recordName: string,
  stage: string,
  tunnelZoneName: string,
): boolean {
  if (!isPreviewStage(stage)) return false;
  const name = recordName.toLowerCase();
  const suffix = `.${tunnelZoneName.trim().toLowerCase()}`;
  if (!name.endsWith(suffix)) return false;
  const label = name.slice(0, -suffix.length);
  const labelPrefix = `${stage}-`;
  return (
    label.startsWith(labelPrefix) &&
    MANAGED_ENDPOINT_KEY_PATTERN.test(label.slice(labelPrefix.length))
  );
}

export function tunnelCnameContent(tunnelId: string): string {
  return `${tunnelId}.cfargotunnel.com`;
}

export interface SweepTunnel {
  readonly id: string;
  readonly name?: string | null | undefined;
}

export interface SweepRecord {
  readonly id: string;
  readonly name: string;
  readonly content?: string | null | undefined;
}

export function previewSweepTargets(input: {
  readonly stage: string;
  readonly tunnelZoneName: string;
  readonly tunnels: ReadonlyArray<SweepTunnel>;
  readonly records: ReadonlyArray<SweepRecord>;
}): { readonly tunnels: ReadonlyArray<SweepTunnel>; readonly records: ReadonlyArray<SweepRecord> } {
  const tunnels = input.tunnels.filter(
    (tunnel) => tunnel.name != null && isPreviewTunnelName(tunnel.name, input.stage),
  );
  const tunnelContents = new Set(tunnels.map((tunnel) => tunnelCnameContent(tunnel.id)));
  const records = input.records.filter(
    (record) =>
      isPreviewTunnelRecordName(record.name, input.stage, input.tunnelZoneName) &&
      record.content != null &&
      tunnelContents.has(record.content),
  );
  return { tunnels, records };
}
