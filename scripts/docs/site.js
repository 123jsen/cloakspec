// Local lookup works over file:// with no analytics, remote dependencies or storage.
const input = document.querySelector("#query");
const hits = document.querySelector("#hits");
// Index the reviewed guide sections once. A CLI flag must appear as a flag.
// Also accept ordinary words for dashed terms such as "dry run" and "ID token".
const words = value => value.toLowerCase().replace(/\bargocd\b/g, "argo cd").match(/[a-z0-9]+/g) || [];
const flags = value => value.toLowerCase().match(/--[a-z0-9][a-z0-9-]*/g) || [];
const guides = (window.guides || []).map(([title, href, label, body, examples]) => ({
  title, href, label,
  heading: words(title + " " + (href.includes("#") ? "" : label)),
  commands: words(examples),
  content: words([title, label, body, examples].join(" ")),
  flags: flags(body + " " + examples)
}));
const noise = new Set(["a", "an", "the", "do", "how", "i", "to", "in", "my", "is", "with", "for"]);
function search() {
  const terms = words(input.value);
  const keys = terms.filter(term => !noise.has(term) && term !== "keycloak");
  const query = [...new Set(keys.length ? keys : terms)];
  const requested = flags(input.value);
  hits.hidden = !query.length;
  hits.replaceChildren();
  if (!query.length) return;
  const score = guide => {
    if (requested.some(flag => !guide.flags.some(f => f.startsWith(flag)))) return 0;
    const matches = (list, term) => list.some(word =>
      word === term || word + "s" === term || (term.length >= 3 && word.startsWith(term)));
    if (!query.every(term => matches(guide.content, term))) return 0;
    const titles = query.filter(term => matches(guide.heading, term)).length;
    const whole = titles === query.length;
    const commands = query.every(term => matches(guide.commands, term));
    const phrase = guide.content.join(" ").includes(query.join(" "));
    const page = !guide.href.includes("#");
    const exact = requested.every(flag => guide.flags.includes(flag));
    // Prefer a dedicated guide when the heading matches every query word.
    // Otherwise favor a section containing a runnable command.
    const headingScore = 7 * titles + (whole ? (page ? 90 : 60) : 0);
    return 1 + headingScore + 18 * commands + 9 * phrase +
      5 * page + 35 * exact + 4 * !guide.href.startsWith("changes.html");
  };
  const ranked = guides.map(guide => [guide, score(guide)])
    .filter(([, weight]) => weight > 0).sort((a, b) => b[1] - a[1]);
  for (const [{title, href, label}] of ranked.slice(0, 8)) {
    const link = document.createElement("a");
    link.textContent = title;
    const topic = document.createElement("small");
    topic.textContent = label;
    link.append(topic);
    link.href = href;
    hits.append(link);
  }
  if (!hits.firstChild) {
    const hint = document.createElement("span");
    hint.textContent = "No matches. Try a command, claim or permission.";
    hits.append(hint);
  }
}
input.addEventListener("input", search);
input.addEventListener("focus", search);
input.addEventListener("keydown", event => {
  if (hits.hidden) return;
  if (event.key === "Enter") hits.querySelector("a")?.click();
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    event.preventDefault();
    const links = hits.querySelectorAll("a");
    links[event.key === "ArrowDown" ? 0 : links.length - 1]?.focus();
  }
});
hits.addEventListener("keydown", event => {
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  event.preventDefault();
  const next = event.key === "ArrowDown" ? event.target.nextElementSibling : event.target.previousElementSibling;
  (next || input).focus();
});
document.addEventListener("keydown", event => {
  if (event.key === "Escape") {
    if (hits.contains(document.activeElement)) input.focus();
    hits.hidden = true;
  }
});
document.addEventListener("click", event => {
  if (event.target !== input) hits.hidden = true;
});
document.addEventListener("focusin", event => {
  if (!event.target.closest(".search")) hits.hidden = true;
});
if (window.guides) input.parentElement.hidden = false;
for (const code of document.querySelectorAll("pre code:not(.language-text)")) {
  const button = document.createElement("button");
  button.textContent = "Copy";
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(code.textContent);
      button.textContent = "Copied";
    } catch {
      const range = document.createRange();
      range.selectNodeContents(code);
      window.getSelection().removeAllRanges();
      window.getSelection().addRange(range);
      button.textContent = "Selected for copying";
    }
    setTimeout(() => {button.textContent = "Copy";}, 1800);
  });
  code.parentElement.prepend(button);
}
