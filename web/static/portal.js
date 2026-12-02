const pageSize = 25;
const byId = (id) => document.getElementById(id);
const publicView = byId("public-view");
const publicResults = byId("public-results");
const publicStatus = byId("public-status");
const publicDetail = byId("public-detail");
const publicPrevious = byId("public-prev");
const publicNext = byId("public-next");
const leagueForm = byId("league-form");
const editorTools = byId("editor-tools");
const editorGuild = byId("editor-guild");
const editorKind = byId("editor-kind");
const editorStatus = byId("admin-status");
const editorForm = byId("editor-form");
const editorSlug = byId("editor-slug");
const editorTitle = byId("editor-title");
const editorState = byId("editor-state");
const editorBody = byId("editor-body");
const editorSave = byId("editor-save");
const editorNew = byId("editor-new");
const editorPrevious = byId("editor-prev");
const editorNext = byId("editor-next");

const publicRoutes = {
  timeline: "/api/public/arpg/timeline",
  games: "/api/public/arpg/games",
  news: "/api/public/arpg/news",
  streams: "/api/public/arpg/streams",
  posts: "/api/public/cms/posts",
  knowledge: "/api/v1/knowledge/pages",
  pob: "/api/public/pob-builds",
  meta: "/api/public/poe2/meta",
  economy: "/api/public/poe2/meta/economy",
  mods: "/api/public/poe2/mods",
  affixes: "/api/public/poe2/affixes",
  currencies: "/api/public/poe2/currencies",
  omens: "/api/public/poe2/omens",
  builds: "/api/public/poe2/builds",
};

let publicOffset = 0;
let publicGeneration = 0;
let publicDetailGeneration = 0;
let submittedLeague = "";
let csrf;
let editorOffset = 0;
let editorGeneration = 0;
let selectionGeneration = 0;
let savedRevision = null;
let selectedSeason = null;

async function requestJson(path, options = {}) {
  const response = await fetch(path, { ...options, credentials: "same-origin", cache: "no-store" });
  if (!response.ok) {
    const problem = await response.json().catch(() => null);
    throw new Error(problem?.error || problem?.message || `Błąd HTTP ${response.status}.`);
  }
  return response.status === 201 || response.status === 204 ? null : response.json();
}

function element(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}

function action(label, handler) {
  const button = element("button", label);
  button.type = "button";
  button.className = "case-action-btn";
  button.addEventListener("click", handler);
  return button;
}

function pagePath(base, offset, extra = {}) {
  const params = new URLSearchParams({ limit: pageSize, offset, ...extra });
  return `${base}?${params}`;
}

function formatDate(value) {
  if (!value) return "";
  const time = new Date(value);
  return Number.isNaN(time.getTime()) ? "" : time.toLocaleString("pl-PL");
}

function safeNewsLink(url, title) {
  try {
    const parsed = new URL(url);
    if (parsed.protocol === "https:" && !parsed.username && !parsed.password) {
      const link = element("a", title);
      link.href = parsed.href;
      link.rel = "noreferrer";
      return link;
    }
  } catch {
    // Invalid historic URLs stay plain text.
  }
  return element("span", title);
}

async function loadPublic() {
  const view = publicView.value;
  const generation = ++publicGeneration;
  publicDetailGeneration++;
  publicResults.replaceChildren();
  publicDetail.replaceChildren();
  publicPrevious.disabled = true;
  publicNext.disabled = true;
  leagueForm.hidden = view !== "economy";
  if (view === "economy" && !submittedLeague) {
    publicStatus.textContent = "Wybierz ligę.";
    return;
  }
  publicStatus.textContent = "Ładowanie…";
  try {
    const extra = view === "economy" ? { league: submittedLeague } : {};
    const rows = await requestJson(pagePath(publicRoutes[view], publicOffset, extra));
    if (generation !== publicGeneration) return;
    for (const row of rows) {
      const item = document.createElement("li");
      const title = row.title || row.name || row.provider || row.key;
      if (view === "posts" || view === "knowledge" || view === "pob") {
        item.append(action(title, () => showPublicDetail(view, row)));
      } else if (view === "news") {
        item.append(safeNewsLink(row.url, title));
      } else {
        item.append(element("strong", row.game_name ? `${row.game_name} · ${title}` : title));
      }
      const date = formatDate(row.starts_at || row.published_at || row.sampled_at);
      const annotation = [row.league, row.price, date].filter((value) => value !== undefined && value !== "").join(" · ");
      if (annotation) item.append(element("span", annotation));
      publicResults.append(item);
    }
    publicPrevious.disabled = publicOffset === 0;
    publicNext.disabled = rows.length < pageSize || publicOffset >= 10000;
    publicStatus.textContent = rows.length ? "" : "Brak wyników.";
  } catch (error) {
    if (generation === publicGeneration) publicStatus.textContent = error.message;
  }
}

async function showPublicDetail(view, row) {
  const generation = ++publicDetailGeneration;
  publicDetail.replaceChildren(element("p", "Ładowanie…"));
  try {
    if (view === "pob") {
      const base = `/api/public/pob-hub/builds/${encodeURIComponent(row.id)}/versions`;
      const versions = await requestJson(pagePath(base, 0));
      if (generation !== publicDetailGeneration) return;
      publicDetail.replaceChildren(element("h3", row.title));
      const code = element("pre", "");
      for (const version of versions) {
        publicDetail.append(action(`Wersja ${version.version}`, async () => {
          const requested = ++publicDetailGeneration;
          code.textContent = "Ładowanie…";
          try {
            const detail = await requestJson(`${base}/${encodeURIComponent(version.version)}`);
            if (requested === publicDetailGeneration) code.textContent = detail.build_code;
          } catch (error) {
            if (requested === publicDetailGeneration) code.textContent = error.message;
          }
        }));
      }
      publicDetail.append(code);
      return;
    }
    const detail = await requestJson(`${publicRoutes[view]}/${encodeURIComponent(row.slug)}`);
    if (generation !== publicDetailGeneration) return;
    publicDetail.replaceChildren(element("h3", detail.title), element("pre", detail.body));
  } catch (error) {
    if (generation === publicDetailGeneration) publicDetail.replaceChildren(element("p", error.message));
  }
}

function adminBase() {
  return `/api/guilds/${encodeURIComponent(editorGuild.value)}/portal/${editorKind.value.split("/").map(encodeURIComponent).join("/")}`;
}

function showEditorFields(season) {
  byId("editor-slug-label").textContent = season ? "Klucz gry" : "Slug";
  byId("editor-state-field").hidden = season;
  byId("editor-body-field").hidden = season;
  byId("editor-start-field").hidden = !season;
  byId("editor-end-field").hidden = !season;
}

function fillSeason(row) {
  selectionGeneration++;
  editorForm.hidden = false;
  editorForm.reset();
  showEditorFields(true);
  selectedSeason = row;
  editorSlug.readOnly = false;
  editorSlug.value = row?.game_key || "";
  editorTitle.value = row?.name || "";
  byId("editor-start").value = row?.starts_at ?? "";
  byId("editor-end").value = row?.ends_at ?? "";
  editorStatus.textContent = "";
  editorSave.disabled = false;
}

function fillEditor(entry) {
  editorForm.hidden = false;
  editorForm.reset();
  showEditorFields(false);
  editorSlug.value = entry?.slug || "";
  editorSlug.readOnly = Boolean(entry);
  editorTitle.value = entry?.title || "";
  editorBody.value = entry?.body || "";
  editorState.value = entry?.status || "draft";
  savedRevision = entry?.updated_at || null;
  editorSave.disabled = Boolean(entry?.body_truncated);
  if (entry?.body_truncated) {
    editorStatus.textContent = "Ten wpis przekracza limit edytora. Zapis jest niedostępny.";
  }
}

async function editEntry(row) {
  const selection = ++selectionGeneration;
  const base = adminBase();
  editorForm.hidden = true;
  editorStatus.textContent = "Ładowanie wpisu…";
  try {
    const entry = await requestJson(`${base}/${encodeURIComponent(row.slug)}`);
    if (selection !== selectionGeneration || base !== adminBase()) return;
    editorStatus.textContent = "";
    fillEditor(entry);
  } catch (error) {
    if (selection === selectionGeneration) editorStatus.textContent = error.message;
  }
}

async function loadEditorList(success) {
  const generation = ++editorGeneration;
  const base = adminBase();
  const readOnly = editorKind.value.startsWith("operations/");
  const seasons = editorKind.value === "timeline/seasons";
  editorNew.hidden = readOnly;
  const results = byId("editor-results");
  results.replaceChildren();
  editorPrevious.disabled = true;
  editorNext.disabled = true;
  editorStatus.textContent = success || "Ładowanie listy…";
  try {
    const entries = await requestJson(pagePath(base, editorOffset));
    if (generation !== editorGeneration || base !== adminBase()) return;
    for (const entry of entries) {
      const item = document.createElement("li");
      if (readOnly) {
        item.append(element("pre", JSON.stringify(entry, null, 2)));
      } else if (seasons) {
        const description = `${entry.game_name} · ${entry.name}`;
        item.append(action(description, () => fillSeason(entry)), element("span", formatDate(entry.starts_at)));
      } else {
        item.append(action(entry.title, () => editEntry(entry)), element("span", entry.status));
      }
      results.append(item);
    }
    editorPrevious.disabled = editorOffset === 0;
    editorNext.disabled = entries.length < pageSize || editorOffset >= 10000;
    editorStatus.textContent = success || (entries.length ? "" : "Brak treści.");
  } catch (error) {
    if (generation === editorGeneration) editorStatus.textContent = error.message;
  }
}

async function initEditor() {
  try {
    const session = await requestJson("/api/session");
    byId("editor-login").hidden = true;
    const guilds = session.guilds.filter((guild) => {
      if (typeof guild.permissions !== "string" || !/^\d+$/.test(guild.permissions)) return false;
      return (BigInt(guild.permissions) & 40n) !== 0n;
    });
    if (guilds.length === 0) {
      editorStatus.textContent = "Twoje konto nie zarządza żadnym serwerem.";
      return;
    }
    csrf = session.csrf_token;
    for (const guild of guilds) {
      const option = element("option", guild.name);
      option.value = guild.id;
      editorGuild.append(option);
    }
    editorTools.hidden = false;
    await loadEditorList();
  } catch {
    editorStatus.textContent = "Zaloguj się, aby zarządzać treścią serwera.";
  }
}

function seasonSave(base) {
  const values = {
    game_key: editorSlug.value,
    name: editorTitle.value,
    starts_at: byId("editor-start").value.trim() || null,
    ends_at: byId("editor-end").value.trim() || null,
  };
  if (!selectedSeason) return [base, "POST", values];
  const { game_key, name, starts_at, ends_at, id } = selectedSeason;
  return [`${base}/${encodeURIComponent(id)}`, "PUT", {
    season: values,
    expected: { game_key, name, starts_at, ends_at },
  }];
}

editorForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  if (editorForm.hidden || editorSave.disabled) return;
  const selection = selectionGeneration;
  const base = adminBase();
  const seasons = editorKind.value === "timeline/seasons";
  const [url, method, values] = seasons ? seasonSave(base) : [
    `${base}/${encodeURIComponent(editorSlug.value)}`, "PUT", {
      title: editorTitle.value,
      body: editorBody.value,
      status: editorState.value,
      expected_updated_at: savedRevision,
    },
  ];
  editorSave.disabled = true;
  editorStatus.textContent = "Zapisywanie…";
  const applies = () => selection === selectionGeneration && base === adminBase();
  try {
    const entry = await requestJson(url, {
      method,
      headers: { "content-type": "application/json", "x-csrf-token": csrf },
      body: JSON.stringify(values),
    });
    if (!applies()) return;
    if (seasons) {
      editorForm.hidden = true;
    } else {
      fillEditor(entry);
    }
    await loadEditorList("Zapisano.");
  } catch (error) {
    if (applies()) editorStatus.textContent = error.message;
  } finally {
    if (applies()) editorSave.disabled = false;
  }
});

publicView.addEventListener("change", () => { publicOffset = 0; loadPublic(); });
leagueForm.addEventListener("submit", (event) => {
  event.preventDefault();
  submittedLeague = byId("league").value.trim();
  publicOffset = 0;
  loadPublic();
});
publicPrevious.addEventListener("click", () => { publicOffset -= pageSize; loadPublic(); });
publicNext.addEventListener("click", () => { publicOffset += pageSize; loadPublic(); });
for (const select of [editorGuild, editorKind]) {
  select.addEventListener("change", () => {
    selectionGeneration++;
    editorForm.hidden = true;
    editorOffset = 0;
    loadEditorList();
  });
}
editorNew.addEventListener("click", () => {
  selectionGeneration++;
  editorStatus.textContent = "";
  if (editorKind.value === "timeline/seasons") {
    fillSeason(null);
  } else {
    fillEditor(null);
  }
  editorSlug.focus();
});
editorPrevious.addEventListener("click", () => { editorOffset -= pageSize; loadEditorList(); });
editorNext.addEventListener("click", () => { editorOffset += pageSize; loadEditorList(); });

loadPublic();
initEditor();
