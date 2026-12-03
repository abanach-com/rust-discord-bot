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
const brandingForm = byId("branding-form");
const brandingSave = byId("branding-save");
const blessingForm = byId("blessing-form");
const blessingSave = byId("blessing-save");
const revisionSection = byId("editor-revisions");
const revisionResults = byId("editor-history-results");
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
  tiers: "/api/public/poe2/tiers",
  recipes: "/api/public/poe2/recipes",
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
let selectedBlessing = null;
let brandingRevision = null;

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
      if (view === "posts" || view === "knowledge" || view === "pob" || view === "games") {
        item.append(action(title, () => showPublicDetail(view, row)));
      } else if (view === "news") {
        item.append(safeNewsLink(row.url, title));
      } else {
        item.append(element("strong", row.game_name ? `${row.game_name} · ${title}` : title));
      }
      const date = formatDate(row.starts_at || row.published_at || row.sampled_at);
      const annotation = [row.league, row.price, date].filter((value) => value !== undefined && value !== "").join(" · ");
      if (annotation) item.append(element("span", annotation));
      if (view === "tiers") {
        item.append(element("span", `Próg ${row.tier} · poziom przedmiotu ${row.minimum_item_level}`));
      }
      const reference = view === "recipes" ? { ingredients: row.ingredients, result: row.result } : row.stats;
      if (reference) {
        const details = document.createElement("details");
        details.append(element("summary", "Szczegóły"), element("pre", JSON.stringify(reference, null, 2)));
        item.append(details);
      }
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
    if (view === "games") {
      const slug = encodeURIComponent(row.game_key);
      const data = await requestJson(`/api/public/arpg/games/${slug}/steam-players?days=7&points=24`);
      if (generation !== publicDetailGeneration) return;
      publicDetail.replaceChildren(element("h3", `${data.name} · Steam`));
      if (!data.data.length) {
        publicDetail.append(element("p", "Brak próbek."));
        return;
      }
      publicDetail.append(element("p", `Ostatni odczyt: ${data.current_players}`));
      const samples = document.createElement("ul");
      for (const sample of data.data) {
        samples.append(element("li", `${formatDate(sample.at)} · ${sample.players}`));
      }
      publicDetail.append(samples);
      return;
    }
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
  const guild = encodeURIComponent(editorGuild.value);
  const kind = editorKind.value.split("/").map(encodeURIComponent).join("/");
  const resource = kind === "daily-blessing/messages" ? kind : `portal/${kind}`;
  return `/api/guilds/${guild}/${resource}`;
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
  revisionSection.hidden = true;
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
  revisionSection.hidden = !entry;
  revisionResults.replaceChildren();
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
  revisionSection.hidden = true;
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
  const blessings = editorKind.value === "daily-blessing/messages";
  editorNew.hidden = readOnly || editorKind.value === "site-settings";
  const results = byId("editor-results");
  results.replaceChildren();
  editorPrevious.disabled = true;
  editorNext.disabled = true;
  editorStatus.textContent = success || "Ładowanie listy…";
  try {
    if (editorKind.value === "site-settings") {
      const current = await requestJson(base);
      if (generation !== editorGeneration || base !== adminBase()) return;
      fillBranding(current);
      editorStatus.textContent = success || "";
      return;
    }
    const entries = await requestJson(pagePath(base, editorOffset));
    if (generation !== editorGeneration || base !== adminBase()) return;
    for (const entry of entries) {
      const item = document.createElement("li");
      if (readOnly) {
        item.append(element("pre", JSON.stringify(entry, null, 2)));
      } else if (blessings) {
        const label = entry.body.length > 120 ? `${entry.body.slice(0, 120)}…` : entry.body;
        item.append(action(label, () => fillBlessing(entry)), element("span", entry.enabled ? "Aktywna" : "Wyłączona"));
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

function fillBranding(current) {
  brandingRevision = current.updated_at;
  for (const field of ["brand_name", "brand_label", "portal_title", "portal_subtitle"]) {
    brandingForm.elements.namedItem(field).value = current[field] || "";
  }
  brandingForm.hidden = false;
  brandingSave.disabled = false;
}

async function loadBranding() {
  try {
    const current = await requestJson("/api/cms/site-settings");
    const title = current.portal_title || current.brand_name;
    byId("portal-title").textContent = title || "Portal";
    const subtitle = current.portal_subtitle || current.brand_label;
    byId("portal-subtitle").textContent = subtitle;
    byId("portal-subtitle").hidden = !subtitle;
  } catch {
    // A portal without optional branding keeps its default heading.
  }
}

brandingForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  if (brandingForm.hidden || brandingSave.disabled) return;
  const selection = selectionGeneration;
  const branding = Object.fromEntries(new FormData(brandingForm));
  brandingSave.disabled = true;
  try {
    const saved = await requestJson(adminBase(), {
      method: "PUT",
      headers: { "content-type": "application/json", "x-csrf-token": csrf },
      body: JSON.stringify({ branding, expected_updated_at: brandingRevision }),
    });
    if (selection !== selectionGeneration) return;
    fillBranding(saved);
    editorStatus.textContent = "Zapisano ustawienia portalu.";
    loadBranding();
  } catch (error) {
    if (selection === selectionGeneration) editorStatus.textContent = error.message;
  } finally {
    if (selection === selectionGeneration) brandingSave.disabled = false;
  }
});

function fillBlessing(entry) {
  selectionGeneration++;
  selectedBlessing = entry;
  blessingForm.reset();
  blessingForm.hidden = false;
  byId("blessing-body").value = entry?.body || "";
  byId("blessing-enabled").checked = Boolean(entry?.enabled);
  blessingSave.disabled = Boolean(entry?.body_truncated);
  editorStatus.textContent = entry?.body_truncated ? "Wiadomość przekracza limit edytora." : "";
}

blessingForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  if (blessingForm.hidden || blessingSave.disabled) return;
  const entry = selectedBlessing;
  const selection = selectionGeneration;
  const base = adminBase();
  const message = {
    body: byId("blessing-body").value,
    enabled: byId("blessing-enabled").checked,
  };

  blessingSave.disabled = true;
  try {
    await requestJson(entry ? `${base}/${encodeURIComponent(entry.id)}` : base, {
      method: entry ? "PUT" : "POST",
      headers: { "content-type": "application/json", "x-csrf-token": csrf },
      body: JSON.stringify(entry ? { message, expected: { body: entry.body, enabled: entry.enabled } } : message),
    });
    if (selection !== selectionGeneration) return;
    blessingForm.hidden = true;
    await loadEditorList("Zapisano wiadomość.");
  } catch (error) {
    if (selection === selectionGeneration) editorStatus.textContent = error.message;
  } finally {
    if (selection === selectionGeneration) blessingSave.disabled = false;
  }
});

function revisionContext() {
  const path = `${adminBase()}/${encodeURIComponent(editorSlug.value)}/revisions`;
  return { path, selection: selectionGeneration, expected: savedRevision };
}

function revisionContextIsCurrent(context) {
  return context.selection === selectionGeneration && context.expected === savedRevision;
}

async function restoreRevision(context, revision) {
  if (!revisionContextIsCurrent(context)) return;
  editorStatus.textContent = "Przywracanie…";
  try {
    const restored = await requestJson(`${context.path}/${revision}/restore`, {
      method: "POST",
      headers: { "content-type": "application/json", "x-csrf-token": csrf },
      body: JSON.stringify({ expected_updated_at: context.expected }),
    });
    if (!revisionContextIsCurrent(context)) return;
    fillEditor(restored);
    await loadEditorList("Przywrócono jako szkic.");
  } catch (error) {
    if (revisionContextIsCurrent(context)) editorStatus.textContent = error.message;
  }
}

async function loadRevisions(offset = 0) {
  const context = revisionContext();
  revisionResults.replaceChildren();
  editorStatus.textContent = "Ładowanie wersji…";
  try {
    const entries = await requestJson(pagePath(context.path, offset));
    if (!revisionContextIsCurrent(context)) return;
    for (const entry of entries) {
      const row = element("li", `${entry.title} · ${formatDate(entry.created_at)}`);
      row.append(action(`Przywróć wersję ${entry.revision} jako szkic`, () => restoreRevision(context, entry.revision)));
      revisionResults.append(row);
    }
    if (offset > 0) revisionResults.append(action("Poprzednie wersje", () => loadRevisions(offset - pageSize)));
    if (entries.length === pageSize && offset < 10000) {
      revisionResults.append(action("Starsze wersje", () => loadRevisions(offset + pageSize)));
    }
    editorStatus.textContent = entries.length ? "" : "Brak wersji.";
  } catch (error) {
    if (revisionContextIsCurrent(context)) editorStatus.textContent = error.message;
  }
}

byId("editor-history").addEventListener("click", () => loadRevisions());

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
    revisionSection.hidden = true;
    blessingForm.hidden = true;
    brandingForm.hidden = true;
    editorOffset = 0;
    loadEditorList();
  });
}
editorNew.addEventListener("click", () => {
  selectionGeneration++;
  editorStatus.textContent = "";
  if (editorKind.value === "daily-blessing/messages") {
    fillBlessing(null);
    byId("blessing-body").focus();
    return;
  }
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
loadBranding();
initEditor();
