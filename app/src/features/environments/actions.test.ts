import { t } from "nsh/i18n";
import { expect, test } from "nsh/test";
import { remote } from "../../../EnvironmentFixtures";
import type { EnvironmentView } from "../../store/types";
import { withoutWay, worksOnlyThere } from "./actions";
import { type Way, waysOf, works } from "./ways";

const studio = remote.find((env) => env.envId === "studio") as EnvironmentView;
const used = waysOf(studio.routes).find((way) => way.routes.some((route) => route.inUse)) as Way;

test("leaving the way in use says whether another one can take over", () => {
  expect(withoutWay(studio, used)).toEqual({ body: t("ways.switches"), destructive: false });
  const failing = studio.routes.filter((route) => used.routes.includes(route) || !works(route));
  expect(failing.length).toBeGreaterThan(1);
  expect(withoutWay({ ...studio, routes: failing }, used)).toEqual({ body: t("ways.strands"), destructive: true });
});

test("a link to the machine's own address is recognised in every form it can be pasted", () => {
  const own = [
    "http://127.0.0.1:4100/pair#token=ABCD", " http://localhost:4100/pair#token=ABCD", "127.0.0.1:4100", "http://[::1]:4100/pair#token=ABCD",
    "s1code://pair?pairingUrl=http%3A%2F%2F127.0.0.1%3A4100%2Fpair%23token%3DABCD",
  ];
  const others = ["http://192.168.1.9:4100/pair#token=ABCD", "https://localhost.example.com/pair#token=ABCD", "https://studio.tail1.ts.net/pair#token=127.0.0.1"];
  expect(own.filter((link) => !worksOnlyThere(link))).toEqual([]);
  expect(others.filter(worksOnlyThere)).toEqual([]);
});
