type Env = { ASSETS: { fetch: (request: Request) => Promise<Response> } };

const LOCALIZED = ["/", "/sign-in", "/oauth-consent", "/device"];

export const preferred = (header: string | null) =>
  (header ?? "")
    .toLowerCase()
    .split(",")
    .map((entry) => entry.trim().slice(0, 2))
    .find((language) => language === "zh" || language === "en") ?? "en";

export default {
  async fetch(request: Request, { ASSETS }: Env) {
    const url = new URL(request.url);
    const asset = (path: string) =>
      ASSETS.fetch(new Request(new URL(path + url.search, url), request));
    if (!LOCALIZED.includes(url.pathname)) {
      const page = await ASSETS.fetch(new Request(new URL("/404", url)));
      return new Response(page.body, { status: 404, headers: page.headers });
    }
    const language = preferred(request.headers.get("accept-language"));
    const page = await asset(`/${language}${url.pathname === "/" ? "" : url.pathname}`);
    const response = new Response(page.body, page);
    response.headers.append("vary", "accept-language");
    return response;
  },
};
