import { View } from "nsh";
import { t } from "nsh/i18n";
import type { AgentView } from "../../../store/client";
import { Glyph, type GlyphKind } from "../../../ui/Glyph";
import { Txt } from "../../../ui/Txt";
import { statusGlyph, statusText } from "../common";

export function providerChecking(agent: AgentView): boolean {
  return agent.enabled && (agent.status === "checking" || agent.probePending);
}

export function providerPlan(agent: AgentView): string {
  const health = agent.health;
  if (health?.authType === "customEndpoint") return t("settings.provider.customEndpoint");
  if (health?.authType === "oauth-personal" && agent.kind === "agy") return t("settings.provider.googleAccount");
  return health?.authLabel || agent.limits?.plan || health?.authType || "";
}

export function accountIdentity(agent: AgentView): string {
  return [agent.health?.email, providerPlan(agent)].filter(Boolean).join(" · ");
}

export function providerSummary(agent: AgentView, detail: boolean): string {
  const health = agent.health;
  if (providerChecking(agent)) return t("settings.provider.checkingInstall");
  if (!health) return statusText(agent);
  if (health.state === "disabled") return t("settings.provider.disabled");
  if (health.message === "shadowHomeInvalid") return t("settings.provider.shadowHomeInvalid");
  if (!health.installed) return t("settings.provider.notFound");
  if (health.message === "versionUnsupported") return t("settings.provider.versionUnsupported");
  const label = providerPlan(agent);
  if (health.authStatus === "unauthenticated") {
    return label ? t("settings.provider.unauthenticatedWith", { label }) : t("settings.provider.unauthenticated");
  }
  if (health.message === "signInUnchecked") return detail ? t("settings.provider.signInUnchecked") : label || t("settings.provider.signInUnchecked");
  if (health.state === "warning") return t("settings.provider.warning");
  if (health.state === "error") return t("settings.provider.unavailable");
  if (health.authStatus === "authenticated") {
    if (!detail && accountIdentity(agent)) return accountIdentity(agent);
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
    if (providerChecking(props.agent)) return "spin";
    if (health?.message === "signInUnchecked") return "idle";
    if (health?.state === "warning") return "warning";
    if (health?.state === "error") return "destructive";
    return statusGlyph(props.agent);
  };
  return (
    <View class="min-w-0 flex-row items-center gap-1.5">
      <Glyph kind={glyph()} />
      <Txt size="small" tone="3" shrink lines={props.detail ? undefined : 1}>
        {providerSummary(props.agent, !!props.detail)}
      </Txt>
    </View>
  );
}
