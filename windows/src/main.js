// Popover UI. All schedule logic and wording come from Rust (src-tauri/src/view.rs) as a ready
// view model; this file only draws it, like PopoverView.swift on macOS.
// Without Tauri (screenshot tooling) it renders window.SVITLO_PREVIEW read-only.

const tauri = window.__TAURI__;
const invoke = (cmd, args) => (tauri ? tauri.core.invoke(cmd, args) : Promise.reject(new Error("no tauri")));
const app = document.getElementById("app");

let view = null;
let editing = false;
let showTomorrow = new URLSearchParams(location.search).has("tomorrow");

// Address form state (see AddressForm in AddressSetupView.swift).
const form = { city: "", street: "", house: "", group: "" };
let streets = {}; // city → [street]
let houses = {}; // house → ["GPV5.1", …]
let housesKey = "";
let loading = false;
let lookupFailed = false;

// Static labels in English; everything else comes translated from Rust (view.language).
const EN = {
  "Немає даних на зараз": "No data for now",
  "Завантажую графік ДТЕК…": "Loading the DTEK schedule…",
  "Натисніть ↻, щоб завантажити графік.": "Press ↻ to load the schedule.",
  "Минуло поточного проміжку": "Elapsed in current period",
  "Прогноз за тижневим графіком: ДТЕК ще не опублікував точний": "Forecast from the weekly plan: DTEK hasn't published the exact schedule yet",
  "Є світло": "On",
  "Немає": "Off",
  "Можливо": "Possible",
  "Графіка на цей день ще немає": "No schedule for this day yet",
  "День": "Day",
  "Сьогодні": "Today",
  "Завтра": "Tomorrow",
  "Змінити адресу": "Change address",
  "За 15 і 5 хв до відключення та коли ДТЕК змінює графік": "15 and 5 min before an outage and when DTEK changes the schedule",
  "Сповіщення": "Notifications",
  "Запускати «Світло» при вході в систему": "Start Svitlo when you log in",
  "Автозапуск": "Launch at login",
  "Не вдалося оновити": "Update failed",
  "Оновити графік": "Refresh schedule",
  "Вийти": "Quit",
  "Вкажіть адресу": "Enter your address",
  "Світло показуватиме графік відключень ДТЕК Київських регіональних електромереж для цієї адреси.": "Svitlo will show the DTEK Kyiv Regional Grids outage schedule for this address.",
  "Населений пункт": "Settlement",
  "напр. м. Бровари": "e.g. м. Бровари",
  "Вулиця": "Street",
  "напр. вул. Київська": "e.g. вул. Київська",
  "Будинок": "House",
  "напр. 12": "e.g. 12",
  "Група (черга)": "Group (queue)",
  "напр. 5.1": "e.g. 5.1",
  "Скасувати": "Cancel",
  "Зберегти": "Save",
  "Визначено автоматично за даними ДТЕК.": "Detected automatically from DTEK data.",
  "ДТЕК вказує для будинку кілька груп. Виберіть свою.": "DTEK lists several groups for this house. Pick yours.",
  "Завантажую адреси з сайту ДТЕК…": "Loading addresses from DTEK…",
  "Не вдалося завантажити підказки з сайту ДТЕК. Введіть адресу вручну.": "Couldn't load suggestions from DTEK. Enter the address manually.",
  "Підказки:": "Suggestions:",
  "Групу видно на": "Your group is shown on",
  "після введення адреси.": "after you enter the address."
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
      <div class="status-next">${v.isRefreshing ? t("Завантажую графік ДТЕК…") : t("Натисніть ↻, щоб завантажити графік.")}</div></div></div>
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
  const grid = day
    ? `${day.isForecast ? `<div class="caption">ⓘ ${t("Прогноз за тижневим графіком: ДТЕК ще не опублікував точний")}</div>` : ""}
       <div class="grid">${day.hours
         .map(
           (h) => `<div class="hour"><div class="halves">${h.slots
             .map((s) => `<div class="slot ${s.status}${s.isNow ? " now" : ""}" role="img" aria-label="${esc(s.label)}"></div>`)
             .join("")}</div><div class="caption2 mono" aria-hidden="true">${h.label}</div></div>`,
         )
         .join("")}</div>
       <div class="legend caption2"><span><i class="slot on"></i>${t("Є світло")}</span><span><i class="slot off"></i>${t("Немає")}</span><span><i class="slot possible"></i>${t("Можливо")}</span></div>`
    : `<div class="empty">${t("Графіка на цей день ще немає")}</div>`;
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
        <label class="switch" title="${t("За 15 і 5 хв до відключення та коли ДТЕК змінює графік")}"><input type="checkbox" data-toggle="notifications" ${v.notifications ? "checked" : ""}/>${t("Сповіщення")}</label>
        <span class="spacer"></span>
        <label class="switch" title="${t("Запускати «Світло» при вході в систему")}"><input type="checkbox" data-toggle="autostart" ${v.autostart ? "checked" : ""}/>${t("Автозапуск")}</label>
      </div>
      ${v.settingsNote ? `<div class="caption2 warning" style="margin-top:6px">${esc(v.settingsNote)}</div>` : ""}
    </div>
    <div class="row" style="padding:0 4px">
      <div class="caption2" style="flex:1">
        ${v.siteUpdate ? `<div>${esc(v.siteUpdate)}</div>` : ""}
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

/** Up to 6 options containing `query`, shortest first; none once the field matches an option exactly. */
function suggestions(query, options) {
  const q = query.trim().toLowerCase();
  if (!q || options.includes(query)) return [];
  return options
    .filter((o) => o.toLowerCase().includes(q))
    .sort((a, b) => a.length - b.length || (a < b ? -1 : a > b ? 1 : 0))
    .slice(0, 6);
}
const houseGroups = () => (houses[form.house] ?? []).map((g) => g.replace(/^GPV/, ""));
const isValidGroup = (g) => /^\d{1,2}\.\d{1,2}$/.test(g);
const isComplete = () => form.city.trim() && form.street.trim() && form.house.trim() && isValidGroup(form.group.trim());

function setupPane() {
  const field = (name, title, prompt) => `<div class="field">
      <label class="caption" for="f-${name}">${title}</label>
      <input id="f-${name}" data-field="${name}" placeholder="${prompt}" value="${esc(form[name])}" autocomplete="off" spellcheck="false"/>
      <div class="suggestions" data-for="${name}" aria-label="${t("Підказки:")} ${title}"></div>
    </div>`;
  return `
    <div><div class="row"><h1>${t("Вкажіть адресу")}</h1><span class="spacer"></span><button class="btn" data-action="lang" title="${view?.language === "en" ? "Українською" : "Switch to English"}">${view?.language === "en" ? "UA" : "EN"}</button></div>
      <div class="caption" style="margin-top:4px">${t("Світло показуватиме графік відключень ДТЕК Київських регіональних електромереж для цієї адреси.")}</div></div>
    <section class="card fields">
      ${field("city", t("Населений пункт"), t("напр. м. Бровари"))}
      ${field("street", t("Вулиця"), t("напр. вул. Київська"))}
      ${field("house", t("Будинок"), t("напр. 12"))}
      <div class="field">
        <label class="caption" for="f-group">${t("Група (черга)")}</label>
        <div class="group-row"><input id="f-group" data-field="group" placeholder="${t("напр. 5.1")}" value="${esc(form.group)}" autocomplete="off"/><span id="group-choices" class="row" style="gap:6px"></span></div>
        <div class="caption2" id="group-hint"></div>
      </div>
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
  const lists = {
    city: suggestions(form.city, Object.keys(streets)),
    street: suggestions(form.street, streets[form.city] ?? []),
    house: suggestions(form.house, Object.keys(houses)),
  };
  for (const [name, options] of Object.entries(lists)) {
    const box = app.querySelector(`.suggestions[data-for="${name}"]`);
    if (box) box.innerHTML = options.map((o) => `<button data-pick="${name}" data-value="${esc(o)}">${esc(o)}</button>`).join("");
  }
  const groups = houseGroups();
  const choices = app.querySelector("#group-choices");
  if (choices) choices.innerHTML = groups.length > 1 ? groups.map((g) => `<button class="btn" data-group="${esc(g)}">${esc(g)}</button>`).join("") : "";
  const hint = app.querySelector("#group-hint");
  if (hint) {
    hint.innerHTML =
      groups.length === 1 ? t("Визначено автоматично за даними ДТЕК.")
      : groups.length > 1 ? t("ДТЕК вказує для будинку кілька груп. Виберіть свою.")
      : `${t("Групу видно на")} <a href="https://www.dtek-krem.com.ua/ua/shutdowns" target="_blank" rel="noreferrer">dtek-krem.com.ua/ua/shutdowns</a> ${t("після введення адреси.")}`;
  }
  const status = app.querySelector("#lookup-status");
  if (status) {
    status.innerHTML = loading ? t("Завантажую адреси з сайту ДТЕК…")
      : lookupFailed ? `<span class="warning">${t("Не вдалося завантажити підказки з сайту ДТЕК. Введіть адресу вручну.")}</span>` : "";
  }
  const save = app.querySelector('[data-action="save"]');
  if (save) save.disabled = !isComplete();
  fit();
}

function setInput(name, value) {
  form[name] = value;
  const input = app.querySelector(`[data-field="${name}"]`);
  if (input && input.value !== value) input.value = value;
}

function autoGroup() {
  const groups = houseGroups();
  if (groups.length === 1) setInput("group", groups[0]);
}

async function loadStreets() {
  if (Object.keys(streets).length || !tauri) return;
  loading = true; updateForm();
  try { streets = await invoke("lookup_streets"); } catch { lookupFailed = true; }
  loading = false; updateForm();
}

async function loadHouses() {
  const key = form.city + "\n" + form.street;
  if (key === housesKey || !(streets[form.city] ?? []).includes(form.street)) return;
  loading = true; updateForm();
  try {
    houses = await invoke("lookup_houses", { city: form.city, street: form.street });
    housesKey = key;
    autoGroup();
  } catch { lookupFailed = true; }
  loading = false; updateForm();
}

// MARK: - Rendering and events

function render() {
  if (!view) return;
  const setup = !view.settings || editing;
  document.documentElement.lang = view.language ?? "uk";
  app.innerHTML = setup ? setupPane() : schedulePane(view);
  if (setup) { updateForm(); loadStreets(); }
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
    setInput(t.dataset.pick, t.dataset.value);
    if (t.dataset.pick === "house") autoGroup();
    updateForm();
    if (t.dataset.pick !== "house") loadHouses();
    return;
  }
  if (t.dataset.group) { setInput("group", t.dataset.group); updateForm(); return; }
  switch (t.dataset.action) {
    case "edit":
      Object.assign(form, view.settings);
      editing = true; render(); loadHouses(); break;
    case "cancel": editing = false; render(); break;
    case "save":
      if (!isComplete()) return;
      try {
        await invoke("change_address", { settings: { city: form.city.trim(), street: form.street.trim(), house: form.house.trim(), group: form.group.trim() } });
        editing = false;
        view = await invoke("get_view"); render();
      } catch (err) { alert(err); }
      break;
    case "lang":
      await invoke("set_language", { lang: view.language === "en" ? "uk" : "en" });
      view = await invoke("get_view"); render(); // the "view" event skips re-rendering the open form
      break;
    case "refresh": invoke("refresh"); break;
    case "quit": invoke("quit"); break;
  }
});

app.addEventListener("input", (e) => {
  const name = e.target.dataset.field;
  if (!name) return;
  form[name] = e.target.value;
  if (name === "house") autoGroup();
  updateForm();
  if (name === "city" || name === "street") loadHouses();
});

app.addEventListener("change", (e) => {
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
  invoke("get_view").then((v) => { view = v; render(); });
} else if (window.SVITLO_PREVIEW) {
  view = window.SVITLO_PREVIEW;
  render();
}
