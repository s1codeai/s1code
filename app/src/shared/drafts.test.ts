import { expect, test } from "nsh/test";
import { LOCAL } from "../store/session";
import { composerDrafts } from "../store/threads";
import { draftOf, setDraft } from "./drafts";

test("drafts of identically named threads on two machines stay apart under the keys a rollback writes", () => {
  const remote = { envId: "machine-b", threadId: "same" };
  const local = { envId: LOCAL, threadId: "same" };
  setDraft(local, "local prompt");
  setDraft(remote, "restored remote prompt");
  expect(draftOf(local)).toBe("local prompt");
  expect(draftOf(remote)).toBe("restored remote prompt");
  expect(Object.keys(JSON.parse(composerDrafts.snapshot()!)).sort()).toEqual(["machine-b/same", "same"]);
  setDraft(local, "");
  setDraft(remote, "");
});
