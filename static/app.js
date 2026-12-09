// Theme toggle without reload: system -> the opposite of what the device
// shows -> the other one -> system. The choice is a cookie, read by the
// server on the next page load.
document.addEventListener("click", function (ev) {
  var btn = ev.target.closest("#theme-toggle");
  if (!btn) return;
  ev.preventDefault();
  var sys = matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  var other = sys === "dark" ? "light" : "dark";
  var m = btn.dataset.mode;
  var t = m === "system" ? other : m === other ? sys : "system";
  var secure = location.protocol === "https:" ? "; Secure" : "";
  document.cookie = "theme=" + t + "; Path=/; Max-Age=31536000; SameSite=Strict" + secure;
  if (t === "system") document.documentElement.removeAttribute("data-theme");
  else document.documentElement.setAttribute("data-theme", t);
  btn.dataset.mode = t;
  var label = btn.dataset.label + ": " + btn.dataset["label" + t.charAt(0).toUpperCase() + t.slice(1)];
  btn.title = label;
  btn.setAttribute("aria-label", label);
});

// Language menu: close it on a click elsewhere.
document.addEventListener("click", function (ev) {
  document.querySelectorAll(".lang-menu[open]").forEach(function (m) {
    if (!m.contains(ev.target)) m.removeAttribute("open");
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
      copy.textContent = copy.getAttribute("data-copied");
      setTimeout(function () { copy.textContent = old; }, 2000);
    });
  }
});

// Texts come from the page: data-none, data-one and data-many (with 99999
// standing for the number).
function plural(el, n) {
  if (n === 0) return el.getAttribute("data-none");
  if (n === 1) return el.getAttribute("data-one");
  return el.getAttribute("data-many").replace("99999", n);
}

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
  count.textContent = plural(count, n);
  var size = document.getElementById("sel-size");
  if (size && n > 0) {
    var units = ["B", "KB", "MB", "GB", "TB"], v = bytes, u = 0;
    while (v >= 1000 && u < units.length - 1) { v /= 1000; u++; }
    var num = u === 0 ? v : v.toLocaleString(document.documentElement.lang, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
    var text = num + " " + units[u];
    size.textContent = (bytes > 0 ? text : "") + (folders > 0 ? (bytes > 0 ? " " + size.getAttribute("data-and") + " " : "") + plural(size, folders) : "");
  }
  var btn = document.getElementById("restore-btn");
  if (btn) {
    btn.disabled = n === 0;
    btn.textContent = plural(btn, n);
  }
}
document.addEventListener("change", function (ev) {
  if (ev.target.matches && ev.target.matches("#restore-form input[name=auswahl]")) updateSelection();
});
document.addEventListener("htmx:afterSwap", updateSelection);
