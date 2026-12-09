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

// Restore page: count the selection and enable the button.
function updateSelection() {
  var count = document.getElementById("sel-count");
  if (!count) return;
  var boxes = document.querySelectorAll("#restore-form input[name=auswahl]:checked");
  var bytes = 0, folders = 0;
  boxes.forEach(function (b) {
    var n = parseInt(b.getAttribute("data-bytes") || "0", 10);
    if (n === 0) folders++;
    bytes += n;
    b.closest("li").classList.add("selected");
  });
  document.querySelectorAll("#restore-form input[name=auswahl]:not(:checked)").forEach(function (b) {
    b.closest("li").classList.remove("selected");
  });
  var n = boxes.length;
  count.textContent = n === 0 ? count.getAttribute("data-none") : n === 1 ? "1 Eintrag" : n + " Einträge";
  var size = document.getElementById("sel-size");
  if (size && n > 0) {
    var units = ["B", "KB", "MB", "GB", "TB"], v = bytes, u = 0;
    while (v >= 1000 && u < units.length - 1) { v /= 1000; u++; }
    var text = (u === 0 ? v : v.toFixed(1).replace(".", ",")) + " " + units[u];
    size.textContent = (bytes > 0 ? text : "") + (folders > 0 ? (bytes > 0 ? " und " : "") + (folders === 1 ? "1 Ordner" : folders + " Ordner") : "");
  }
  var btn = document.getElementById("restore-btn");
  if (btn) {
    btn.disabled = n === 0;
    btn.textContent = n === 0 ? "Zurückholen" : (n === 1 ? "1 Eintrag" : n + " Einträge") + " zurückholen";
  }
}
document.addEventListener("change", function (ev) {
  if (ev.target.matches && ev.target.matches("#restore-form input[name=auswahl]")) updateSelection();
});
document.addEventListener("htmx:afterSwap", updateSelection);
