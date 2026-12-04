// Popover UI. All schedule logic and wording come from Rust (src-tauri/src/view.rs) as a ready
// view model; this file only draws it, like PopoverView.swift on macOS.
// Without Tauri (screenshot tooling) it renders window.SVITLO_PREVIEW read-only.

const tauri = window.__TAURI__;
const invoke = (cmd, args) => (tauri ? tauri.core.invoke(cmd, args) : Promise.reject(new Error("no tauri")));
const app = document.getElementById("app");

let view = null;
let editing = false;
let showTomorrow = new URLSearchParams(location.search).has("tomorrow");

// Address form state (see AddressForm in AddressSetupView.swift): the region, what was typed at
// each lookup step of its source, the picked options and the source's options to suggest from.
let regions = []; // from Rust: [{id, name, source, city, steps: [{kind, title, minQuery}], groups, needsIds}]
const form = { region: "", texts: [], picked: [], group: "", options: {}, houseGroups: [] };
let loading = 0;
let lookupFailed = false;
const timers = {};

// Static labels in English; everything else comes translated from Rust (view.language).
const EN = {
  "Немає даних на зараз": "No data for now",
  "Минуло поточного проміжку": "Elapsed in current period",
  "Прогноз за тижневим графіком: точний ще не опубліковано": "Forecast from the weekly plan: the exact schedule isn't published yet",
  "Є світло": "On",
  "Немає": "Off",
  "Можливо": "Possible",
  "День": "Day",
  "Сьогодні": "Today",
  "Завтра": "Tomorrow",
  "Змінити адресу": "Change address",
  "За 15 і 5 хв до відключення та коли змінюється графік": "15 and 5 min before an outage and when the schedule changes",
  "Сповіщення": "Notifications",
  "Запускати «Світло» при вході в систему": "Start Svitlo when you log in",
  "Автозапуск": "Launch at login",
  "Не вдалося оновити": "Update failed",
  "Оновити графік": "Refresh schedule",
  "Вийти": "Quit",
  "Вкажіть адресу": "Enter your address",
  "Світло показуватиме графік відключень для цієї адреси.": "Svitlo will show the outage schedule for this address.",
  "Область": "Region",
  "Виберіть…": "Choose…",
  "Джерело:": "Source:",
  "почніть вводити назву": "start typing the name",
  "Група (черга)": "Group (queue)",
  "напр. 5.1": "e.g. 5.1",
  "Скасувати": "Cancel",
  "Зберегти": "Save",
  "Визначено автоматично за даними джерела.": "Detected automatically from the source.",
  "Джерело вказує для будинку кілька груп. Виберіть свою.": "The source lists several groups for this house. Pick yours.",
  "Це джерело не шукає за адресою: виберіть свою групу.": "This source has no address search: pick your group.",
  "Група визначиться після вибору будинку.": "The group is filled in once you pick the house.",
  "Шукаю адреси в джерелі…": "Looking up addresses…",
  "Не вдалося завантажити підказки. Введіть адресу й групу вручну.": "Couldn't load suggestions. Enter the address and group manually.",
  "Підказки:": "Suggestions:"
};
const t = (s) => (view?.language === "en" ? EN[s] ?? s : s);

const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

// MARK: - Icons (own drawings; the same bolt as the app icon)

const BOLT = "M24.8 2.4 8.8 22.4h10l-4 15.2 17.2-21.2h-10l5.2-14z";
function icon(kind) {
  const color = { on: "var(--on)", off: "var(--off)", possible: "var(--possible)" }[kind] ?? "var(--secondary)";
  const extra = {
    off: `<path d="M6 6 34 34" stroke="var(--bg)" stroke-width="6" stroke-linecap="round"/><path d="M6 6 34 34" stroke="${color}" stroke-width="3" stroke-linecap="round"/>`,
    possible: `<circle cx="31" cy="31" r="7.5" fill="var(--bg)"/><circle cx="31" cy="31" r="6" fill="none" stroke="${color}" stroke-width="2"/><path d="M31 27.5V31l2.5 1.5" stroke="${color}" stroke-width="2" fill="none" stroke-linecap="round"/>`,
    none: `<path d="M31 24 38 37H24z" fill="var(--warning)"/><path d="M31 28.5v4" stroke="#fff" stroke-width="1.8" stroke-linecap="round"/>`,
  }[kind] ?? "";
  return `<svg class="status-icon" viewBox="0 0 40 40" aria-hidden="true"><path d="${BOLT}" fill="${color}"/>${extra}</svg>`;
}
const refreshIcon = `<svg width="15" height="15" viewBox="0 0 16 16" aria-hidden="true"><path d="M13.5 8a5.5 5.5 0 1 1-1.6-3.9" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><path d="M12.5 1.5v3.2H9.3" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>`;

// MARK: - Schedule pane

function statusCard(v) {
  const s = v.status;
  if (!s) {
    return `<section class="card status">
      <div class="row">${icon("none")}<div><div style="font-weight:600">${t("Немає даних на зараз")}</div>
      <div class="status-next">${esc(v.empty)}</div></div></div>
    </section>`;
  }
  return `<section class="card status">
    <div class="row">${icon(s.kind)}
      <div><div class="status-title">${esc(s.title)}</div><div class="status-next mono">${esc(s.next)}</div></div>
    </div>
    <div class="progress" role="progressbar" aria-label="${t("Минуло поточного проміжку")}" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${Math.round(s.progress * 100)}">
      <div style="width:${(s.progress * 100).toFixed(1)}%;background:var(--${s.kind})"></div>
    </div>
    <div class="times caption2 mono"><span>${esc(s.start)}</span><span>${esc(s.end)}</span></div>
    ${s.outageKind ? `<div class="caption">${esc(s.outageKind)}</div>` : ""}
  </section>`;
}

function dayCard(v) {
  const day = showTomorrow ? v.tomorrow : v.today;
  const grid = day && !day.message
    ? `${day.isForecast ? `<div class="caption">ⓘ ${t("Прогноз за тижневим графіком: точний ще не опубліковано")}</div>` : ""}
       <div class="grid">${day.hours
         .map(
           (h) => `<div class="hour"><div class="halves">${h.slots
             .map((s) => `<div class="slot ${s.status}${s.isNow ? " now" : ""}" role="img" aria-label="${esc(s.label)}"></div>`)
             .join("")}</div><div class="caption2 mono" aria-hidden="true">${h.label}</div></div>`,
         )
         .join("")}</div>
       <div class="legend caption2"><span><i class="slot on"></i>${t("Є світло")}</span><span><i class="slot off"></i>${t("Немає")}</span><span><i class="slot possible"></i>${t("Можливо")}</span></div>`
    : `<div class="empty">${esc(day?.message ?? v.empty)}</div>`;
  return `<section class="card day">
    <div class="segmented" role="group" aria-label="${t("День")}">
      <button data-day="0" aria-pressed="${!showTomorrow}">${t("Сьогодні")}</button>
      <button data-day="1" aria-pressed="${showTomorrow}">${t("Завтра")}</button>
    </div>
    ${grid}
  </section>`;
}

function schedulePane(v) {
  return `
    <div class="row baseline">
      <div class="caption header-text">${esc(v.header)}</div>
      <button class="link" data-action="edit">${t("Змінити адресу")}</button>
      <button class="link" data-action="lang" title="${view?.language === "en" ? "Українською" : "Switch to English"}">${view?.language === "en" ? "UA" : "EN"}</button>
    </div>
    ${v.groupWarning ? `<div class="caption warning">⚠ ${esc(v.groupWarning)}</div>` : ""}
    ${statusCard(v)}
    ${dayCard(v)}
    <div style="padding:0 4px">
      <div class="row">
        <label class="switch" title="${t("За 15 і 5 хв до відключення та коли змінюється графік")}"><input type="checkbox" data-toggle="notifications" ${v.notifications ? "checked" : ""}/>${t("Сповіщення")}</label>
        <span class="spacer"></span>
        <label class="switch" title="${t("Запускати «Світло» при вході в систему")}"><input type="checkbox" data-toggle="autostart" ${v.autostart ? "checked" : ""}/>${t("Автозапуск")}</label>
      </div>
      ${v.settingsNote ? `<div class="caption2 warning" style="margin-top:6px">${esc(v.settingsNote)}</div>` : ""}
    </div>
    <div class="row" style="padding:0 4px">
      <div class="caption2" style="flex:1">
        ${v.source ? `<div>${esc(v.source)}</div>` : ""}
        ${v.updated ? `<div class="${v.sourceStale ? "warning" : ""}">${esc(v.updated)}</div>` : ""}
        ${v.checked ? `<div class="${v.stale ? "warning" : ""}">${esc(v.checked)}</div>` : ""}
        ${v.lastError ? `<div class="warning" title="${esc(v.lastError)}">${t("Не вдалося оновити")}</div>` : ""}
      </div>
      <button class="btn icon" data-action="refresh" title="${t("Оновити графік")}" aria-label="${t("Оновити графік")}" ${v.isRefreshing ? "disabled" : ""}>
        <span class="${v.isRefreshing ? "spin" : ""}" style="display:grid">${refreshIcon}</span>
      </button>
      <button class="btn" data-action="quit">${t("Вийти")}</button>
    </div>`;
}

// MARK: - Address form

const region = () => regions.find((r) => r.id === form.region);
const steps = () => region()?.steps ?? [];

/** Up to 6 options containing `query`, shortest first; none once the field matches an option exactly. */
function suggestions(query, options) {
  const q = query.trim().toLowerCase();
  if (!q || options.includes(query)) return [];
  return options
    .filter((o) => o.toLowerCase().includes(q))
    .sort((a, b) => a.length - b.length || (a < b ? -1 : a > b ? 1 : 0))
    .slice(0, 6);
}
const stepSuggestions = (i) =>
  form.picked[i] ? [] : suggestions(form.texts[i], (form.options[i] ?? []).map((c) => c.label)).map((l) => form.options[i].find((c) => c.label === l));

/** The steps before `i` are all picked from the source's options. */
const pathReady = (i) => form.picked.slice(0, i).every(Boolean);
const isValidGroup = (g) => g.trim().length > 0 && g.trim().length <= 12;

function setRegion(id) {
  form.region = id;
  form.texts = steps().map(() => "");
  form.picked = steps().map(() => null);
  form.options = {};
  form.houseGroups = [];
  form.group = "";
  lookupFailed = false;
}

function loadSettings(s) {
  setRegion(s.region);
  steps().forEach((step, i) => {
    const text = { district: s.district, city: s.city, street: s.street, house: s.house }[step.kind] ?? "";
    form.texts[i] = text;
    form.picked[i] = s.ids.length === steps().length ? { id: s.ids[i], label: text, groups: [] } : null;
  });
  form.group = s.group;
}

/** Clears the steps after `i` (their options depend on it). */
function clearAfter(i) {
  for (let j = i + 1; j < steps().length; j++) {
    form.texts[j] = "";
    form.picked[j] = null;
    delete form.options[j];
    setInput(j, "");
  }
  form.houseGroups = [];
}

function pick(i, choice) {
  form.texts[i] = choice.label;
  form.picked[i] = choice;
  setInput(i, choice.label);
  clearAfter(i);
  sync();
}

function edit(i, text) {
  form.texts[i] = text;
  if (form.picked[i]?.label === text) return;
  form.picked[i] = null;
  clearAfter(i);
  // Typing an option in full counts as picking it.
  const exact = form.options[i]?.find((c) => c.label === text);
  if (exact) return pick(i, exact);
  if (steps()[i].minQuery > 0) {
    clearTimeout(timers[i]);
    timers[i] = setTimeout(() => loadOptions(i), 400); // let the user finish typing
  }
}

const pathOf = (i) => form.picked.slice(0, i).map((c) => ({ id: c.id, label: c.label, groups: c.groups ?? [] }));

/** Fetches the options of step `i` once its path is picked (searchable steps: once enough is typed). */
async function loadOptions(i) {
  const step = steps()[i];
  if (!step || !pathReady(i) || form.picked[i] || !tauri) return;
  const query = form.texts[i].trim();
  if (step.minQuery > 0 ? query.length < step.minQuery : form.options[i]) return;
  const key = form.region + JSON.stringify(pathOf(i)) + query;
  loading++; updateForm();
  try {
    const found = await invoke("lookup_options", { region: form.region, path: pathOf(i), query });
    if (key !== form.region + JSON.stringify(pathOf(i)) + form.texts[i].trim()) return; // stale
    form.options[i] = found;
    const exact = found.find((c) => c.label === form.texts[i]);
    if (exact) pick(i, exact);
  } catch { lookupFailed = true; }
  finally { loading--; updateForm(); }
}

/** Groups of the picked house; fills the group when there is exactly one. */
async function loadGroups() {
  const n = steps().length;
  if (!n || !pathReady(n) || form.houseGroups.length || !tauri) return;
  const key = form.region + JSON.stringify(pathOf(n));
  loading++; updateForm();
  try {
    const groups = await invoke("lookup_house_groups", { region: form.region, path: pathOf(n) });
    if (key !== form.region + JSON.stringify(pathOf(n))) return;
    form.houseGroups = groups;
    if (groups.length === 1) setGroup(groups[0]);
  } catch { lookupFailed = true; }
  finally { loading--; updateForm(); }
}

/** Loads whatever the current path makes available: the next list, or the house's groups. */
function sync() {
  steps().forEach((step, i) => { if (step.minQuery === 0) loadOptions(i); });
  loadGroups();
  updateForm();
}

function formSettings() {
  const text = (kind) => { const i = steps().findIndex((s) => s.kind === kind); return i < 0 ? "" : form.texts[i].trim(); };
  const n = steps().length;
  return {
    region: form.region,
    city: text("city") || region()?.city || "",
    street: text("street"),
    house: text("house"),
    group: form.group.trim(),
    ids: pathReady(n) ? form.picked.map((c) => c.id) : [],
    district: text("district"),
  };
}

function isComplete() {
  const r = region(), s = formSettings();
  if (!r || !isValidGroup(s.group)) return false;
  if (r.needsIds) return s.ids.length === steps().length && !!s.house;
  return !steps().length || !!s.house;
}

/** Groups to offer as buttons: the house's, or the source's whole list when there is no lookup. */
function groupChoices() {
  if (form.houseGroups.length > 1) return form.houseGroups;
  if (!steps().length || lookupFailed) return region()?.groups ?? [];
  return [];
}

function setupPane() {
  const r = region();
  const field = (step, i) => `<div class="field">
      <label class="caption" for="f-${i}">${esc(step.title)}</label>
      <input id="f-${i}" data-step="${i}" placeholder="${step.minQuery > 0 ? t("почніть вводити назву") : ""}" value="${esc(form.texts[i])}" autocomplete="off" spellcheck="false"/>
      <div class="suggestions" data-for="${i}" aria-label="${t("Підказки:")} ${esc(step.title)}"></div>
    </div>`;
  return `
    <div><div class="row"><h1>${t("Вкажіть адресу")}</h1><span class="spacer"></span><button class="btn" data-action="lang" title="${view?.language === "en" ? "Українською" : "Switch to English"}">${view?.language === "en" ? "UA" : "EN"}</button></div>
      <div class="caption" style="margin-top:4px">${t("Світло показуватиме графік відключень для цієї адреси.")}</div></div>
    <section class="card fields">
      <div class="field">
        <label class="caption" for="f-region">${t("Область")}</label>
        <select id="f-region" data-region>
          ${form.region ? "" : `<option value="" selected>${t("Виберіть…")}</option>`}
          ${regions.map((x) => `<option value="${esc(x.id)}" ${x.id === form.region ? "selected" : ""}>${esc(x.name)}</option>`).join("")}
        </select>
        ${r ? `<div class="caption2">${t("Джерело:")} ${esc(r.source)}</div>` : ""}
      </div>
      ${steps().map(field).join("")}
      ${r ? `<div class="field">
        <label class="caption" for="f-group">${t("Група (черга)")}</label>
        <div class="group-row"><input id="f-group" data-field="group" placeholder="${t("напр. 5.1")}" value="${esc(form.group)}" autocomplete="off"/></div>
        <div class="group-grid" id="group-choices"></div>
        <div class="caption2" id="group-hint"></div>
      </div>` : ""}
    </section>
    <div id="lookup-status" class="caption"></div>
    <div class="row">
      ${view?.settings ? `<button class="btn" data-action="cancel">${t("Скасувати")}</button>` : ""}
      <span class="spacer"></span>
      <button class="btn primary" data-action="save">${t("Зберегти")}</button>
    </div>`;
}

/** Updates suggestions, hints and the Save button without touching the inputs (keeps focus). */
function updateForm() {
  steps().forEach((step, i) => {
    const input = app.querySelector(`[data-step="${i}"]`);
    if (input) input.disabled = !pathReady(i) && !lookupFailed;
    const box = app.querySelector(`.suggestions[data-for="${i}"]`);
    if (box) box.innerHTML = stepSuggestions(i).map((c, j) => `<button data-pick="${i}" data-idx="${form.options[i].indexOf(c)}">${esc(c.label)}</button>`).join("");
  });
  const choices = app.querySelector("#group-choices");
  if (choices) {
    choices.innerHTML = groupChoices()
      .map((g) => `<button class="btn" data-group="${esc(g)}" aria-pressed="${form.group === g}">${esc(g)}</button>`)
      .join("");
  }
  const hint = app.querySelector("#group-hint");
  if (hint) {
    hint.textContent =
      form.houseGroups.length === 1 ? t("Визначено автоматично за даними джерела.")
      : form.houseGroups.length > 1 ? t("Джерело вказує для будинку кілька груп. Виберіть свою.")
      : !steps().length ? t("Це джерело не шукає за адресою: виберіть свою групу.")
      : t("Група визначиться після вибору будинку.");
  }
  const status = app.querySelector("#lookup-status");
  if (status) {
    status.innerHTML = loading ? t("Шукаю адреси в джерелі…")
      : lookupFailed ? `<span class="warning">${t("Не вдалося завантажити підказки. Введіть адресу й групу вручну.")}</span>` : "";
  }
  const save = app.querySelector('[data-action="save"]');
  if (save) save.disabled = !isComplete();
  fit();
}

function setInput(i, value) {
  const input = app.querySelector(`[data-step="${i}"]`);
  if (input && input.value !== value) input.value = value;
}

function setGroup(g) {
  form.group = g;
  const input = app.querySelector('[data-field="group"]');
  if (input && input.value !== g) input.value = g;
}

async function loadRegions() {
  if (tauri) regions = await invoke("regions");
}

// MARK: - Rendering and events

function render() {
  if (!view) return;
  const setup = !view.settings || editing;
  document.documentElement.lang = view.language ?? "uk";
  app.innerHTML = setup ? setupPane() : schedulePane(view);
  if (setup) sync();
  fit();
}

let lastHeight = 0;
function fit() {
  const h = Math.ceil(app.getBoundingClientRect().height);
  if (h !== lastHeight && tauri) { lastHeight = h; invoke("fit_height", { height: h }); }
}

app.addEventListener("click", async (e) => {
  const t = e.target.closest("button, a");
  if (!t) return;
  if (t.dataset.day) { showTomorrow = t.dataset.day === "1"; render(); return; }
  if (t.dataset.pick) {
    const i = Number(t.dataset.pick);
    pick(i, form.options[i][Number(t.dataset.idx)]);
    app.querySelector(`[data-step="${i + 1}"], [data-field="group"]`)?.focus();
    return;
  }
  if (t.dataset.group) { setGroup(t.dataset.group); updateForm(); return; }
  switch (t.dataset.action) {
    case "edit":
      loadSettings(view.settings);
      editing = true; render(); break;
    case "cancel": editing = false; render(); break;
    case "save":
      if (!isComplete()) return;
      try {
        await invoke("change_address", { settings: formSettings() });
        editing = false;
        view = await invoke("get_view"); render();
      } catch (err) { alert(err); }
      break;
    case "lang":
      await invoke("set_language", { lang: view.language === "en" ? "uk" : "en" });
      await loadRegions(); // names and step titles come translated
      view = await invoke("get_view"); render(); // the "view" event skips re-rendering the open form
      break;
    case "refresh": invoke("refresh"); break;
    case "quit": invoke("quit"); break;
  }
});

app.addEventListener("input", (e) => {
  if (e.target.dataset.step !== undefined) edit(Number(e.target.dataset.step), e.target.value);
  else if (e.target.dataset.field === "group") form.group = e.target.value;
  else return;
  updateForm();
});

app.addEventListener("change", (e) => {
  if (e.target.dataset.region !== undefined) {
    setRegion(e.target.value);
    render();
    app.querySelector('[data-step="0"], [data-field="group"]')?.focus();
    return;
  }
  const toggle = e.target.dataset.toggle;
  if (toggle === "notifications") invoke("set_notifications", { on: e.target.checked });
  if (toggle === "autostart") invoke("set_autostart", { on: e.target.checked });
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && (!view?.settings || editing)) app.querySelector('[data-action="save"]')?.click();
});

if (tauri) {
  // The 15-second tick and every change push a fresh view; don't rebuild the form while typing.
  tauri.event.listen("view", ({ payload }) => {
    const hadSettings = !!view?.settings;
    view = payload;
    const inForm = editing || !view.settings;
    if (!inForm || hadSettings !== !!view.settings) render();
  });
  loadRegions().then(() => invoke("get_view")).then((v) => { view = v; render(); });
} else if (window.SVITLO_PREVIEW) {
  view = window.SVITLO_PREVIEW;
  render();
}
