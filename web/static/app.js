const ui = {
  loginView: document.querySelector("#login-view"),
  dashboardView: document.querySelector("#dashboard-view"),
  account: document.querySelector("#account"),
  accountName: document.querySelector("#account-name"),
  accountId: document.querySelector("#account-id"),
  guildSelect: document.querySelector("#guild-select"),
  modules: document.querySelector("#modules"),
  moduleCount: document.querySelector("#module-count"),
  saveStatus: document.querySelector("#save-status"),
  logoutButton: document.querySelector("#logout-button"),
  template: document.querySelector("#module-template"),
  navModules: document.querySelector("#nav-modules"),
  navModeration: document.querySelector("#nav-moderation"),
  navAudit: document.querySelector("#nav-audit"),
  navAnalytics: document.querySelector("#nav-analytics"),
  viewModules: document.querySelector("#view-modules"),
  viewModeration: document.querySelector("#view-moderation"),
  viewAudit: document.querySelector("#view-audit"),
  viewAnalytics: document.querySelector("#view-analytics"),
  casesList: document.querySelector("#cases-list"),
  auditList: document.querySelector("#audit-list"),
  toastContainer: document.querySelector("#toast-container"),
  kpiActiveModules: document.querySelector("#kpi-active-modules"),
  kpiModulesHint: document.querySelector("#kpi-modules-hint"),
  kpiTotalCases: document.querySelector("#kpi-total-cases"),
  kpiAuditEvents: document.querySelector("#kpi-audit-events"),
  kpiBotStatus: document.querySelector("#kpi-bot-status"),
  kpiUptime: document.querySelector("#kpi-uptime"),
  voidDialog: document.querySelector("#void-dialog"),
  voidForm: document.querySelector("#void-form"),
  voidReasonInput: document.querySelector("#void-reason-input"),
  voidCancelBtn: document.querySelector("#void-cancel-btn"),
  analyticsHealthDonut: document.querySelector("#analytics-health-donut"),
  analyticsRequestsSparkline: document.querySelector("#analytics-requests-sparkline"),
  analyticsDetails: document.querySelector("#analytics-details"),
};

const state = {
  session: null,
  guildId: null,
  generationId: 0,
  guildAbortController: null,
  activeTab: "modules",
  modulesData: [],
  analyticsTimer: null,
  eventSource: null,
  requestHistory: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  lastRequestsTotal: null,
  lastRequestsTimestamp: null,
  editingModuleId: null,
  casesOffset: 0,
  auditOffset: 0,
  pendingVoidCase: null,
};

const dateFmt = new Intl.DateTimeFormat("pl-PL", {
  dateStyle: "short",
  timeStyle: "short",
});

function formatDate(value) {
  if (!value) return "teraz";
  try {
    return dateFmt.format(new Date(value));
  } catch {
    return String(value);
  }
}

function escapeHtml(str) {
  if (str == null) return "";
  return String(str)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#039;");
}

function showToast(message, type = "info", duration = 4000) {
  if (!ui.toastContainer) return;
  const toast = document.createElement("div");
  toast.className = `toast toast-${type}`;
  toast.textContent = message;
  ui.toastContainer.append(toast);

  setTimeout(() => {
    toast.style.opacity = "0";
    toast.style.transform = "translateY(10px) scale(0.95)";
    setTimeout(() => toast.remove(), 250);
  }, duration);
}

function setStatus(message, kind) {
  if (!ui.saveStatus) return;
  ui.saveStatus.textContent = message;
  ui.saveStatus.className = kind;
  if (kind === "error") {
    showToast(message, "error");
  } else if (kind === "success") {
    showToast(message, "success");
  }
}

function clearStatus() {
  if (!ui.saveStatus) return;
  ui.saveStatus.textContent = "";
  ui.saveStatus.className = "";
}

async function request(path, options = {}) {
  const headers = new Headers(options.headers || {});
  if (options.body && !headers.has("content-type")) {
    headers.set("content-type", "application/json");
  }
  if (state.session && options.method && options.method !== "GET") {
    headers.set("x-csrf-token", state.session.csrf_token);
  }

  let signal = options.signal;
  if (!signal) {
    signal = typeof AbortSignal.timeout === "function" ? AbortSignal.timeout(10000) : undefined;
  } else if (typeof AbortSignal.any === "function" && typeof AbortSignal.timeout === "function") {
    try {
      signal = AbortSignal.any([options.signal, AbortSignal.timeout(10000)]);
    } catch {
      signal = options.signal;
    }
  }

  const response = await fetch(path, {
    credentials: "same-origin",
    ...options,
    signal,
    headers,
  });

  if (response.status === 204) {
    return null;
  }

  const body = await response.json().catch(() => ({}));
  if (!response.ok) {
    let msg = body.error || `Błąd HTTP ${response.status}`;
    if (Array.isArray(body.details) && body.details.length > 0) {
      msg += `: ${body.details.join("; ")}`;
    }
    throw new Error(msg);
  }
  return body;
}

async function boot() {
  setupTabs();
  setupVoidDialog();
  try {
    state.session = await request("/api/session");
    showDashboard();
  } catch {
    showLogin();
  }
}

function setupTabs() {
  const tabs = [
    { el: ui.navModules, tab: "modules" },
    { el: ui.navModeration, tab: "moderation" },
    { el: ui.navAudit, tab: "audit" },
    { el: ui.navAnalytics, tab: "analytics" },
  ];

  for (const { el, tab } of tabs) {
    el?.addEventListener("click", (e) => {
      e.preventDefault();
      switchTab(tab);
    });
  }
}

function switchTab(tab) {
  state.activeTab = tab;

  const tabDefs = [
    { nav: ui.navModules, view: ui.viewModules, name: "modules" },
    { nav: ui.navModeration, view: ui.viewModeration, name: "moderation" },
    { nav: ui.navAudit, view: ui.viewAudit, name: "audit" },
    { nav: ui.navAnalytics, view: ui.viewAnalytics, name: "analytics" },
  ];

  for (const t of tabDefs) {
    const isCurrent = t.name === tab;
    t.nav?.classList.toggle("active", isCurrent);
    t.nav?.setAttribute("aria-selected", isCurrent ? "true" : "false");
    t.view?.classList.toggle("hidden", !isCurrent);
  }

  if (state.analyticsTimer) {
    clearInterval(state.analyticsTimer);
    state.analyticsTimer = null;
  }

  if (state.guildId) {
    if (tab === "modules") loadModules();
    else if (tab === "moderation") loadCases();
    else if (tab === "audit") loadAudit();
    else if (tab === "analytics") {
      loadAnalytics();
      state.analyticsTimer = setInterval(loadAnalytics, 5000);
    }
  }

  updateKpis();
}

function showLogin() {
  if (state.eventSource) {
    state.eventSource.close();
    state.eventSource = null;
  }
  state.session = null;
  ui.loginView?.classList.remove("hidden");
  ui.dashboardView?.classList.add("hidden");
  ui.account?.classList.add("hidden");
  ui.logoutButton?.classList.add("hidden");
}

function initRealtimeStream() {
  if (state.eventSource) {
    state.eventSource.close();
    state.eventSource = null;
  }
  if (!state.guildId) return;

  try {
    const sse = new EventSource(`/api/guilds/${encodeURIComponent(state.guildId)}/events`);
    state.eventSource = sse;

    sse.addEventListener("connected", () => {
      console.log("Realtime SSE połączony dla serwera:", state.guildId);
      if (state.activeTab === "audit") {
        loadAudit();
      }
      updateKpis();
    });

    sse.addEventListener("case_updated", () => {
      showToast("Moderation case updated", "info", 3000);
      if (state.activeTab === "moderation") {
        loadCases();
      }
      if (state.activeTab === "audit") {
        loadAudit();
      }
      updateKpis();
    });

    sse.addEventListener("case_created", () => {
      showToast("New moderation case created", "info", 3000);
      if (state.activeTab === "moderation") {
        loadCases();
      }
      if (state.activeTab === "audit") {
        loadAudit();
      }
      updateKpis();
    });

    sse.addEventListener("module_updated", (evt) => {
      let data = {};
      try {
        data = JSON.parse(evt.data || "{}");
      } catch {}
      if (state.activeTab === "audit") {
        loadAudit();
      }
      if (state.activeTab === "modules") {
        if (data.module_id && state.editingModuleId === data.module_id) {
          showToast(`⚠️ Moduł "${data.module_id}" został zmieniony w innej sesji.`, "warning", 5000);
        } else if (data.module_id && state.editingModuleId !== data.module_id) {
          updateSingleModuleCard(data.module_id);
        } else if (!state.editingModuleId) {
          loadModules();
        }
      }
      updateKpis();
    });

    sse.addEventListener("audit_entry", () => {
      if (state.activeTab === "audit") {
        loadAudit();
      }
      updateKpis();
    });

    sse.onerror = () => {
      // EventSource automatycznie ponawia połączenie
    };
  } catch (err) {
    console.warn("Błąd inicjalizacji SSE, aktywne odpytywanie awaryjne", err);
  }
}

async function showDashboard() {
  ui.loginView?.classList.add("hidden");
  ui.dashboardView?.classList.remove("hidden");
  ui.account?.classList.remove("hidden");
  ui.logoutButton?.classList.remove("hidden");

  if (ui.accountName) {
    ui.accountName.textContent =
      state.session.user.global_name || state.session.user.username;
  }
  if (ui.accountId) {
    ui.accountId.textContent = `Discord ID: ${state.session.user.id}`;
  }

  const ADMINISTRATOR = 1n << 3n;
  const MANAGE_GUILD = 1n << 5n;
  function canManageInSelector(guild) {
    if (guild.owner) return true;
    try {
      return (BigInt(guild.permissions) & (ADMINISTRATOR | MANAGE_GUILD)) !== 0n;
    } catch {
      return false;
    }
  }

  const manageableGuilds = (state.session.guilds || []).filter(canManageInSelector);

  ui.guildSelect.replaceChildren();
  for (const guild of manageableGuilds) {
    const option = document.createElement("option");
    option.value = guild.id;
    option.textContent = guild.name;
    ui.guildSelect.append(option);
  }

  if (manageableGuilds.length === 0) {
    ui.guildSelect.disabled = true;
    state.guildId = null;
    ui.modules.replaceChildren(
      messageCard(
        "No servers",
        "Discord did not return any servers you can manage."
      )
    );
    return;
  }

  if (state.guildAbortController) {
    try { state.guildAbortController.abort(); } catch {}
  }
  state.guildAbortController = new AbortController();
  state.guildId = manageableGuilds[0].id;
  ui.guildSelect.value = state.guildId;
  initRealtimeStream();
  switchTab(state.activeTab);
  loadLiveUptime();
}

async function loadLiveUptime() {
  try {
    const live = await request("/health/live");
    if (ui.kpiBotStatus) {
      ui.kpiBotStatus.textContent = "ONLINE";
      ui.kpiBotStatus.style.color = "var(--success)";
    }
    if (ui.kpiUptime) {
      const upSec = live.uptime_seconds || 0;
      const hours = Math.floor(upSec / 3600);
      const minutes = Math.floor((upSec % 3600) / 60);
      ui.kpiUptime.textContent = `Uptime: ${hours}h ${minutes}m (v${live.version})`;
    }
  } catch {
    if (ui.kpiBotStatus) {
      ui.kpiBotStatus.textContent = "OFFLINE";
      ui.kpiBotStatus.style.color = "var(--danger)";
    }
    if (ui.kpiUptime) {
      ui.kpiUptime.textContent = "Uptime: unavailable";
    }
  }
}

async function updateKpis() {
  if (!state.guildId) return;
  const gen = state.generationId;
  const targetGuild = state.guildId;
  const signal = state.guildAbortController?.signal;

  if (state.modulesData && state.modulesData.length > 0) {
    const enabled = state.modulesData.filter((m) => m.enabled).length;
    const total = state.modulesData.length;
    if (ui.kpiActiveModules) ui.kpiActiveModules.textContent = `${enabled} / ${total}`;
    if (ui.kpiModulesHint) {
      ui.kpiModulesHint.textContent = `${total - enabled} wyłączonych`;
    }
  }

  try {
    const casesRes = await request(
      `/api/guilds/${encodeURIComponent(targetGuild)}/cases?limit=1`,
      signal ? { signal } : {}
    );
    if (gen !== state.generationId || state.guildId !== targetGuild) return;
    const total = casesRes.total !== undefined ? casesRes.total : (Array.isArray(casesRes) ? casesRes.length : 0);
    if (ui.kpiTotalCases) ui.kpiTotalCases.textContent = String(total);
  } catch (err) {
    if (err.name === "AbortError") return;
  }

  try {
    const auditRes = await request(
      `/api/guilds/${encodeURIComponent(targetGuild)}/audit?limit=1`,
      signal ? { signal } : {}
    );
    if (gen !== state.generationId || state.guildId !== targetGuild) return;
    const total = auditRes.total !== undefined ? auditRes.total : (Array.isArray(auditRes) ? auditRes.length : 0);
    if (ui.kpiAuditEvents) ui.kpiAuditEvents.textContent = String(total);
  } catch (err) {
    if (err.name === "AbortError") return;
  }

  loadLiveUptime();
}

async function updateSingleModuleCard(moduleId) {
  const gen = state.generationId;
  const targetGuild = state.guildId;
  const signal = state.guildAbortController?.signal;
  try {
    const modules = await request(
      `/api/guilds/${encodeURIComponent(targetGuild)}/modules`,
      signal ? { signal } : {}
    );
    if (gen !== state.generationId || state.guildId !== targetGuild) return;
    state.modulesData = modules;
    const updated = modules.find((m) => m.manifest.id === moduleId);
    if (updated) {
      const card = document.querySelector(`[data-module-id="${moduleId}"]`);
      if (card && state.editingModuleId !== moduleId) {
        const badge = card.querySelector(".badge");
        if (badge) {
          badge.textContent = updated.enabled ? "Włączony" : "Wyłączony";
          badge.className = `badge ${updated.enabled ? "badge-active" : "badge-inactive"}`;
        }
        const toggle = card.querySelector(".module-toggle");
        if (toggle) {
          toggle.checked = updated.enabled;
        }
      }
    }
  } catch (err) {
    if (err.name === "AbortError") return;
  }
}

async function loadModules() {
  clearStatus();
  ui.modules.replaceChildren(
    messageCard("Ładowanie konfiguracji", "Pobieranie modułów Lua z serwera...")
  );

  const gen = state.generationId;
  const targetGuild = state.guildId;
  const signal = state.guildAbortController?.signal;

  try {
    const modules = await request(
      `/api/guilds/${encodeURIComponent(targetGuild)}/modules`,
      signal ? { signal } : {}
    );
    if (gen !== state.generationId || state.guildId !== targetGuild) return;
    state.modulesData = modules;
    renderModules(modules, targetGuild);
    updateKpis();
  } catch (error) {
    if (error.name === "AbortError" || gen !== state.generationId || state.guildId !== targetGuild) return;
    ui.modules.replaceChildren(
      messageCard("Nie udało się pobrać modułów", error.message)
    );
  }
}

function renderModules(modules, targetGuild = state.guildId) {
  ui.modules.replaceChildren();
  if (ui.moduleCount) {
    ui.moduleCount.textContent = `${modules.length} ${
      modules.length === 1 ? "moduł" : "modułów"
    }`;
  }

  for (const module of modules) {
    const fragment = ui.template.content.cloneNode(true);
    const card = fragment.querySelector(".module-card");
    if (card) {
      card.dataset.moduleId = module.manifest.id;
    }
    const enabled = fragment.querySelector(".module-enabled");
    const configTextarea = fragment.querySelector(".module-config");
    const saveBtn = fragment.querySelector(".save-button");
    const formContainer = fragment.querySelector(".module-form-container");
    const jsonDetails = fragment.querySelector(".json-details");
    const modeBtns = fragment.querySelectorAll(".mode-btn");

    fragment.querySelector(".module-category").textContent =
      module.manifest.category;
    fragment.querySelector(".module-name").textContent = module.manifest.name;
    fragment.querySelector(".module-description").textContent =
      module.manifest.description;
    fragment.querySelector(".module-id").textContent = module.manifest.id;
    fragment.querySelector(
      ".module-version"
    ).textContent = `v${module.manifest.version}`;
    fragment.querySelector(".module-state").textContent = module.configured
      ? `Zmieniono: ${formatDate(module.updated_at)}`
      : "Ustawienia domyślne";

    enabled.checked = module.enabled;

    let currentConfig = JSON.parse(JSON.stringify(module.config || {}));
    configTextarea.value = JSON.stringify(currentConfig, null, 2);

    const updateFromForm = (newConfig) => {
      currentConfig = newConfig;
      configTextarea.value = JSON.stringify(currentConfig, null, 2);
    };

    const fieldErrors = new Map();
    buildSchemaForm(formContainer, module.manifest, currentConfig, updateFromForm, fieldErrors);

    for (const btn of modeBtns) {
      btn.addEventListener("click", () => {
        const error = fieldErrors.values().next().value;
        if (error) {
          setStatus(error, "error");
          return;
        }
        const mode = btn.dataset.mode;
        if (mode === "form") {
          try {
            currentConfig = parseModuleConfig(configTextarea.value);
          } catch (error) {
            setStatus(error.message, "error");
            return;
          }
          buildSchemaForm(formContainer, module.manifest, currentConfig, updateFromForm, fieldErrors);
        }
        clearStatus();
        for (const b of modeBtns) b.classList.remove("active");
        btn.classList.add("active");
        formContainer.classList.toggle("hidden", mode !== "form");
        jsonDetails?.classList.toggle("hidden", mode === "form");
      });
    }

    saveBtn.addEventListener("click", async () => {
      const error = fieldErrors.values().next().value;
      if (error) {
        setStatus(error, "error");
        return;
      }
      await saveModule(targetGuild, card, module.manifest.id, enabled, configTextarea, saveBtn);
    });

    ui.modules.append(fragment);
  }
}

function parseModuleConfig(value) {
  const config = JSON.parse(value || "{}");
  if (config === null || typeof config !== "object" || Array.isArray(config)) {
    throw new Error("Konfiguracja modułu musi być obiektem JSON.");
  }
  return config;
}

function buildSchemaForm(container, manifest, config, onUpdate, fieldErrors) {
  container.replaceChildren();
  const schema = manifest.config_schema;
  if (!schema || !schema.properties || Object.keys(schema.properties).length === 0) {
    const emptyP = document.createElement("p");
    emptyP.style.fontSize = "12px";
    emptyP.style.color = "var(--muted)";
    emptyP.textContent = "Ten moduł nie posiada dodatkowych parametrów konfiguracyjnych.";
    container.append(emptyP);
    return;
  }

  const form = document.createElement("div");
  form.className = "schema-form";

  for (const [key, prop] of Object.entries(schema.properties)) {
    const field = document.createElement("div");
    field.className = "form-field";

    const label = document.createElement("label");
    const titleText = prop.title || key;

    if (key.includes("channel") || key.includes("role") || key.includes("user")) {
      const badge = document.createElement("span");
      badge.className = "discord-badge";
      badge.textContent = key.includes("channel") ? "#" : key.includes("role") ? "@" : "👤";
      label.append(badge);
    }
    label.append(document.createTextNode(titleText));
    field.append(label);

    if (prop.description) {
      const desc = document.createElement("span");
      desc.className = "field-desc";
      desc.textContent = prop.description;
      field.append(desc);
    }

    const currentValue = config[key] !== undefined ? config[key] : prop.default;

    if (prop.type === "boolean") {
      const switchLabel = document.createElement("label");
      switchLabel.className = "switch";
      switchLabel.style.marginTop = "4px";
      const checkbox = document.createElement("input");
      checkbox.type = "checkbox";
      checkbox.checked = Boolean(currentValue);
      checkbox.addEventListener("change", () => {
        config[key] = checkbox.checked;
        onUpdate(config);
      });
      const track = document.createElement("span");
      track.className = "switch-track";
      switchLabel.append(checkbox, track);
      field.append(switchLabel);
    } else if (manifest.id === "progression" && key === "role_rewards" && prop.type === "array"
      && prop.items?.type === "object"
      && (currentValue === undefined || (Array.isArray(currentValue)
        && currentValue.every((item) => item && typeof item === "object" && !Array.isArray(item))))) {
      const arrayContainer = document.createElement("div");
      arrayContainer.className = "object-array-container";
      arrayContainer.style.display = "grid";
      arrayContainer.style.gap = "8px";
      arrayContainer.style.margin = "6px 0";

      let list = Array.isArray(currentValue) ? JSON.parse(JSON.stringify(currentValue)) : [];

      const renderRows = () => {
        arrayContainer.replaceChildren();
        list.forEach((item, idx) => {
          const row = document.createElement("div");
          row.style.display = "flex";
          row.style.gap = "8px";
          row.style.alignItems = "center";

          const levelInput = document.createElement("input");
          levelInput.type = "number";
          levelInput.className = "text-input";
          levelInput.style.width = "90px";
          levelInput.placeholder = "Poziom";
          levelInput.value = item.level !== undefined ? item.level : 1;
          levelInput.addEventListener("input", () => {
            list[idx].level = parseInt(levelInput.value, 10) || 1;
            config[key] = list;
            onUpdate(config);
          });

          const roleInput = document.createElement("input");
          roleInput.type = "text";
          roleInput.className = "text-input";
          roleInput.style.flex = "1";
          roleInput.placeholder = "ID roli (np. 123456789012345678)";
          roleInput.value = item.role_id !== undefined ? String(item.role_id) : "";
          roleInput.addEventListener("input", () => {
            list[idx].role_id = roleInput.value.trim();
            config[key] = list;
            onUpdate(config);
          });

          const delBtn = document.createElement("button");
          delBtn.type = "button";
          delBtn.className = "case-action-btn btn-danger";
          delBtn.textContent = "Usuń";
          delBtn.addEventListener("click", () => {
            list.splice(idx, 1);
            config[key] = list;
            onUpdate(config);
            renderRows();
          });

          row.append(levelInput, roleInput, delBtn);
          arrayContainer.append(row);
        });

        const addBtn = document.createElement("button");
        addBtn.type = "button";
        addBtn.className = "case-action-btn";
        addBtn.style.justifySelf = "start";
        addBtn.textContent = "+ Dodaj próg roli";
        addBtn.addEventListener("click", () => {
          const nextLevel = list.length > 0 ? (list[list.length - 1].level || 0) + 5 : 5;
          list.push({ level: nextLevel, role_id: "" });
          config[key] = list;
          onUpdate(config);
          renderRows();
        });
        arrayContainer.append(addBtn);
      };

      renderRows();
      field.append(arrayContainer);
    } else if (prop.type === "array" && prop.items && prop.items.type === "string") {
      const chipsContainer = document.createElement("div");
      chipsContainer.className = "chips-container";

      let list = Array.isArray(currentValue) ? [...currentValue] : [];

      const renderChips = () => {
        chipsContainer.replaceChildren();
        for (let idx = 0; idx < list.length; idx++) {
          const chip = document.createElement("span");
          chip.className = "tag-chip";
          chip.textContent = list[idx];

          const delBtn = document.createElement("button");
          delBtn.type = "button";
          delBtn.className = "chip-del-btn";
          delBtn.textContent = "×";
          delBtn.setAttribute("aria-label", `Usuń ${list[idx]}`);
          delBtn.addEventListener("click", (e) => {
            e.stopPropagation();
            list.splice(idx, 1);
            config[key] = list;
            onUpdate(config);
            renderChips();
          });

          chip.append(delBtn);
          chipsContainer.append(chip);
        }

        const input = document.createElement("input");
        input.type = "text";
        input.className = "chip-input";
        input.placeholder = list.length === 0 ? "Wpisz i naciśnij Enter..." : "+ Dodaj...";
        input.addEventListener("keydown", (e) => {
          if (e.key === "Enter" || e.key === ",") {
            e.preventDefault();
            const val = input.value.trim().replace(/^,+|,+$/g, "");
            if (val && !list.includes(val)) {
              list.push(val);
              config[key] = list;
              onUpdate(config);
              renderChips();
            }
          }
        });
        chipsContainer.append(input);
      };

      renderChips();
      field.append(chipsContainer);
    } else if (prop.type === "array" || prop.type === "object") {
      const editor = document.createElement("textarea");
      editor.className = "text-input schema-json-field";
      editor.rows = 5;
      editor.spellcheck = false;
      editor.setAttribute("aria-label", titleText);
      const isArray = prop.type === "array";
      const emptyValue = isArray ? [] : {};
      const defaultValue = isArray && !Array.isArray(prop.default) ? emptyValue : prop.default;
      editor.value = JSON.stringify(Object.hasOwn(config, key) ? config[key] : defaultValue ?? emptyValue, null, 2);
      const errorMessage = `${titleText}: ${isArray ? "wpisz poprawną tablicę JSON." : "wpisz poprawny obiekt JSON."}`;
      editor.addEventListener("input", () => {
        let value;
        try {
          value = JSON.parse(editor.value);
        } catch {
          value = null;
        }
        const valid = isArray
          ? Array.isArray(value)
          : value !== null && typeof value === "object" && !Array.isArray(value);
        editor.setAttribute("aria-invalid", String(!valid));
        if (!valid) {
          fieldErrors.set(key, errorMessage);
          setStatus(errorMessage, "error");
          return;
        }
        const corrected = fieldErrors.delete(key);
        if (corrected && fieldErrors.size === 0) clearStatus();
        config[key] = value;
        onUpdate(config);
      });
      field.append(editor);
    } else if (prop.enum && Array.isArray(prop.enum)) {
      const select = document.createElement("select");
      select.className = "text-input";
      for (const optVal of prop.enum) {
        const option = document.createElement("option");
        option.value = optVal;
        option.textContent = optVal;
        if (optVal === currentValue) option.selected = true;
        select.append(option);
      }
      select.addEventListener("change", () => {
        config[key] = select.value;
        onUpdate(config);
      });
      field.append(select);
    } else if (prop.type === "integer" || prop.type === "number") {
      const input = document.createElement("input");
      input.type = "number";
      input.className = "text-input";
      if (prop.minimum !== undefined) input.min = prop.minimum;
      if (prop.maximum !== undefined) input.max = prop.maximum;
      input.step = prop.type === "number" ? "0.05" : "1";
      input.value = currentValue !== undefined ? currentValue : "";
      input.addEventListener("input", () => {
        const val = prop.type === "number" ? parseFloat(input.value) : parseInt(input.value, 10);
        if (!isNaN(val)) {
          config[key] = val;
          onUpdate(config);
        }
      });
      field.append(input);
    } else {
      const input = document.createElement("input");
      input.type = "text";
      input.className = "text-input";
      input.value = currentValue !== undefined ? currentValue : "";
      input.addEventListener("input", () => {
        config[key] = input.value;
        onUpdate(config);
      });
      field.append(input);
    }

    form.append(field);
  }

  container.append(form);
}

async function saveModule(targetGuild, card, moduleId, enabled, config, button) {
  clearStatus();
  if (!targetGuild || targetGuild !== state.guildId) {
    setStatus("Nie można zapisać konfiguracji: aktywny serwer uległ zmianie.", "error");
    return;
  }
  const gen = state.generationId;
  button.disabled = true;
  button.textContent = "Zapisywanie...";

  try {
    const parsed = parseModuleConfig(config.value);
    const updated = await request(
      `/api/guilds/${encodeURIComponent(
        targetGuild
      )}/modules/${encodeURIComponent(moduleId)}`,
      {
        method: "PUT",
        body: JSON.stringify({
          enabled: enabled.checked,
          config: parsed,
        }),
      }
    );

    if (gen !== state.generationId || state.guildId !== targetGuild) {
      return;
    }

    card.querySelector(".module-state").textContent = `Zmieniono: ${formatDate(
      updated.updated_at
    )}`;
    setStatus("Zapisano pomyślnie konfigurację modułu.", "success");
    updateKpis();
  } catch (error) {
    if (gen !== state.generationId || state.guildId !== targetGuild) return;
    setStatus(error.message, "error");
  } finally {
    button.disabled = false;
    button.textContent = "Zapisz zmiany";
  }
}

async function loadCases(append = false) {
  clearStatus();
  if (!append) {
    state.casesOffset = 0;
    if (!ui.casesList.querySelector(".case-card")) {
      ui.casesList.replaceChildren(
        messageCard("Ładowanie spraw", "Pobieranie rejestru moderacji...")
      );
    }
  }

  const gen = state.generationId;
  const targetGuild = state.guildId;
  const signal = state.guildAbortController?.signal;

  try {
    const res = await request(
      `/api/guilds/${encodeURIComponent(targetGuild)}/cases?limit=25&offset=${state.casesOffset}`,
      signal ? { signal } : {}
    );
    if (gen !== state.generationId || state.guildId !== targetGuild) return;
    const items = Array.isArray(res) ? res : (res.items || []);
    const total = res.total !== undefined ? res.total : items.length;
    const nextOffset = res.next_offset !== undefined ? res.next_offset : null;

    if (ui.kpiTotalCases) ui.kpiTotalCases.textContent = String(total);
    renderCases(items, append, nextOffset, targetGuild);
  } catch (error) {
    if (error.name === "AbortError" || gen !== state.generationId || state.guildId !== targetGuild) return;
    if (!append) {
      ui.casesList.replaceChildren(
        messageCard("Błąd pobierania spraw moderacyjnych", error.message)
      );
    }
  }
}

function renderCases(cases, append = false, nextOffset = null, targetGuild = state.guildId) {
  const existingMoreBtn = ui.casesList.querySelector("#cases-load-more");
  if (existingMoreBtn) existingMoreBtn.remove();

  if (!append) {
    ui.casesList.replaceChildren();
    if (!cases || cases.length === 0) {
      ui.casesList.append(
        messageCard("Brak spraw", "Ten serwer nie ma jeszcze żadnych zarejestrowanych spraw moderacyjnych.")
      );
      return;
    }
  }

  for (const c of cases) {
    const card = document.createElement("article");
    card.className = "case-card";
    card.id = `case-card-${c.case_number}`;

    const badgeClass =
      c.status === "active"
        ? "badge-active"
        : c.status === "voided"
        ? "badge-voided"
        : "badge-expired";

    card.innerHTML = `
      <div style="display:flex; justify-content:space-between; align-items:center; margin-bottom:8px;">
        <strong>#${c.case_number} [${escapeHtml(c.kind)}]</strong>
        <div>
          <span class="case-badge ${badgeClass}">${escapeHtml(c.status)}</span>
          <button type="button" class="case-action-btn toggle-details-btn" data-case="${c.case_number}" style="margin-left:8px;">Szczegóły</button>
        </div>
      </div>
      <p style="margin:4px 0 10px 0;"><strong>Powód:</strong> <span class="case-reason-text">${escapeHtml(c.reason)}</span></p>
      <div style="display:flex; gap:16px; font-size:12px; color:var(--muted); flex-wrap:wrap; margin-bottom:8px;">
        <span>Użytkownik: <code>${escapeHtml(String(c.subject_user_id))}</code></span>
        <span>Moderator: <code>${escapeHtml(String(c.actor_user_id))}</code></span>
        <span>Punkty: <strong class="case-points-text">${c.points}</strong></span>
        <span>Poziom: ${escapeHtml(c.severity)}</span>
        <span>Utworzono: ${formatDate(c.created_at)}</span>
      </div>
      <div class="case-details-container" style="display:none; margin-top:12px; border-top:1px solid var(--border-soft); padding-top:12px;"></div>
    `;

    const toggleBtn = card.querySelector(".toggle-details-btn");
    const container = card.querySelector(".case-details-container");

    toggleBtn.addEventListener("click", async () => {
      if (container.style.display !== "none") {
        container.style.display = "none";
        toggleBtn.textContent = "Szczegóły";
        return;
      }
      toggleBtn.textContent = "Ukryj";
      container.style.display = "block";
      await loadCaseDetails(targetGuild, c.case_number, container, c);
    });

    ui.casesList.append(card);
  }

  if (nextOffset !== null) {
    const moreBtn = document.createElement("button");
    moreBtn.id = "cases-load-more";
    moreBtn.className = "case-action-btn";
    moreBtn.style.margin = "16px auto";
    moreBtn.style.display = "block";
    moreBtn.textContent = "Załaduj wcześniejsze sprawy";
    moreBtn.addEventListener("click", async () => {
      state.casesOffset = nextOffset;
      moreBtn.disabled = true;
      moreBtn.textContent = "Ładowanie...";
      await loadCases(true);
    });
    ui.casesList.append(moreBtn);
  }
}

async function loadCaseDetails(targetGuild, caseNumber, container, caseItem) {
  container.innerHTML = `<p style="font-size:13px; color:var(--muted);">Ładowanie szczegółów sprawy...</p>`;
  const gen = state.generationId;
  const signal = state.guildAbortController?.signal;
  try {
    const details = await request(
      `/api/guilds/${encodeURIComponent(targetGuild)}/cases/${caseNumber}`,
      signal ? { signal } : {}
    );
    if (gen !== state.generationId || state.guildId !== targetGuild) return;
    renderCaseDetailsContent(container, details, caseItem, targetGuild);
  } catch (error) {
    if (error.name === "AbortError" || gen !== state.generationId || state.guildId !== targetGuild) return;
    container.innerHTML = `<p style="color:var(--danger); font-size:13px;">Błąd pobierania szczegółów: ${escapeHtml(error.message)}</p>`;
  }
}

function renderCaseDetailsContent(container, details, caseItem, targetGuild = state.guildId) {
  const c = details.case;
  container.replaceChildren();

  const notesHeader = document.createElement("h4");
  notesHeader.style.margin = "8px 0";
  notesHeader.textContent = `Notatki (${details.notes.length}):`;
  container.append(notesHeader);

  const notesList = document.createElement("div");
  notesList.className = "case-notes-list";
  notesList.style.display = "grid";
  notesList.style.gap = "8px";
  notesList.style.marginBottom = "12px";

  if (details.notes.length === 0) {
    const emptyNote = document.createElement("div");
    emptyNote.style.fontSize = "13px";
    emptyNote.style.color = "var(--muted)";
    emptyNote.textContent = "Brak notatek do tej sprawy.";
    notesList.append(emptyNote);
  } else {
    for (const note of details.notes) {
      const noteEl = document.createElement("div");
      noteEl.className = "case-note-item";
      noteEl.innerHTML = `
        <div style="font-size:11px; color:var(--muted); margin-bottom:2px;">
          <span>${formatDate(note.created_at)} przez <code>${escapeHtml(String(note.author_user_id))}</code></span>
          <span style="margin-left:6px; font-style:italic;">${note.visible_to_subject ? "[Widoczna dla ukaranego]" : "[Wewnętrzna]"}</span>
        </div>
        <p style="margin:0; font-size:13px;">${escapeHtml(note.body)}</p>
      `;
      notesList.append(noteEl);
    }
  }
  container.append(notesList);

  const addNoteForm = document.createElement("form");
  addNoteForm.className = "case-add-note-form";
  addNoteForm.style.display = "flex";
  addNoteForm.style.gap = "8px";
  addNoteForm.style.alignItems = "center";
  addNoteForm.style.marginBottom = "16px";
  addNoteForm.style.flexWrap = "wrap";
  addNoteForm.innerHTML = `
    <input type="text" placeholder="Dodaj notatkę moderatorską..." class="case-note-input text-input" style="flex:1; min-width:200px;" required />
    <label style="font-size:12px; display:inline-flex; align-items:center; gap:4px; cursor:pointer;">
      <input type="checkbox" class="case-note-visible" /> Widoczna dla ukaranego
    </label>
    <button type="submit" class="case-action-btn btn-primary">Zapisz notatkę</button>
  `;

  addNoteForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (state.guildId !== targetGuild) {
      setStatus("Nie można dodać notatki: aktywny serwer uległ zmianie.", "error");
      return;
    }
    const input = addNoteForm.querySelector(".case-note-input");
    const visibleBox = addNoteForm.querySelector(".case-note-visible");
    const bodyText = input.value.trim();
    if (!bodyText) return;

    try {
      await request(`/api/guilds/${encodeURIComponent(targetGuild)}/cases/${c.case_number}/notes`, {
        method: "POST",
        body: JSON.stringify({
          body: bodyText,
          visible_to_subject: visibleBox.checked,
        }),
      });
      if (state.guildId !== targetGuild) return;
      setStatus(`Dodano notatkę do sprawy #${c.case_number}.`, "success");
      await loadCaseDetails(targetGuild, c.case_number, container, c);
    } catch (err) {
      if (state.guildId !== targetGuild) return;
      setStatus(`Błąd dodawania notatki: ${err.message}`, "error");
    }
  });
  container.append(addNoteForm);

  if (c.status === "active") {
    const actionRow = document.createElement("div");
    actionRow.style.display = "flex";
    actionRow.style.gap = "10px";
    actionRow.style.alignItems = "center";
    actionRow.style.flexWrap = "wrap";
    actionRow.style.paddingTop = "8px";
    actionRow.style.borderTop = "1px solid var(--border-soft)";

    const editBtn = document.createElement("button");
    editBtn.type = "button";
    editBtn.className = "case-action-btn";
    editBtn.textContent = "Edytuj powód i punkty";

    const voidBtn = document.createElement("button");
    voidBtn.type = "button";
    voidBtn.className = "case-action-btn btn-danger";
    voidBtn.textContent = "Unieważnij sprawę";

    actionRow.append(editBtn, voidBtn);
    container.append(actionRow);

    const editContainer = document.createElement("div");
    editContainer.style.display = "none";
    editContainer.style.marginTop = "10px";
    editContainer.innerHTML = `
      <form class="case-edit-form" style="display:flex; gap:8px; align-items:center; flex-wrap:wrap;">
        <input type="text" class="edit-reason-input text-input" value="${escapeHtml(c.reason)}" placeholder="Nowy powód..." style="flex:1; min-width:200px;" required />
        <input type="number" class="edit-points-input text-input" value="${c.points}" placeholder="Punkty" style="width:80px;" min="0" max="10000" />
        <button type="submit" class="case-action-btn btn-primary">Zapisz zmiany</button>
      </form>
    `;
    editBtn.addEventListener("click", () => {
      editContainer.style.display = editContainer.style.display === "none" ? "block" : "none";
    });

    editContainer.querySelector(".case-edit-form").addEventListener("submit", async (e) => {
      e.preventDefault();
      if (state.guildId !== targetGuild) {
        setStatus("Nie można zaktualizować sprawy: aktywny serwer uległ zmianie.", "error");
        return;
      }
      const newReason = editContainer.querySelector(".edit-reason-input").value.trim();
      const newPoints = parseInt(editContainer.querySelector(".edit-points-input").value, 10);
      try {
        await request(`/api/guilds/${encodeURIComponent(targetGuild)}/cases/${c.case_number}`, {
          method: "PATCH",
          body: JSON.stringify({
            expected_version: c.version,
            reason: newReason,
            points: isNaN(newPoints) ? c.points : newPoints,
          }),
        });
        if (state.guildId !== targetGuild) return;
        setStatus(`Zaktualizowano sprawę #${c.case_number}.`, "success");
        await loadCases();
      } catch (err) {
        if (state.guildId !== targetGuild) return;
        setStatus(`Błąd aktualizacji sprawy: ${err.message}`, "error");
      }
    });
    container.append(editContainer);

    voidBtn.addEventListener("click", () => {
      openVoidModal(c, targetGuild);
    });
  }
}

function setupVoidDialog() {
  if (!ui.voidDialog || !ui.voidForm) return;

  ui.voidCancelBtn?.addEventListener("click", () => {
    ui.voidDialog.close();
    state.pendingVoidCase = null;
  });

  ui.voidForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    const c = state.pendingVoidCase;
    if (!c) return;

    const targetGuild = c.targetGuild || state.guildId;
    if (state.guildId !== targetGuild) {
      ui.voidDialog.close();
      state.pendingVoidCase = null;
      setStatus("Nie można unieważnić sprawy: aktywny serwer uległ zmianie.", "error");
      return;
    }

    const reason = ui.voidReasonInput.value.trim();
    if (!reason) return;

    try {
      await request(`/api/guilds/${encodeURIComponent(targetGuild)}/cases/${c.case_number}/void`, {
        method: "POST",
        body: JSON.stringify({
          expected_version: c.version,
          reason,
        }),
      });
      ui.voidDialog.close();
      state.pendingVoidCase = null;
      if (state.guildId !== targetGuild) return;
      setStatus(`Sprawa #${c.case_number} została unieważniona w bazie danych (kara w Discordzie wymaga osobnego cofnięcia).`, "success");
      await loadCases();
    } catch (err) {
      if (state.guildId !== targetGuild) return;
      setStatus(`Błąd unieważnienia: ${err.message}`, "error");
    }
  });
}

function openVoidModal(caseItem, targetGuild = state.guildId) {
  state.pendingVoidCase = { ...caseItem, targetGuild };
  if (ui.voidReasonInput) ui.voidReasonInput.value = "";
  const titleEl = document.querySelector("#void-dialog-title");
  if (titleEl) {
    titleEl.textContent = `Unieważnienie sprawy #${caseItem.case_number} [${caseItem.kind}]`;
  }
  if (ui.voidDialog && typeof ui.voidDialog.showModal === "function") {
    ui.voidDialog.showModal();
  }
}

async function loadAudit(append = false) {
  clearStatus();
  if (!append) {
    state.auditOffset = 0;
    if (!ui.auditList.querySelector(".audit-table")) {
      ui.auditList.replaceChildren(
        messageCard("Ładowanie dziennika", "Pobieranie zdarzeń audytowych...")
      );
    }
  }

  const gen = state.generationId;
  const targetGuild = state.guildId;
  const signal = state.guildAbortController?.signal;

  try {
    const res = await request(
      `/api/guilds/${encodeURIComponent(targetGuild)}/audit?limit=25&offset=${state.auditOffset}`,
      signal ? { signal } : {}
    );
    if (gen !== state.generationId || state.guildId !== targetGuild) return;
    const items = Array.isArray(res) ? res : (res.items || []);
    const total = res.total !== undefined ? res.total : items.length;
    const nextOffset = res.next_offset !== undefined ? res.next_offset : null;

    if (ui.kpiAuditEvents) ui.kpiAuditEvents.textContent = String(total);
    renderAudit(items, append, nextOffset);
  } catch (error) {
    if (error.name === "AbortError" || gen !== state.generationId || state.guildId !== targetGuild) return;
    if (!append) {
      ui.auditList.replaceChildren(
        messageCard("Błąd pobierania audytu", error.message)
      );
    }
  }
}

function renderAudit(events, append = false, nextOffset = null) {
  const existingMoreBtn = ui.auditList.querySelector("#audit-load-more");
  if (existingMoreBtn) existingMoreBtn.remove();

  let tbody;
  if (!append) {
    ui.auditList.replaceChildren();
    if (!events || events.length === 0) {
      ui.auditList.append(
        messageCard("Brak wpisów", "Brak zarejestrowanych zdarzeń audytowych dla tego serwera.")
      );
      return;
    }

    const table = document.createElement("table");
    table.className = "audit-table";
    table.innerHTML = `
      <thead>
        <tr>
          <th>Data</th>
          <th>Moduł</th>
          <th>Zdarzenie</th>
          <th>Aktor</th>
          <th>Dane zdarzenia</th>
        </tr>
      </thead>
      <tbody id="audit-tbody"></tbody>
    `;
    ui.auditList.append(table);
    tbody = table.querySelector("#audit-tbody");
  } else {
    tbody = ui.auditList.querySelector("#audit-tbody");
  }

  if (tbody) {
    for (const e of events) {
      const row = document.createElement("tr");
      row.innerHTML = `
        <td style="white-space:nowrap;">${formatDate(e.created_at)}</td>
        <td><code>${escapeHtml(e.module_id)}</code></td>
        <td><strong>${escapeHtml(e.event)}</strong></td>
        <td>${e.actor_id ? `<code>${escapeHtml(e.actor_id)}</code>` : "<span style='color:var(--muted);'>System</span>"}</td>
        <td><pre style="margin:0; font-size:11px; max-width:380px; overflow-x:auto;">${escapeHtml(JSON.stringify(e.data))}</pre></td>
      `;
      tbody.append(row);
    }
  }

  if (nextOffset !== null) {
    const moreBtn = document.createElement("button");
    moreBtn.id = "audit-load-more";
    moreBtn.className = "case-action-btn";
    moreBtn.style.margin = "16px auto";
    moreBtn.style.display = "block";
    moreBtn.textContent = "Załaduj wcześniejsze wpisy audytu";
    moreBtn.addEventListener("click", async () => {
      state.auditOffset = nextOffset;
      moreBtn.disabled = true;
      moreBtn.textContent = "Ładowanie...";
      await loadAudit(true);
    });
    ui.auditList.append(moreBtn);
  }
}

async function loadAnalytics() {
  try {
    const res = await fetch("/health/ready", { headers: { "Accept": "application/json" } });
    const data = await res.json().catch(() => ({}));
    if (res.status === 200) {
      if (ui.kpiBotStatus) {
        ui.kpiBotStatus.textContent = "ONLINE";
        ui.kpiBotStatus.style.color = "var(--success)";
      }
      renderAnalytics(data, true);
    } else if (res.status === 503) {
      if (ui.kpiBotStatus) {
        ui.kpiBotStatus.textContent = "DEGRADED";
        ui.kpiBotStatus.style.color = "var(--warning)";
      }
      renderAnalytics(data, false);
    } else {
      throw new Error(`HTTP ${res.status}`);
    }
  } catch (err) {
    if (ui.kpiBotStatus) {
      ui.kpiBotStatus.textContent = "OFFLINE";
      ui.kpiBotStatus.style.color = "var(--danger)";
    }
    renderAnalyticsNetworkError(err);
  }
}

function renderAnalytics(readyData, isHealthy = true) {
  const checks = readyData.checks || readyData.subsystems || {};
  const entries = Object.entries(checks);
  const okCount = entries.filter(([_, v]) => String(v).startsWith("ok") || v === true).length;
  const totalCount = Math.max(1, entries.length);
  const ratio = isHealthy && okCount > 0 ? okCount / totalCount : 0;

  if (ui.analyticsHealthDonut) {
    const size = 160;
    const stroke = 18;
    const radius = (size - stroke) / 2;
    const circ = 2 * Math.PI * radius;
    const offset = circ * (1 - ratio);
    const strokeColor = ratio > 0.8 ? "var(--success)" : ratio > 0.4 ? "var(--warning)" : "var(--danger)";

    ui.analyticsHealthDonut.innerHTML = `
      <svg width="${size}" height="${size}" viewBox="0 0 ${size} ${size}">
        <circle cx="${size/2}" cy="${size/2}" r="${radius}" fill="none" stroke="var(--border-soft)" stroke-width="${stroke}" />
        <circle cx="${size/2}" cy="${size/2}" r="${radius}" fill="none" stroke="${strokeColor}" stroke-width="${stroke}"
          stroke-dasharray="${circ}" stroke-dashoffset="${offset}" stroke-linecap="round"
          transform="rotate(-90 ${size/2} ${size/2})" style="transition: stroke-dashoffset .4s ease;" />
        <text x="50%" y="48%" text-anchor="middle" dominant-baseline="central" fill="var(--text)" font-size="22" font-weight="800">
          ${Math.round(ratio * 100)}%
        </text>
        <text x="50%" y="64%" text-anchor="middle" dominant-baseline="central" fill="var(--muted)" font-size="11">
          ${okCount}/${totalCount} OK
        </text>
      </svg>
    `;
  }

  const currentTotal =
    typeof readyData.dashboard_requests_total === "number"
      ? readyData.dashboard_requests_total
      : null;

  const now = Date.now();
  if (currentTotal !== null) {
    if (state.lastRequestsTotal !== null && state.lastRequestsTimestamp !== null && currentTotal >= state.lastRequestsTotal) {
      const elapsedSeconds = (now - state.lastRequestsTimestamp) / 1000;
      if (elapsedSeconds > 0 && elapsedSeconds < 60) {
        const rps = Number(((currentTotal - state.lastRequestsTotal) / elapsedSeconds).toFixed(2));
        state.requestHistory.shift();
        state.requestHistory.push(rps);
      } else {
        state.requestHistory.shift();
        state.requestHistory.push(0);
      }
    } else {
      state.requestHistory = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    }
    state.lastRequestsTotal = currentTotal;
    state.lastRequestsTimestamp = now;
  }

  if (ui.analyticsRequestsSparkline) {
    const width = 280;
    const height = 90;
    const max = Math.max(...state.requestHistory, 5);
    const step = width / (state.requestHistory.length - 1);

    const points = state.requestHistory.map((val, idx) => {
      const x = idx * step;
      const y = height - (val / max) * (height - 20) - 10;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    }).join(" ");

    ui.analyticsRequestsSparkline.innerHTML = `
      <svg width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" style="overflow:visible;">
        <polyline fill="none" stroke="var(--accent)" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" points="${points}" />
        ${state.requestHistory.map((val, idx) => {
          const x = idx * step;
          const y = height - (val / max) * (height - 20) - 10;
          return `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="3" fill="var(--accent-strong)" />`;
        }).join("")}
      </svg>
      <div style="display:flex; justify-content:space-between; font-size:11px; color:var(--muted); margin-top:6px;">
        <span>Ostatnie próbki</span>
        <span>Maks: <strong>${max} żądań/s</strong></span>
      </div>
    `;
  }

  if (ui.analyticsDetails) {
    const table = document.createElement("table");
    table.className = "audit-table";
    table.innerHTML = `
      <thead>
        <tr>
          <th>Podsystem</th>
          <th>Status</th>
          <th>Opis / Szczegóły</th>
        </tr>
      </thead>
      <tbody>
        ${entries.map(([sub, status]) => {
          const isOk = String(status).startsWith("ok");
          return `
            <tr>
              <td><strong>${escapeHtml(sub)}</strong></td>
              <td><span class="case-badge ${isOk ? 'badge-active' : 'badge-voided'}">${isOk ? 'SPRAWNY' : 'BŁĄD'}</span></td>
              <td><code>${escapeHtml(String(status))}</code></td>
            </tr>
          `;
        }).join("")}
      </tbody>
    `;
    ui.analyticsDetails.replaceChildren(table);
  }
}

function renderAnalyticsNetworkError(err) {
  if (ui.analyticsHealthDonut) {
    const size = 160;
    const stroke = 18;
    const radius = (size - stroke) / 2;
    ui.analyticsHealthDonut.innerHTML = `
      <svg width="${size}" height="${size}" viewBox="0 0 ${size} ${size}">
        <circle cx="${size/2}" cy="${size/2}" r="${radius}" fill="none" stroke="var(--border-soft)" stroke-width="${stroke}" />
        <text x="50%" y="48%" text-anchor="middle" dominant-baseline="central" fill="var(--danger)" font-size="20" font-weight="800">
          Błąd
        </text>
        <text x="50%" y="64%" text-anchor="middle" dominant-baseline="central" fill="var(--muted)" font-size="11">
          Brak sieci
        </text>
      </svg>
    `;
  }
  if (ui.analyticsDetails) {
    ui.analyticsDetails.innerHTML = `<p style="padding:16px; color:var(--danger);">Błąd połączenia sieciowego z botem: ${escapeHtml(err.message)}</p>`;
  }
}

function messageCard(title, body) {
  const article = document.createElement("article");
  article.className = "module-card";
  const heading = document.createElement("h2");
  heading.className = "module-name";
  heading.textContent = title;
  const paragraph = document.createElement("p");
  paragraph.className = "module-description";
  paragraph.textContent = body;
  article.append(heading, paragraph);
  return article;
}

ui.guildSelect?.addEventListener("change", async (event) => {
  state.generationId++;
  if (state.guildAbortController) {
    try {
      state.guildAbortController.abort();
    } catch {}
  }
  state.guildAbortController = new AbortController();

  if (ui.voidDialog && typeof ui.voidDialog.close === "function") {
    try { ui.voidDialog.close(); } catch {}
  }
  state.pendingVoidCase = null;
  state.modulesData = [];
  state.casesOffset = 0;
  state.auditOffset = 0;
  state.editingModuleId = null;

  ui.modules?.replaceChildren();
  ui.casesList?.replaceChildren();
  ui.auditList?.replaceChildren();

  if (ui.kpiActiveModules) ui.kpiActiveModules.textContent = "-";
  if (ui.kpiModulesHint) ui.kpiModulesHint.textContent = "";
  if (ui.kpiTotalCases) ui.kpiTotalCases.textContent = "-";
  if (ui.kpiAuditEvents) ui.kpiAuditEvents.textContent = "-";

  state.guildId = event.target.value;
  initRealtimeStream();
  switchTab(state.activeTab);
});

ui.logoutButton?.addEventListener("click", async () => {
  try {
    await request("/api/logout", { method: "POST" });
    showLogin();
  } catch {
    showToast("Nie udało się unieważnić sesji. Spróbuj ponownie.", "error");
  }
});

boot();
