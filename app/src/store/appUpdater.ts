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
} from "s1-native";
import { readStored, writeStored } from "../lib/persisted";

const REPOSITORY = "s1codeai/s1code";
const UPGRADE_MARKER_KEY = "app-upgrade-target";
const FIXTURE_KEY = "app-updater-fixture";

type FixtureOffer = {
  version: string;
  kind?: "app" | "package";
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
};

let activeFixture: UpdaterFixture | null = null;
let installed = false;

function parseFixture(raw: string | null): UpdaterFixture | null {
  if (!raw) return null;
  try {
    const parsed: unknown = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? (parsed as UpdaterFixture) : null;
  } catch {
    return null;
  }
}

function classifyError(error: unknown): UpdateFailureKind {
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
  return "downloadFailed";
}

function manifestUrlForVersion(version: string): string {
  const normalized = version.startsWith("v") ? version : `v${version}`;
  return `https://github.com/${REPOSITORY}/releases/download/${normalized}/latest.json`;
}

async function latestNightlyFromAtom(): Promise<string | undefined> {
  const response = await fetch(`https://github.com/${REPOSITORY}/releases.atom`);
  if (!response.ok) return undefined;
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
    notes: localized ?? offer.notes,
    url: offer.url ?? "",
    canInstall: offer.canInstall ?? true,
    shell: offer.shell ?? false,
  };
}

async function runCheck(op: AppUpdateOp) {
  if (activeFixture) {
    const failure = activeFixture.checkFailure?.[op.channel];
    Client.reportAppUpdate(failure ? undefined : resolveFixtureOffer(activeFixture, op.channel), failure);
    return;
  }
  const tag = locale() || "en";
  try {
    if (op.channel === "stable") {
      const pkg = await checkForPackage({ locale: tag });
      if (pkg) {
        Client.reportAppUpdate({
          version: pkg.version,
          kind: "package",
          notes: pkg.notes ?? undefined,
          url: "",
          canInstall: true,
          shell: false,
        }, undefined);
        return;
      }
      const found = await checkForUpdate({ locale: tag });
      if (found) {
        Client.reportAppUpdate({
          version: found.version,
          kind: "app",
          notes: found.notes ?? undefined,
          url: found.url,
          canInstall: found.canInstall,
          shell: found.shell,
        }, undefined);
        return;
      }
      Client.reportAppUpdate(undefined, undefined);
      return;
    }

    const target = op.releaseVersion ?? (await latestNightlyFromAtom());
    if (!target || !Client.newerThanApp(target)) {
      Client.reportAppUpdate(undefined, undefined);
      return;
    }
    const url = manifestUrlForVersion(target);
    const pkg = await checkForPackage({ url, locale: tag });
    if (pkg) {
      Client.reportAppUpdate({
        version: pkg.version,
        kind: "package",
        notes: pkg.notes ?? undefined,
        url: "",
        canInstall: true,
        shell: false,
      }, undefined);
      return;
    }
    const found = await checkForUpdate({ url, locale: tag });
    if (found) {
      Client.reportAppUpdate({
        version: found.version,
        kind: "app",
        notes: found.notes ?? undefined,
        url: found.url,
        canInstall: found.canInstall,
        shell: found.shell,
      }, undefined);
      return;
    }
    Client.reportAppUpdate(undefined, undefined);
  } catch (error) {
    Client.reportAppUpdate(undefined, classifyError(error));
  }
}

async function runDownload(op: AppUpdateOp) {
  if (activeFixture) {
    if (activeFixture.downloadPercent != null) {
      Client.reportAppProgress(activeFixture.downloadPercent);
    }
    if (activeFixture.downloadFailure) {
      Client.finishAppUpdateOp(op.id, false, activeFixture.downloadFailure);
    } else {
      Client.reportAppProgress(100);
      Client.finishAppUpdateOp(op.id, true, undefined);
    }
    return;
  }
  const onProgress = (progress: UpdateProgress) => {
    const percent = progress.total ? Math.min(100, Math.round((progress.received / progress.total) * 100)) : undefined;
    Client.reportAppProgress(percent);
  };
  try {
    if (op.kind === "package") {
      await downloadPackage(onProgress);
    } else {
      await downloadUpdate(onProgress);
    }
    Client.reportAppProgress(100);
    Client.finishAppUpdateOp(op.id, true, undefined);
  } catch (error) {
    Client.finishAppUpdateOp(op.id, false, classifyError(error));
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
  const writeMarker = op.kind !== "package" && Boolean(op.releaseVersion);
  try {
    if (writeMarker && op.releaseVersion) {
      await writeStored(UPGRADE_MARKER_KEY, op.releaseVersion);
    }
    if (op.kind === "package") {
      await restartToPackage();
    } else {
      await installAndRestart();
    }
    Client.finishAppUpdateOp(op.id, true, undefined);
  } catch (error) {
    if (writeMarker) {
      void writeStored(UPGRADE_MARKER_KEY, "");
    }
    Client.finishAppUpdateOp(op.id, false, classifyError(error));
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
  }
}

export async function initAppUpdater(savedChannel: UpdateChannel | null) {
  if (installed) return;
  installed = true;
  const [marker, fixtureRaw] = await Promise.all([
    readStored(UPGRADE_MARKER_KEY),
    readStored(FIXTURE_KEY),
  ]);
  const upgradedTo = marker && marker.trim().length > 0 ? marker.trim() : null;
  if (upgradedTo) {
    void writeStored(UPGRADE_MARKER_KEY, "");
  }
  activeFixture = parseFixture(fixtureRaw);
  const canSwitchChannel = activeFixture
    ? (activeFixture.canSwitchChannel ?? true)
    : shellInfo().version !== null;
  Client.installAppUpdater(canSwitchChannel, upgradedTo, handleOp);
  if (savedChannel && canSwitchChannel) {
    Client.setUpdateChannel(savedChannel);
  } else if (canSwitchChannel) {
    Client.checkUpdates(false);
  }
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
