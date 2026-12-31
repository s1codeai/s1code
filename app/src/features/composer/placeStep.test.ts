import { expect, test } from "nsh/test";
import { followPlace, placeOutcome, reportedStep, type PlaceSeen } from "./placeStep";

const at = (step: PlaceSeen["step"], link: PlaceSeen["link"] = "online", identity = "thread"): PlaceSeen => ({ identity, step, link });

test("a restart that cuts the connection keeps updating until the machine is back", () => {
  const restarting = at("restarting");
  const cut = followPlace(restarting, at(undefined, "recovering"));
  expect(cut.step).toBe("restarting");
  expect(placeOutcome(restarting, cut)).toBe("clear");
  const still = followPlace(cut, at(undefined, "recovering"));
  expect(still.step).toBe("restarting");
  const back = followPlace(still, at(undefined));
  expect(back.step).toBe(undefined);
  expect(placeOutcome(still, back)).toBe("updated");
});

test("a machine that never comes back is offline, not updated", () => {
  const cut = followPlace(at("restarting"), at(undefined, "recovering"));
  const lost = followPlace(cut, at(undefined, "down"));
  expect(lost.step).toBe(undefined);
  expect(placeOutcome(cut, lost)).toBe("clear");
  expect(placeOutcome(lost, at(undefined))).toBe("back");
});

test("another thread's update is never carried over", () => {
  const other = at(undefined, "recovering", "other");
  expect(followPlace(at("restarting"), other)).toEqual(other);
  expect(placeOutcome(at("restarting"), at(undefined, "online", "other"))).toBe("clear");
});

test("a finished download waits for the restart instead of counting as updated", () => {
  expect(reportedStep("ready", "updating")).toBe("updating");
  expect(reportedStep("ready", "ready")).toBe("waiting");
  expect(placeOutcome(at("updating"), at("waiting"))).toBe(undefined);
  expect(placeOutcome(at("restarting"), at("done"))).toBe("updated");
  expect(placeOutcome(at("updating"), at("failed"))).toBe("clear");
});
