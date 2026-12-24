import { expect, test } from "nsh/test";
import { joinSentences } from "./format";

test("sentences are joined the way their language writes them", () => {
  expect(joinSentences(["Chats stay there.", "", "s1code stops."])).toBe("Chats stay there. s1code stops.");
  expect(joinSentences(["对话留在那里。", "", "服务会停止。"])).toBe("对话留在那里。服务会停止。");
  expect(joinSentences(["", ""])).toBe("");
});
