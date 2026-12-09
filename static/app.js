// Theme switch without reload: store the choice in a cookie (read by the
// server on the next page load) and apply it right away.
document.addEventListener("click", function (ev) {
  var btn = ev.target.closest(".theme-switch button");
  if (!btn) return;
  ev.preventDefault();
  var t = btn.value;
  var secure = location.protocol === "https:" ? "; Secure" : "";
  document.cookie = "theme=" + t + "; Path=/; Max-Age=31536000; SameSite=Strict" + secure;
  if (t === "system") document.documentElement.removeAttribute("data-theme");
  else document.documentElement.setAttribute("data-theme", t);
  document.querySelectorAll(".theme-switch button").forEach(function (b) {
    b.setAttribute("aria-pressed", b === btn ? "true" : "false");
  });
});
