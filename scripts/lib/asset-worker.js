const prefix = "/s1-dev/assets/";

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", event => event.waitUntil(self.clients.claim()));
self.addEventListener("message", event => {
  if (event.data === "s1-asset-client") event.ports[0].postMessage(event.source.id);
});

self.addEventListener("fetch", event => {
  const url = new URL(event.request.url);
  if (url.origin !== self.location.origin || !url.pathname.startsWith(prefix)) return;
  event.respondWith(forward(url.pathname.slice(prefix.length), event.request));
});

async function forward(path, request) {
  const [id, token, ...parts] = path.split("/");
  if (!id || !token || !parts.length || !["GET", "HEAD"].includes(request.method)) return Response.error();
  const client = await self.clients.get(id);
  if (!client) return Response.error();
  const channel = new MessageChannel();
  const answer = new Promise(resolve => {
    channel.port1.onmessage = event => resolve(event.data);
    channel.port1.onmessageerror = () => resolve(null);
    request.signal.addEventListener("abort", () => resolve(null), { once: true });
  });
  client.postMessage({
    type: "s1-asset", token, path: parts.join("/"), head: request.method === "HEAD",
    range: request.headers.get("range"), ifRange: request.headers.get("if-range"),
  }, [channel.port2]);
  const response = await answer;
  channel.port1.close();
  if (!response) return Response.error();
  const headers = new Headers(response.headers);
  headers.set("cache-control", "private, no-store");
  headers.set("x-content-type-options", "nosniff");
  headers.set("referrer-policy", "no-referrer");
  if (headers.get("content-type") !== "application/pdf") {
    headers.set("content-security-policy", "sandbox allow-scripts; default-src 'none'; base-uri 'none'; form-action 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; media-src 'self' data: blob:");
  }
  return new Response(response.body, { status: response.status, headers });
}
