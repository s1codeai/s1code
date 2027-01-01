import { setLocale } from "nsh/i18n";
import { expect, test } from "nsh/test";
import type { ThreadView, WorkPickView } from "../../store/types";
import { workDefault, workRows, workText } from "./work";

const chat = (work?: WorkPickView) => ({ projectChat: { after: [], quiet: false, work } }) as unknown as ThreadView;

test("a sent out chat says how heavy its work is and why it got its model", () => {
  expect(workText(chat())).toBe(undefined);
  expect(workText({} as ThreadView)).toBe(undefined);
  expect(workText(chat({ row: "heavy", reason: "raised" }))).toBe("Heavy work · Raised after the work came back");
  setLocale("zh-CN");
  try {
    expect(workText(chat({ row: "review", reason: "otherVendor" }))).toBe("复查 · 换另一家的模型来查");
    expect(workRows.map(workDefault)).toEqual(["项目的模型，中", "项目的模型，高", "项目的模型，超高", "另一家的模型，高", "不设"]);
  } finally {
    setLocale("en");
  }
});
