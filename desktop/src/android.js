// What the window's keys (keys.js) and a form post do on a desktop, for Android. Runs
// in every page the app shows, the dashboard included.
(() => {
  // Android's web view hides a request's body from the app, so the setup form goes in
  // a header (src/gateway.rs). On `document`: it outlives the body swapped in below.
  document.addEventListener("submit", async (e) => {
    const form = e.target;
    if (form.getAttribute("action") !== "/__app/setup") return;
    e.preventDefault();
    const button = form.querySelector("button");
    button.disabled = true;
    try {
      const r = await fetch("/__app/setup", {
        method: "POST",
        cache: "no-store",
        headers: { "X-Setup-Form": new URLSearchParams(new FormData(form)).toString() },
      });
      const next = new DOMParser().parseFromString(await r.text(), "text/html");
      // Connected: replace the form, so that Back doesn't return to it.
      if (next.querySelector('meta[http-equiv="refresh"]')) location.replace("/");
      else document.body.replaceWith(next.body);
    } finally {
      button.disabled = false;
    }
  });
  // There's no Ctrl+, here: a link under the dashboard opens the setup form.
  document.addEventListener("DOMContentLoaded", () => {
    if (location.pathname.startsWith("/__app/") || !document.getElementById("grid")) return;
    const a = document.createElement("a");
    a.href = "/__app/setup";
    a.textContent = "Change the address or token";
    a.style.cssText = "display:block;padding:20px 0 12px;text-align:center;color:#8b92a5;font-size:13px";
    document.body.append(a);
  });
})();
