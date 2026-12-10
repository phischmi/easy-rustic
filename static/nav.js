// Loaded without defer in the head: applies the collapsed sidebar before the
// first paint (an inline script is not allowed by the CSP).
try {
  if (localStorage.getItem("nav") === "collapsed") document.documentElement.setAttribute("data-nav", "collapsed");
} catch (e) {}
