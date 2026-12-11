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
  var boxes = document.querySelectorAll("#restore-form input[name=selected]:checked");
  var bytes = 0, folders = 0;
  boxes.forEach(function (b) {
    var n = parseInt(b.getAttribute("data-bytes") || "0", 10);
    if (n === 0) folders++;
    bytes += n;
    b.closest("li").classList.add("selected");
  });
  document.querySelectorAll("#restore-form input[name=selected]:not(:checked)").forEach(function (b) {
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
  if (ev.target.matches && ev.target.matches("#restore-form input[name=selected]")) updateSelection();
});
document.addEventListener("htmx:afterSwap", updateSelection);

// Sidebar: collapse to the icons and back. The choice stays in this browser;
// a script in the page head applies it before the first paint.
function navState(collapsed) {
  var btn = document.getElementById("nav-toggle");
  if (!btn) return;
  var label = collapsed ? btn.dataset.expand : btn.dataset.collapse;
  btn.title = label;
  btn.setAttribute("aria-expanded", collapsed ? "false" : "true");
  var span = btn.querySelector(".nav-label");
  if (span) span.textContent = label;
}
document.addEventListener("click", function (ev) {
  if (!ev.target.closest("#nav-toggle")) return;
  var root = document.documentElement;
  var collapsed = root.getAttribute("data-nav") !== "collapsed";
  if (collapsed) root.setAttribute("data-nav", "collapsed");
  else root.removeAttribute("data-nav");
  try { localStorage.setItem("nav", collapsed ? "collapsed" : "open"); } catch (e) {}
  navState(collapsed);
});
document.addEventListener("DOMContentLoaded", function () {
  navState(document.documentElement.getAttribute("data-nav") === "collapsed");
});

// Statistics: tooltip for chart marks. data-tip holds a heading line, then
// one line per value: series class, name and value, separated by tabs.
(function () {
  var tip = null;
  function show(g, x, y) {
    if (!tip) {
      tip = document.createElement("div");
      tip.className = "chart-tip";
      document.body.appendChild(tip);
    }
    tip.textContent = "";
    var lines = g.getAttribute("data-tip").split("\n");
    var head = document.createElement("div");
    head.className = "tip-head";
    head.textContent = lines[0];
    tip.appendChild(head);
    lines.slice(1).forEach(function (l) {
      var p = l.split("\t");
      var row = document.createElement("div");
      row.className = "tip-row";
      var key = document.createElement("span");
      key.className = "key key-line " + p[0];
      var value = document.createElement("strong");
      value.textContent = p[2];
      var name = document.createElement("span");
      name.textContent = p[1];
      row.append(key, value, name);
      tip.appendChild(row);
    });
    tip.hidden = false;
    var w = tip.offsetWidth, h = tip.offsetHeight;
    var left = x + 14 + w > innerWidth ? x - 14 - w : x + 14;
    tip.style.left = Math.max(4, left) + "px";
    tip.style.top = Math.max(4, Math.min(y - h / 2, innerHeight - h - 4)) + "px";
  }
  function hide() { if (tip) tip.hidden = true; }
  document.addEventListener("pointermove", function (ev) {
    var g = ev.target.closest && ev.target.closest(".chart [data-tip]");
    if (g) show(g, ev.clientX, ev.clientY); else hide();
  });
  document.addEventListener("focusin", function (ev) {
    var g = ev.target.closest && ev.target.closest(".chart [data-tip]");
    if (!g) { hide(); return; }
    var r = g.getBoundingClientRect();
    show(g, r.right, r.top + r.height / 2);
  });
  document.addEventListener("focusout", hide);
  document.addEventListener("scroll", hide, true);
})();
