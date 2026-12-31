const origin = process.env["S1CODE_SITE_CLERK"] ?? "https://clerk.s1code.dev";
const host = new URL(origin).host;
const development = host.endsWith(".clerk.accounts.dev");

export const CLERK = {
  origin,
  key: `pk_${development ? "test" : "live"}_${Buffer.from(`${host}$`).toString("base64")}`,
  script: `${origin}/npm/@clerk/clerk-js@6/dist/clerk.browser.js`,
  portal: development
    ? `https://${host.replace(".clerk.accounts.dev", ".accounts.dev")}`
    : `https://accounts.${host.replace(/^clerk\./, "")}`,
};
