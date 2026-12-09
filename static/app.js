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

// Folder browser: take the shown folder into the path field.
// Home Assistant page: copy the example automation.
document.addEventListener("click", function (ev) {
  var pick = ev.target.closest("[data-pick]");
  if (pick) {
    var input = document.getElementById("path");
    if (input) { input.value = pick.getAttribute("data-pick"); input.focus(); }
    return;
  }
  var copy = ev.target.closest("[data-copy]");
  if (copy) {
    var src = document.getElementById(copy.getAttribute("data-copy"));
    if (!src || !navigator.clipboard) return;
    navigator.clipboard.writeText(src.textContent).then(function () {
      var old = copy.textContent;
      copy.textContent = "Kopiert ✓";
      setTimeout(function () { copy.textContent = old; }, 2000);
    });
  }
});
