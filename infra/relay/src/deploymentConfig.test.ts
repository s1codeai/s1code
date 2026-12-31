import { describe, expect, it } from "vitest";

import {
  RELAY_ZONE_NAME,
  MAINTENANCE_CRON,
  MAINTENANCE_WINDOW_MS,
  maintenancePolicy,
  isManagedEndpointHostname,
  managedEndpointHostname,
  relayPublicDomainForStage,
} from "./deploymentConfig.ts";

describe("managed endpoint names", () => {
  it("uses the S1 zone for production, personal stages and managed tunnels", () => {
    expect(relayPublicDomainForStage("prod", RELAY_ZONE_NAME)).toBe("relay.s1code.dev");
    expect(relayPublicDomainForStage("dev_owner", RELAY_ZONE_NAME)).toBe(
      "relay-dev-owner.s1code.dev",
    );
    expect(managedEndpointHostname("dev_owner", RELAY_ZONE_NAME, "abcdef0123456789abcdef")).toBe(
      "dev-owner-abcdef0123456789.s1code.dev",
    );
  });

  it("rejects hostnames outside the relay zone", () => {
    expect(isManagedEndpointHostname("internal.example.net", "example.com")).toBe(false);
    expect(isManagedEndpointHostname("example.com.attacker.test", "example.com")).toBe(false);
    expect(isManagedEndpointHostname("dev-julius.example.com.", "example.com")).toBe(false);
  });
});

describe("relay maintenance", () => {
  it("runs one hourly inventory and fails closed for both production tunnel classes", () => {
    expect(MAINTENANCE_CRON).toBe("0 * * * *");
    expect(MAINTENANCE_WINDOW_MS).toBe(3_600_000);
    for (const mode of ["off", "dry-run", "enabled"] as const) {
      expect(maintenancePolicy("prod", mode, mode)).toEqual({
        managedEndpointCleanupMode: "dry-run",
        legacyManagedEndpointCleanupMode: "dry-run",
        canRelease: false,
      });
    }
    expect(maintenancePolicy("dev-owner", "off", "off").canRelease).toBe(false);
    expect(maintenancePolicy("dev-owner", "enabled", "off").canRelease).toBe(true);
  });
});
