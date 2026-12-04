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
const wikiEditorGrantForm = byId("wiki-editor-grant-form");
const wikiEditorUserId = byId("wiki-editor-user-id");
const brandingForm = byId("branding-form");
const brandingSave = byId("branding-save");
const blessingForm = byId("blessing-form");
const blessingSave = byId("blessing-save");
const revisionSection = byId("editor-revisions");
const revisionResults = byId("editor-history-results");
const editorSlug = byId("editor-slug");
const editorTitle = byId("editor-title");
const publishButton = byId("editor-publish");
const unpublishButton = byId("editor-unpublish");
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
let draftRevision = null;
let draftChanged = false;
let selectedSeason = null;
let selectedBlessing = null;
let brandingRevision = null;

async function request(path, options = {}) {
  const response = await fetch(path, { ...options, credentials: "same-origin", cache: "no-store" });
  if (!response.ok) {
    const problem = await response.json().catch(() => null);
    throw new Error(problem?.error || problem?.message || `Błąd HTTP ${response.status}.`);
  }
  return response;
}

async function requestJson(path, options) {
  const response = await request(path, options);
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
  byId("editor-publication").hidden = season;
  editorSave.textContent = season ? "Zapisz" : "Zapisz szkic";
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
  draftRevision = entry?.draft_revision;
  draftChanged = false;
  byId("editor-publication").hidden = !entry;
  byId("editor-publication-status").textContent = entry?.published_revision
    ? `Publiczna rewizja: ${entry.published_revision}.` : "Ten wpis nie jest publiczny.";
  publishButton.hidden = !entry?.can_publish || !draftRevision || draftRevision === entry.published_revision;
  publishButton.disabled = false;
  publishButton.textContent = `Zatwierdź i opublikuj rewizję ${draftRevision ?? ""}`;
  unpublishButton.hidden = !entry?.can_publish || !entry.published_revision;
  unpublishButton.disabled = false;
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
  const editorGrants = editorKind.value === "knowledge-editors";
  const seasons = editorKind.value === "timeline/seasons";
  const blessings = editorKind.value === "daily-blessing/messages";
  editorNew.hidden = true;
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
    editorNew.hidden = readOnly || editorGrants;
    wikiEditorGrantForm.hidden = !editorGrants;
    for (const entry of entries) {
      const item = document.createElement("li");
      if (readOnly) {
        item.append(element("pre", JSON.stringify(entry, null, 2)));
      } else if (editorGrants) {
        const revoke = action("Cofnij dostęp", () => changeWikiEditorGrant(base, "DELETE", entry.user_id, revoke, entry.source_grant));
        revoke.setAttribute("aria-label", `Cofnij dostęp użytkownika ${entry.user_id}`);
        item.append(element("strong", entry.user_id), element("span", formatDate(entry.granted_at)));
        if (entry.source_grant) item.append(element("span", "Z importu Noctisa"));
        item.append(revoke);
      } else if (blessings) {
        const label = entry.body.length > 120 ? `${entry.body.slice(0, 120)}…` : entry.body;
        item.append(action(label, () => fillBlessing(entry)), element("span", entry.enabled ? "Aktywna" : "Wyłączona"));
      } else if (seasons) {
        const description = `${entry.game_name} · ${entry.name}`;
        item.append(action(description, () => fillSeason(entry)), element("span", formatDate(entry.starts_at)));
      } else {
        item.append(action(entry.title, () => editEntry(entry)));
        if (entry.source_game_slug && entry.source_key) {
          item.append(element("span", `${entry.source_game_slug} · ${entry.source_key}`));
        }
        item.append(element("span", entry.status));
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

async function changeWikiEditorGrant(base, method, userId, button, imported = false) {
  if (base !== adminBase() || wikiEditorGrantForm.hidden || button.disabled) return;
  if (imported && !window.confirm("Cofnięcie tego dostępu zamknie możliwość ponownego importu Noctisa. Cofnąć dostęp?")) return;
  const selection = selectionGeneration;
  const grant = method === "POST";
  const headers = { "x-csrf-token": csrf };
  const options = { method, headers };
  let path = base;
  if (grant) {
    headers["content-type"] = "application/json";
    options.body = JSON.stringify({ user_id: userId });
  } else {
    path += `/${encodeURIComponent(userId)}`;
    if (imported) path += "?confirm_import_seal=true";
  }

  button.disabled = true;
  try {
    await request(path, options);
    if (selection !== selectionGeneration) return;
    if (grant) {
      wikiEditorGrantForm.reset();
      editorOffset = 0;
    }
    await loadEditorList(grant ? "Nadano dostęp do edycji wiki." : "Cofnięto dostęp do edycji wiki.");
  } catch (error) {
    if (selection === selectionGeneration) editorStatus.textContent = error.message;
  } finally {
    button.disabled = false;
  }
}

wikiEditorGrantForm.addEventListener("submit", (event) => {
  event.preventDefault();
  const button = wikiEditorGrantForm.querySelector("button");
  changeWikiEditorGrant(adminBase(), "POST", wikiEditorUserId.value, button);
});

function refreshEditorKinds() {
  const manager = editorGuild.selectedOptions[0]?.dataset.manager === "true";
  for (const option of editorKind.options) {
    option.hidden = option.disabled = !manager && option.value !== "knowledge";
  }
  if (editorKind.selectedOptions[0]?.disabled) editorKind.value = "knowledge";
}

async function initEditor() {
  try {
    const session = await requestJson("/api/session");
    byId("editor-login").hidden = true;
    byId("account-login").hidden = true;
    csrf = session.csrf_token;
    loadAccount();
    for (const guild of session.guilds) {
      const option = element("option", guild.name);
      option.value = guild.id;
      const permissions = typeof guild.permissions === "string" && /^\d+$/.test(guild.permissions)
        ? BigInt(guild.permissions) : 0n;
      option.dataset.manager = String(guild.owner === true || (permissions & 40n) !== 0n);
      editorGuild.append(option);
    }
    if (session.guilds.length === 0) {
      editorStatus.textContent = "Twoje konto nie należy do żadnego serwera.";
      return;
    }
    editorTools.hidden = false;
    refreshEditorKinds();
    await loadEditorList();
  } catch {
    editorStatus.textContent = "Zaloguj się, aby otworzyć redakcję.";
  }
}

async function loadAccount() {
  const status = byId("account-status");
  try {
    const { data } = await requestJson("/api/account/privacy");
    const rows = [];
    if (data.profile) rows.push(["Profil Noctis", data.profile.global_name || data.profile.username || "Zapisany profil"]);
    if (data.daily_blessing) rows.push(["Daily Blessing", String(data.daily_blessing.times_blessed)]);
    byId("account-summary").replaceChildren(
      ...rows.flatMap(([label, value]) => [element("dt", label), element("dd", value)]),
    );
    byId("account-tools").hidden = false;
    status.textContent = "";
  } catch (error) {
    status.textContent = error.message;
  }
}

async function downloadPrivateFile(button, path, filename) {
  const status = byId("account-status");
  button.disabled = true;
  try {
    const response = await request(path, {
      method: "POST",
      headers: { "x-csrf-token": csrf },
    });
    const blob = await response.blob();
    const link = document.createElement("a");
    const url = URL.createObjectURL(blob);
    link.href = url;
    link.download = filename;
    status.textContent = "";
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 0);
  } catch (error) {
    status.textContent = error.message;
  } finally {
    button.disabled = false;
  }
}

byId("account-export").addEventListener("click", (event) =>
  downloadPrivateFile(event.currentTarget, "/api/account/privacy/export", "account-data.json"));

let fileCursor = null;
byId("account-files").addEventListener("click", async (event) => {
  const button = event.currentTarget;
  const list = byId("account-file-list");
  const status = byId("account-status");
  button.disabled = true;
  try {
    const query = fileCursor ? `?after=${encodeURIComponent(fileCursor)}` : "";
    const { files, next } = await requestJson(`/api/account/privacy/attachments${query}`);
    if (!fileCursor) list.replaceChildren();
    for (const file of files) {
      const item = document.createElement("li");
      const path = `/api/account/privacy/attachments/${encodeURIComponent(file.guild_id)}/${encodeURIComponent(file.attachment_id)}`;
      const download = action(file.filename, () =>
        downloadPrivateFile(download, path, `attachment-${file.attachment_id}.bin`));
      item.append(download);
      list.append(item);
    }
    fileCursor = next;
    list.hidden = list.childElementCount === 0;
    status.textContent = list.hidden ? "Brak dostępnych załączników." : "";
    button.textContent = next ? "Pokaż kolejne załączniki" : "Odśwież listę załączników";
  } catch (error) {
    status.textContent = error.message;
  } finally {
    button.disabled = false;
  }
});

byId("account-erase").addEventListener("submit", async (event) => {
  event.preventDefault();
  const confirm = byId("account-confirm");
  if (!confirm.checked || event.submitter?.disabled) return;
  const button = event.currentTarget.querySelector("button");
  const status = byId("account-status");
  button.disabled = true;
  try {
    const result = await requestJson("/api/account/privacy/delete", {
      method: "POST",
      headers: { "content-type": "application/json", "x-csrf-token": csrf },
      body: JSON.stringify({ confirm: true }),
    });
    confirm.checked = false;
    await loadAccount();
    status.textContent = `Zmienione rekordy: ${result.affected_records}.`;
  } catch (error) {
    status.textContent = error.message;
  } finally {
    button.disabled = false;
  }
});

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
  if (draftChanged) {
    editorStatus.textContent = "Zapisz bieżące zmiany przed przywróceniem wersji.";
    return;
  }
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

function revisionPreview(context, entry) {
  const details = document.createElement("details");
  const labels = [`Wersja ${entry.revision}`, entry.title, formatDate(entry.created_at)];
  if (entry.is_draft) labels.push("Szkic");
  if (entry.is_published) labels.push("Publiczna");
  if (entry.is_source_publication) labels.push("Publikacja w Noctisie");
  details.append(element("summary", labels.filter(Boolean).join(" · ")));

  const preview = document.createElement("div");
  details.append(preview);
  async function loadPreview() {
    if (!details.open || preview.hasChildNodes() || !revisionContextIsCurrent(context)) return;
    preview.append(element("p", "Ładowanie podglądu…"));
    try {
      const revision = await requestJson(`${context.path}/${entry.revision}`);
      if (!revisionContextIsCurrent(context) || !details.isConnected) return;
      preview.replaceChildren(element("pre", revision.body));
      if (revision.can_restore) {
        preview.append(action("Przywróć jako szkic", () => restoreRevision(context, entry.revision)));
      } else {
        preview.append(element("p", "Ta wersja przekracza limit edytora."));
      }
    } catch (error) {
      if (!revisionContextIsCurrent(context) || !details.isConnected) return;
      preview.replaceChildren(element("p", error.message), action("Spróbuj ponownie", () => {
        preview.replaceChildren();
        loadPreview();
      }));
    }
  }
  details.addEventListener("toggle", loadPreview);
  return details;
}

async function loadRevisions(offset = 0) {
  const context = revisionContext();
  revisionResults.replaceChildren();
  editorStatus.textContent = "Ładowanie wersji…";
  try {
    const entries = await requestJson(pagePath(context.path, offset));
    if (!revisionContextIsCurrent(context)) return;
    for (const entry of entries) {
      const row = document.createElement("li");
      row.append(revisionPreview(context, entry));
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

for (const field of [editorTitle, editorBody]) {
  field.addEventListener("input", () => {
    draftChanged = true;
    publishButton.disabled = true;
    unpublishButton.disabled = true;
  });
}

async function changePublication(publish) {
  if (draftChanged) return;
  const context = revisionContext();
  const path = publish
    ? `${context.path}/${draftRevision}/publish`
    : `${adminBase()}/${encodeURIComponent(editorSlug.value)}/unpublish`;
  publishButton.disabled = true;
  unpublishButton.disabled = true;
  try {
    const entry = await requestJson(path, {
      method: "POST",
      headers: { "content-type": "application/json", "x-csrf-token": csrf },
      body: JSON.stringify({ expected_updated_at: context.expected }),
    });
    if (!revisionContextIsCurrent(context)) return;
    fillEditor(entry);
    await loadEditorList(publish ? "Opublikowano rewizję." : "Wycofano publikację.");
    await loadPublic();
  } catch (error) {
    if (revisionContextIsCurrent(context)) editorStatus.textContent = error.message;
  } finally {
    if (revisionContextIsCurrent(context)) {
      publishButton.disabled = draftChanged;
      unpublishButton.disabled = draftChanged;
    }
  }
}

publishButton.addEventListener("click", () => changePublication(true));
unpublishButton.addEventListener("click", () => changePublication(false));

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
    wikiEditorGrantForm.hidden = true;
    wikiEditorGrantForm.reset();
    revisionSection.hidden = true;
    blessingForm.hidden = true;
    brandingForm.hidden = true;
    refreshEditorKinds();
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
