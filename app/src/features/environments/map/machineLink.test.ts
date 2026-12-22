import { expect, test } from "nsh/test";
import { local, remote } from "../../../../EnvironmentFixtures";
import type { EnvironmentView } from "../../../store/types";
import { linkNetwork, linkState } from "./machineLink";

const named = (envId: string) => remote.find((env) => env.envId === envId) as EnvironmentView;

test("each machine has one link state", () => {
  expect(linkState(local)).toBe("up");
  expect(linkState({ ...local, connection: "connecting" })).toBe("trying");
  expect(linkState({ ...local, connection: "offline" })).toBe("down");
  expect(linkState(named("studio"))).toBe("up");
  expect(linkState(named("build"))).toBe("trying");
  expect(linkState(named("unlinked"))).toBe("refused");
  expect(linkState(named("lab"))).toBe("off");
});

test("a link waiting for approval or an update asks for attention instead of retrying", () => {
  for (const failure of ["approvalPending", "daemonUpdateRequired", "clientUpdateRequired"] as const) {
    expect(linkState({ ...named("build"), failure })).toBe("refused");
  }
});

test("the link names the route in use before any other", () => {
  expect(linkNetwork(named("studio"))).toBe("Tailscale");
  expect(linkNetwork(named("unlinked"))).toBe("S1 Connect");
  expect(linkNetwork({ ...named("lab"), routes: [] })).toBeUndefined();
});
