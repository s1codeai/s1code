(() => {
  const plan = JSON.parse(sessionStorage.getItem("plan") ?? "{}");
  plan.signedIn &&= !sessionStorage.getItem("signed-out");
  const calls = (window.calls = []);
  const record = (name, value) => calls.push([name, value]);
  const fail = (code) => Promise.reject({ errors: [{ code }] });
  const verified = (code) =>
    code === "482913"
      ? { status: "complete", createdSessionId: "sess_1" }
      : fail("form_code_incorrect");
  const signIn = {
    firstFactorVerification: { error: plan.returnedWith ? { code: plan.returnedWith } : null },
    supportedFirstFactors: [{ strategy: "email_code", emailAddressId: "idn_1" }],
    create: async (request) => {
      record("signIn.create", request);
      return plan.newcomer ? fail("form_identifier_not_found") : signIn;
    },
    prepareFirstFactor: async (request) => record("signIn.prepare", request),
    attemptFirstFactor: async ({ code }) => verified(code),
    authenticateWithRedirect: async (request) => record("signIn.redirect", request),
  };
  const signUp = {
    create: async (request) => (record("signUp.create", request), signUp),
    prepareEmailAddressVerification: async (request) => record("signUp.prepare", request),
    attemptEmailAddressVerification: async ({ code }) => verified(code),
  };
  const signedIn = { id: "user_1", primaryEmailAddress: { emailAddress: "mia@example.com" } };
  window.Clerk = {
    client: { signIn, signUp },
    session: plan.signedIn ? { id: "sess_0" } : null,
    user: plan.signedIn ? signedIn : null,
    load: async (options) => record("load", options),
    setActive: async ({ redirectUrl }) => location.assign(redirectUrl),
    redirectWithAuth: async (url) => location.assign(url),
    signOut: async ({ redirectUrl }) => {
      sessionStorage.setItem("signed-out", "1");
      location.assign(redirectUrl);
    },
    buildUrlWithAuth: (url) => url,
    handleRedirectCallback: async (request, navigate) => {
      record("callback", request);
      await navigate(request.signInForceRedirectUrl);
    },
    oauthApplication: {
      getConsentInfo: async (request) => {
        record("consent", request);
        return {
          oauthApplicationName: request.oauthClientId === "desk" ? "<b>Desk</b> client" : "s1code",
          scopes: request.scope.split(" ").map((scope) => ({
            scope,
            description: scope === "teams:read" ? "Read your teams" : null,
            requiresConsent: scope !== "openid",
          })),
        };
      },
      buildConsentActionUrl: ({ clientId }) =>
        `https://clerk.s1code.dev/v1/me/oauth/consent/${clientId}`,
    },
  };
})();
