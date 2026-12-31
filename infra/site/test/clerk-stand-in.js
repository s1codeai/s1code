(() => {
  const plan = JSON.parse(sessionStorage.getItem("plan") ?? "{}");
  plan.signedIn &&= !sessionStorage.getItem("signed-out");
  const calls = (window.calls = []);
  const record = (name, value) => calls.push([name, value]);
  const fail = (code) => Promise.reject({ errors: [{ code }] });
  const done = { status: "complete", createdSessionId: "sess_1", protectCheck: null };
  const checked = (step, resource, after = {}) => {
    if (plan.check === step) {
      delete plan.check;
      resource.protectCheck = {
        status: "pending",
        token: step,
        sdkUrl: "https://check.protect.clerk.com/v1.js",
      };
      resource.submitProtectCheck = async ({ proofToken }) =>
        proofToken === `${step} passed`
          ? Object.assign(resource, plan.stubborn ? {} : { protectCheck: null, ...after })
          : fail("protect_check_invalid");
      return resource;
    }
    return Object.assign(resource, { protectCheck: null }, after);
  };
  const verified = (step, resource, code) =>
    code === "482913" ? checked(step, resource, done) : fail("form_code_incorrect");
  const signIn = {
    protectCheck: null,
    createdSessionId: null,
    firstFactorVerification: { error: plan.returnedWith ? { code: plan.returnedWith } : null },
    create: async (request) => {
      record("signIn.create", request);
      if (plan.newcomer) return fail("form_identifier_not_found");
      return checked("signIn.create", signIn, {
        supportedFirstFactors: [{ strategy: "email_code", emailAddressId: "idn_1" }],
      });
    },
    prepareFirstFactor: async (request) => {
      record("signIn.prepare", request);
      return checked("signIn.prepare", signIn);
    },
    attemptFirstFactor: async ({ code }) => verified("signIn.attempt", signIn, code),
    authenticateWithRedirect: async (request) => {
      record("signIn.redirect", request);
      if (checked("signIn.redirect", signIn).protectCheck) throw { code: "protect_check_required" };
    },
  };
  const signUp = {
    protectCheck: null,
    createdSessionId: null,
    create: async (request) => {
      record("signUp.create", request);
      return checked("signUp.create", signUp, request.transfer ? done : {});
    },
    prepareEmailAddressVerification: async (request) => {
      record("signUp.prepare", request);
      return checked("signUp.prepare", signUp);
    },
    attemptEmailAddressVerification: async ({ code }) => verified("signUp.attempt", signUp, code),
  };
  const signedIn = { id: "user_1", primaryEmailAddress: { emailAddress: "mia@example.com" } };
  window.Clerk = {
    client: { signIn, signUp },
    session: plan.signedIn ? { id: "sess_0" } : null,
    user: plan.signedIn ? signedIn : null,
    load: async (options) => record("load", options),
    setActive: async ({ redirectUrl }) => {
      if (redirectUrl) return location.assign(redirectUrl);
      window.Clerk.user = signedIn;
    },
    redirectWithAuth: async (url) => location.assign(url),
    signOut: async ({ redirectUrl }) => {
      sessionStorage.setItem("signed-out", "1");
      location.assign(redirectUrl);
    },
    buildUrlWithAuth: (url) => url,
    handleRedirectCallback: async (request, navigate) => {
      record("callback", request);
      if (plan.newcomer) signIn.firstFactorVerification.status = "transferable";
      if (checked("callback", signIn, plan.newcomer ? {} : done).protectCheck) {
        return navigate(request.signInProtectCheckUrl);
      }
      if (plan.newcomer && (await signUp.create({ transfer: true })).protectCheck) {
        return navigate(request.signUpProtectCheckUrl);
      }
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
      lookupDeviceVerification: async ({ userCode }) => {
        record("device.lookup", userCode);
        const found = { WDJBMJHT: "pending", GONEGONE: "consumed" }[userCode];
        if (!found)
          return fail(userCode === "LATELATE" ? "oauth_device_code_expired" : "resource_not_found");
        return {
          oauthApplicationName: "s1code",
          status: found,
          scopes: [
            { scope: "openid", description: null, requiresConsent: false },
            { scope: "email", description: null, requiresConsent: true },
          ],
        };
      },
      submitDeviceVerification: async (answer) => {
        record("device.submit", answer);
        return plan.decided
          ? fail("bad_request")
          : { status: answer.approved ? "approved" : "denied" };
      },
      buildConsentActionUrl: ({ clientId }) =>
        `https://clerk.s1code.dev/v1/me/oauth/consent/${clientId}`,
    },
  };
})();
