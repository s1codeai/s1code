import { expect, test } from "nsh/test";
import { setLocale } from "nsh/i18n";
import type { ApprovalView } from "../../store/client";
import { approvalIcon, approvalRequest } from "./approvalText";

function approval(action: ApprovalView["action"], command?: string): ApprovalView {
  return { action, command: command ?? null, path: null, title: "bash" } as unknown as ApprovalView;
}

test("a shell command that reads still asks to run a command", () => {
  setLocale("en");
  expect(approvalRequest(approval("read", "cat notes.txt"), "pi")).toBe("pi wants to run a command");
  expect(approvalIcon(approval("list", "ls"))).toBe("terminal");
  setLocale("zh-CN");
  expect(approvalRequest(approval("search", "rg TODO"), "pi")).toBe("pi 请求运行命令");
  setLocale("en");
});

test("a shell delete keeps the delete wording and tools without a command stay generic", () => {
  setLocale("en");
  expect(approvalRequest(approval("delete", "rm notes.txt"), "pi")).toBe("pi wants to delete files");
  expect(approvalRequest(approval("read"), "pi")).toBe("pi wants to use a tool");
  expect(approvalIcon(approval("call"))).toBe("tool");
});
