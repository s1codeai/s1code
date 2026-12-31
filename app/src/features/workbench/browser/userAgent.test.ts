import { expect, test } from "nsh/test";
import { browserIdentity } from "./userAgent";

const desktop = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";

test("workbench pages identify as the installed Safari with the actual WebKit build", () => {
  const safari = browserIdentity.macos;
  expect(safari?.(desktop, "27.2")).toBe(desktop + " Version/27.2 Safari/605.1.15");
  const other = desktop.replace("605.1.15", "617.3");
  expect(safari?.(other, "19.1.4")).toBe(other + " Version/19.1 Safari/617.3");
  expect(safari?.(desktop + " Version/27.2 Safari/605.1.15", "27.2")).toBe(undefined);
  expect(safari?.("Some other engine", "27.2")).toBe(undefined);
  for (const version of [undefined, null, "", "preview", "27.2\r\nOther: 1"]) {
    expect(safari?.(desktop, version)).toBe(undefined);
  }
});

test("mobile browser identities keep the actual device and engine, including iPad desktop mode", () => {
  const phone = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_4 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko)";
  expect(browserIdentity.ios?.(phone + " Mobile/15E148", "17.4.1")).toBe(phone + " Version/17.4 Mobile/15E148 Safari/605.1.15");
  expect(browserIdentity.ios?.(desktop, "18.1")).toBe(desktop + " Version/18.1 Safari/605.1.15");
  const mobile = "Mozilla/5.0 (Linux; Android 14; Pixel Build/XYZ; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/137.0.7151.44 Mobile Safari/537.36";
  const chrome = mobile.replace("; wv", "").replace(" Version/4.0", "");
  expect(browserIdentity.android?.(mobile, "34")).toBe(chrome);
  expect(browserIdentity.android?.(mobile.replace(" Mobile", ""), "34")).toBe(chrome.replace(" Mobile", ""));
  expect(browserIdentity.android?.(chrome, "34")).toBe(undefined);
  expect(browserIdentity.android?.("unrecognized; wv) Version/4.0", "34")).toBe(undefined);
});

test("desktop engines with their own browser identity and the web client use the system defaults", () => {
  for (const os of ["windows", "linux", "web"] as const) expect(browserIdentity[os]).toBe(null);
});
