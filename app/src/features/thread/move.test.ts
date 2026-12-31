import { expect, test } from "nsh/test";
import type { MoveTarget } from "../../store/types";
import { chosenTarget } from "./move";

const build: MoveTarget = {
  envId: "build", label: "Build", reason: null, access: "approvalRequired", projects: [], selected: null,
};
const unavailable: MoveTarget = { ...build, envId: "travel", reason: "unavailable" };

test("a move request never substitutes a different machine for the agent's suggestion", () => {
  expect(chosenTarget([build, unavailable], "travel", true)).toBeUndefined();
  expect(chosenTarget([build], undefined, true)).toBeUndefined();
  expect(chosenTarget([build, unavailable], "build", true)).toBe(build);
  expect(chosenTarget([build], undefined, false)).toBe(build);
  expect(chosenTarget([build, { ...unavailable, reason: "project" }], undefined, false)).toBeUndefined();
});
