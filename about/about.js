// The About page's facts from the site itself: the build it serves
// (web/build.txt, what to quote in an issue) and the Credits the
// simulator's menu shows (credits/credits.json, README "Credits").
"use strict";

const spoken = language ? fetch(`/lang/${language}.json`).then((r) => r.json()).then((texts) => {
  words = texts;
  document.documentElement.lang = language;
  for (const e of document.querySelectorAll("[data-say]")) e.textContent = say(e.textContent);
}).catch(() => {}) : Promise.resolve();

function item(list, text, href) {
  const li = document.createElement("li");
  if (href) {
    const a = document.createElement("a");
    a.href = href;
    a.textContent = text;
    li.append(a);
  } else {
    li.textContent = text;
  }
  list.append(li);
}

spoken.then(() => fetch("/web/build.txt")).then((r) => r.ok ? r.text() : Promise.reject(r.status)).then((build) => {
  document.getElementById("build").textContent = build.trim();
}).catch(() => { document.getElementById("build").textContent = unknown(); });

fetch("/credits/credits.json").then((r) => r.json()).then((credits) => {
  const sources = document.getElementById("sources");
  item(sources, "Departure Mono / Helena Zhang / SIL OFL 1.1", "https://departuremono.com/");
  for (const s of credits.sources) {
    item(sources, `${s.name} / ${s.provider} / ${s.licence}`, s.url);
    if (s.attribution) item(sources, s.attribution, s.attribution_url);
  }
  const crates = document.getElementById("crates");
  for (const c of credits.crates) item(crates, `${c.name} ${c.version} / ${c.licence}`);
  document.body.dataset.credits = String(credits.sources.length + credits.crates.length);
});
