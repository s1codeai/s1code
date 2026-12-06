import { View } from "nsh";
import { t } from "nsh/i18n";
import type { AgentView } from "../../../store/client";
import { Glyph, type GlyphKind } from "../../../ui/Glyph";
import { Txt } from "../../../ui/Txt";
import { statusGlyph, statusText } from "../common";

export function providerSummary(agent: AgentView, detail: boolean): string {
  const health = agent.health;
  if (!health) return statusText(agent);
  if (health.state === "disabled") return t("settings.provider.disabled");
  if (health.message === "shadowHomeInvalid") return t("settings.provider.shadowHomeInvalid");
  if (!health.installed) return t("settings.provider.notFound");
  if (health.message === "versionUnsupported") return t("settings.provider.versionUnsupported");
  const label = health.authType === "customEndpoint" ? t("settings.provider.customEndpoint")
    : (health.authType === "oauth-personal" && agent.kind === "agy") ? t("settings.provider.googleAccount")
    : health.authLabel || health.authType;
  if (health.authStatus === "unauthenticated") {
    return label ? t("settings.provider.unauthenticatedWith", { label }) : t("settings.provider.unauthenticated");
  }
  if (health.message === "signInUnchecked") return t("settings.provider.signInUnchecked");
  if (health.state === "warning") return t("settings.provider.warning");
  if (health.state === "error") return t("settings.provider.unavailable");
  if (health.authStatus === "authenticated") {
    const account = detail && health.email ? t("settings.provider.authenticatedAs", { email: health.email }) : t("settings.provider.authenticated");
    return label ? t("settings.provider.statusWithLabel", { account, label }) : account;
  }
  return t("settings.provider.available");
}

export function providerVersion(version: string): string {
  const agy = /^agy_acp_server_(\d{4})(\d{2})(\d{2})_\d+(?:_(\w+))?$/.exec(version);
  if (agy) return `${agy[1]}-${agy[2]}-${agy[3]}${agy[4] ? ` ${agy[4]}` : ""}`;
  return /^\d/.test(version) ? `v${version}` : version;
}

export function ProviderStatus(props: { agent: AgentView; detail?: boolean }) {
  const glyph = (): GlyphKind => {
    const health = props.agent.health;
    if (health?.message === "signInUnchecked") return "idle";
    if (health?.state === "warning") return "warning";
    if (health?.state === "error") return "destructive";
    return statusGlyph(props.agent);
  };
  return (
    <View class="min-w-0 flex-row items-center gap-1.5">
      <Glyph kind={glyph()} />
      <Txt size="small" tone="3" shrink lines={props.detail ? undefined : 2}>
        {providerSummary(props.agent, !!props.detail)}
      </Txt>
    </View>
  );
}
