import { locale } from "nsh";
import {
  checkForPackage,
  checkForUpdate,
  downloadPackage,
  downloadUpdate,
  installAndRestart,
  restartToPackage,
  runningPackage,
  shellInfo,
  type UpdateProgress,
} from "nsh/updater";
import {
  Client,
  type AppUpdateOffer,
  type AppUpdateOp,
  type UpdateChannel,
  type UpdateFailureKind,
  type UpdateRunView,
} from "s1-native";
import { json, readStored, writeStored, writeStoredInBackground } from "../lib/persisted";
import { logProblem } from "../lib/problems";

const REPOSITORY = "s1codeai/s1code";
const UPGRADE_MARKER_KEY = "app-upgrade-target";
const DESKTOP_NOT_APPLIED_KEY = "desktop-update-not-applied";
const UPGRADE_NOTICE_AGE = 10 * 60_000;
type Upgrade = { desktop?: boolean; version: string; build?: number; at?: number; failed: boolean; failures: string[]; notes?: string };
export type AppUpgrade = { version: string; verified: boolean; failed: boolean; failures: string[]; notes?: string };
export type UpgradeHooks = { upgraded: (upgrade: AppUpgrade) => void; failures: (run: UpdateRunView) => string[] };
const upgradeMarker = json<Upgrade>((value) => {
  if (!value || typeof value !== "object" || !("version" in value) || typeof value.version !== "string") return undefined;
  const build = "build" in value ? value.build : undefined;
  if (build !== undefined && typeof build !== "number") return undefined;
  const at = "at" in value ? value.at : undefined;
  if (at !== undefined && typeof at !== "number") return undefined;
  const failures = "failures" in value ? value.failures : [];
  if (!Array.isArray(failures) || !failures.every((line): line is string => typeof line === "string")) return undefined;
  const notes = "notes" in value ? value.notes : undefined;
  if (notes !== undefined && typeof notes !== "string") return undefined;
  const partial = "partial" in value && value.partial === true;
  const desktop = "desktop" in value && value.desktop === true;
  return { desktop, version: value.version, build, at, failed: partial || failures.length > 0, failures, notes };
});
let hooks: UpgradeHooks | null = null;
const FIXTURE_KEY = "app-updater-fixture";

type FixtureOffer = {
  version: string;
  kind?: "app" | "package";
  build?: number;
  notes?: string;
  notesByLocale?: Record<string, string>;
  url?: string;
  canInstall?: boolean;
  shell?: boolean;
};

type UpdaterFixture = {
  canSwitchChannel?: boolean;
  stable?: FixtureOffer | null;
  nightly?: FixtureOffer | null;
  checkFailure?: Partial<Record<UpdateChannel, UpdateFailureKind>>;
  downloadFailure?: UpdateFailureKind;
  installFailure?: UpdateFailureKind;
  downloadPercent?: number;
  holdDownload?: boolean;
};

let activeFixture: UpdaterFixture | null = null;
let installed = false;
const desktopDownloads = new Map<number, AbortController>();

function parseFixture(raw: string | null): UpdaterFixture | null {
  if (!raw) return null;
  try {
    const parsed: unknown = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? (parsed as UpdaterFixture) : null;
  } catch {
    return null;
  }
}

type UpdateStage = "check" | "download" | "install";

const stageFailures: Record<UpdateStage, UpdateFailureKind> = {
  check: "checkFailed",
  download: "downloadFailed",
  install: "installFailed",
};

function classifyError(error: unknown, stage: UpdateStage): UpdateFailureKind {
  const message = error instanceof Error ? error.message : String(error ?? "");
  const lower = message.toLowerCase();
  if (lower.includes("signature") || lower.includes("not signed") || lower.includes("not trusted")) {
    return "signatureInvalid";
  }
  if (lower.includes("sha-256") || lower.includes("checksum") || lower.includes("bytes, the manifest says")) {
    return "checksumMismatch";
  }
  if (lower.includes("not newer") || lower.includes("older than")) {
    return "notNewer";
  }
  if (lower.includes("404") || lower.includes("not found")) {
    return "releaseNotFound";
  }
  if (lower.includes("timed out") || lower.includes("timeout")) {
    return "timeout";
  }
  return stageFailures[stage];
}

function manifestUrlForVersion(version: string): string {
  const normalized = version.startsWith("v") ? version : `v${version}`;
  return `https://github.com/${REPOSITORY}/releases/download/${normalized}/latest.json`;
}

async function latestNightlyFromAtom(): Promise<string | undefined> {
  const response = await fetch(`https://github.com/${REPOSITORY}/releases.atom`);
  if (!response.ok) throw new Error(String(response.status));
  const xml = await response.text();
  const match = xml.match(/\/releases\/tag\/v((?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)-nightly\.[0-9]{8}\.(?:0|[1-9][0-9]*))/);
  return match?.[1];
}

function resolveFixtureOffer(fixture: UpdaterFixture, channel: UpdateChannel): AppUpdateOffer | undefined {
  const offer = channel === "nightly" ? fixture.nightly : fixture.stable;
  if (!offer) return undefined;
  const tag = locale() || "en";
  const localized = offer.notesByLocale?.[tag] ?? offer.notesByLocale?.[tag.split("-")[0] ?? ""];
  return {
    version: offer.version,
    kind: offer.kind ?? "app",
    build: offer.build,
    notes: localized ?? offer.notes,
    url: offer.url ?? "",
    canInstall: offer.canInstall ?? true,
    shell: offer.shell ?? false,
  };
}

async function runCheck(op: AppUpdateOp) {
  if (activeFixture) {
    const failure = activeFixture.checkFailure?.[op.channel];
    Client.reportAppUpdate(op.id, failure ? undefined : resolveFixtureOffer(activeFixture, op.channel), failure);
    return;
  }
  try {
    let url: string | undefined;
    if (op.desktop && op.releaseVersion) {
      url = manifestUrlForVersion(op.releaseVersion);
    } else if (op.channel === "nightly") {
      const target = op.releaseVersion ?? (await latestNightlyFromAtom());
      if (!target || !Client.newerThanApp(target)) {
        Client.reportAppUpdate(op.id, undefined, undefined);
        return;
      }
      url = manifestUrlForVersion(target);
    }
    const options = { url, locale: locale() || "en" };
    const found = await checkForUpdate(options);
    if (found) {
      Client.reportAppUpdate(op.id, {
        version: found.version, kind: "app", notes: found.notes ?? undefined,
        url: found.url, canInstall: found.canInstall, shell: found.shell,
      }, undefined);
      return;
    }
    const pkg = op.desktop ? null : await checkForPackage(options);
    Client.reportAppUpdate(op.id, pkg ? {
      version: pkg.version, build: pkg.build, kind: "package", notes: pkg.notes ?? undefined,
      url: "", canInstall: true, shell: false,
    } : undefined, undefined);
  } catch (error) {
    Client.reportAppUpdate(op.id, undefined, classifyError(error, "check"));
  }
}

async function recheckTarget(op: AppUpdateOp): Promise<UpdateFailureKind | undefined> {
  const version = op.releaseVersion;
  if (!version) return "invalidReply";
  const options = {
    url: op.desktop || op.channel === "nightly" ? manifestUrlForVersion(version) : undefined,
    locale: locale() || "en",
  };
  const found = op.kind === "package" ? await checkForPackage(options) : await checkForUpdate(options);
  return found?.version === version ? undefined : "releaseNotFound";
}

async function runDownload(op: AppUpdateOp) {
  if (activeFixture) {
    if (activeFixture.downloadPercent != null) {
      Client.reportAppProgress(op.id, activeFixture.downloadPercent);
    }
    if (activeFixture.holdDownload) return;
    if (activeFixture.downloadFailure) {
      Client.finishAppUpdateOp(op.id, false, activeFixture.downloadFailure);
    } else {
      Client.reportAppProgress(op.id, 100);
      Client.finishAppUpdateOp(op.id, true, undefined);
    }
    return;
  }
  const onProgress = (progress: UpdateProgress) => {
    const percent = progress.total ? Math.min(100, Math.round((progress.received / progress.total) * 100)) : undefined;
    Client.reportAppProgress(op.id, percent);
  };
  const controller = op.desktop ? new AbortController() : undefined;
  if (controller) desktopDownloads.set(op.id, controller);
  try {
    const mismatch = await recheckTarget(op).catch((error: unknown) => classifyError(error, "check"));
    if (controller?.signal.aborted) return;
    if (mismatch) {
      Client.finishAppUpdateOp(op.id, false, mismatch);
      return;
    }
    if (op.kind === "package") {
      await downloadPackage(onProgress);
    } else {
      await downloadUpdate(onProgress, controller ? { signal: controller.signal } : undefined);
    }
    Client.reportAppProgress(op.id, 100);
    Client.finishAppUpdateOp(op.id, true, undefined);
  } catch (error) {
    Client.finishAppUpdateOp(op.id, false, classifyError(error, "download"));
  } finally {
    if (controller) desktopDownloads.delete(op.id);
  }
}

async function runInstall(op: AppUpdateOp) {
  if (activeFixture) {
    if (activeFixture.installFailure) {
      Client.finishAppUpdateOp(op.id, false, activeFixture.installFailure);
    } else {
      Client.finishAppUpdateOp(op.id, true, undefined);
    }
    return;
  }
  const view = Client.updates();
  const build = op.kind === "package" ? view.appBuild : undefined;
  if (!op.releaseVersion || (op.kind === "package" && build == null)) {
    Client.finishAppUpdateOp(op.id, false, "invalidReply");
    return;
  }
  try {
    const failures = !op.desktop && view.run && hooks ? hooks.failures(view.run) : [];
    await writeStored(UPGRADE_MARKER_KEY, upgradeMarker.format({
      desktop: op.desktop, version: op.releaseVersion, build: build ?? undefined, at: Date.now(),
      failed: (!op.desktop && (view.run?.failed ?? false)) || failures.length > 0, failures,
      notes: view.appNotes ?? undefined,
    }));
    if (op.kind === "package") {
      await restartToPackage();
    } else {
      await installAndRestart();
    }
    Client.finishAppUpdateOp(op.id, true, undefined);
  } catch (error) {
    writeStoredInBackground(UPGRADE_MARKER_KEY, "");
    Client.finishAppUpdateOp(op.id, false, classifyError(error, "install"));
  }
}

function handleOp(op: AppUpdateOp) {
  switch (op.op) {
    case "check":
      void runCheck(op);
      break;
    case "download":
      void runDownload(op);
      break;
    case "install":
      void runInstall(op);
      break;
    case "cancelDownload":
      desktopDownloads.get(op.id)?.abort();
      break;
  }
}

export async function initAppUpdater(savedChannel: UpdateChannel | null, upgradeHooks: UpgradeHooks) {
  if (installed) return;
  installed = true;
  hooks = upgradeHooks;
  const [marker, fixtureRaw, blocked] = await Promise.all([
    readStored(UPGRADE_MARKER_KEY), readStored(FIXTURE_KEY), readStored(DESKTOP_NOT_APPLIED_KEY),
  ]);
  let desktopNotApplied = blocked || undefined;
  let upgradedTo: string | null = null;
  if (marker?.trim()) {
    const upgrade: Upgrade | undefined = marker.startsWith("{")
      ? upgradeMarker.parse(marker)
      : { version: marker.trim(), failed: false, failures: [] };
    const pkg = runningPackage();
    const verified = upgrade?.build == null
      ? upgrade?.version === Client.appVersion()
      : pkg?.build === upgrade.build && pkg.version === upgrade.version;
    const fresh = !upgrade?.at || Date.now() - upgrade.at <= UPGRADE_NOTICE_AGE;
    if (upgrade && verified && upgrade.build == null) {
      if (fresh) upgradedTo = upgrade.version;
      if (desktopNotApplied && !Client.newerThanApp(desktopNotApplied)) {
        desktopNotApplied = undefined;
      }
    } else if (fresh && upgrade?.desktop) {
      desktopNotApplied = upgrade.version;
    }
    if (desktopNotApplied !== (blocked || undefined)) {
      await writeStored(DESKTOP_NOT_APPLIED_KEY, desktopNotApplied ?? "").catch((error: unknown) => {
        logProblem("Could not persist the remote desktop update outcome", error);
      });
    }
    writeStoredInBackground(UPGRADE_MARKER_KEY, "");
    if (fresh) {
      upgradeHooks.upgraded({
        version: upgrade?.version ?? "", verified, failed: upgrade?.failed ?? false, failures: upgrade?.failures ?? [], notes: upgrade?.notes,
      });
    }
  }
  activeFixture = parseFixture(fixtureRaw);
  const canSwitchChannel = activeFixture
    ? (activeFixture.canSwitchChannel ?? true)
    : shellInfo().version !== null;
  Client.installAppUpdater(canSwitchChannel, upgradedTo, desktopNotApplied ?? null, handleOp);
  if (canSwitchChannel) await Client.setUpdateChannel(savedChannel ?? Client.updates().channel);
}

export function displayAppVersion(): string {
  return runningPackage()?.version ?? Client.appVersion();
}

export function appBuildInfo(): { shellVersion: string; packageBuild?: number; shellBuild?: number } {
  const pkg = runningPackage();
  const shell = shellInfo();
  return {
    shellVersion: Client.appVersion(),
    packageBuild: pkg?.build,
    shellBuild: shell.build ?? undefined,
  };
}
