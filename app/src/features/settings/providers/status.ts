import { t } from "nsh/i18n";
import type { AgentStatus, AgentView } from "../../../store/types";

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

const statusTexts: Record<AgentStatus, () => string> = {
  ready: () => t("settings.status.ready"),
  unauthenticated: () => t("settings.status.signedOut"),
  notInstalled: () => t("settings.status.missing"),
  disabled: () => t("settings.status.disabled"),
  checking: () => t("settings.status.checking"),
};

function statusText(agent: AgentView): string {
  return statusTexts[agent.status]();
}

type StatusGlyph = "success" | "warning" | "destructive" | "idle" | "spin";

const statusGlyphs: Record<AgentStatus, StatusGlyph> = {
  ready: "success",
  unauthenticated: "warning",
  notInstalled: "destructive",
  checking: "spin",
  disabled: "idle",
};

export function statusGlyph(agent: AgentView): StatusGlyph {
  return statusGlyphs[agent.status];
}
