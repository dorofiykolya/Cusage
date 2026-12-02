const get = id => document.getElementById(id);
let detectedEmail = "", removalSequence, current, pending = false;
let language = "en", messages;
const supported = new Set(["en", "es", "pt", "it", "de", "uk", "fr"]);
function message(key) {
  return key ? messages?.[key]?.message || chrome.i18n.getMessage(key) : "";
}
function format(record) {
  const text = message(record?.key) || message("unavailable");
  if (record?.at) {
    return text + " " + new Intl.DateTimeFormat(language, {hour:"2-digit", minute:"2-digit"}).format(record.at);
  }
  return record?.detail ? text + " " + record.detail : text;
}
function status(binding) {
  const record = binding.status;
  if (record?.reports) {
    return Object.entries(record.reports).map(([page,result]) => message(page + "_label") + " — " + format(result)).join("\n");
  }
  // Older versions stored pretranslated reports. Fresh sync replaces them with structured values.
  return format(record?.key ? record : {key:binding.paused ? "paused" : "connected"});
}
async function chooseLanguage() {
  const browser = chrome.i18n.getUILanguage().split(/[-_]/)[0].toLowerCase();
  const {language:preferred} = await call("language").catch(() => ({}));
  language = supported.has(preferred) ? preferred : supported.has(browser) ? browser : "en";
  const response = await fetch(chrome.runtime.getURL("_locales/" + language + "/messages.json"));
  if (response.ok) messages = await response.json();
  document.documentElement.lang = language;
  for (const node of document.querySelectorAll("[data-i18n]")) {
    node.textContent = message(node.dataset.i18n);
  }
}
async function call(op, fields = {}) {
  const resp = await chrome.runtime.sendMessage({op,...fields});
  if (!resp?.ok) {
    const problem = resp?.issue || {key:"unavailable",detail:resp?.error};
    throw Object.assign(new Error(format(problem)), {key:problem.key});
  }
  return resp.result;
}
function notice(text) {
  const output = get("notice");
  if (output.textContent !== text) output.textContent = text;
}
function paint(binding) {
  current = binding;
  get("name").textContent = binding.name;
  get("email").textContent = binding.email;
  get("openBilling").hidden = !binding.billing;
  get("toggle").textContent = message(binding.paused ? "resume" : "pause");
  get("refresh").disabled = binding.paused;
  notice(status(binding));
}
async function render() {
  const {binding,accounts,removed} = await call("state");
  const wasConnected = Boolean(current);
  current = binding;
  get("setup").hidden = Boolean(binding);
  get("connected").hidden = !binding;
  if (binding) {
    paint(binding);
  } else {
    if (wasConnected) {
      clearVerification();
      get("name").textContent = "";
      get("email").textContent = "";
    }
    const picker = get("account"), selected = picker.value;
    picker.replaceChildren(new Option(message("match_email"), ""), ...accounts.map(a => new Option(a.name,a.id)));
    get("picker").hidden = accounts.length === 0;
    if (accounts.some(a => a.id === selected)) picker.value = selected;
    get("connect").disabled = !detectedEmail;
    notice(removed ? message("account_removed") : "");
  }
}
function action(id, task) {
  get(id).addEventListener("click",async () => {
    const button = get(id);
    if (pending || button.disabled) return;
    pending = true;
    button.setAttribute("aria-busy", "true");
    button.setAttribute("aria-disabled", "true");
    notice(message("wait"));
    try { await task(); }
    catch (e) { notice(e.message); }
    finally {
      pending = false;
      button.removeAttribute("aria-busy");
      button.removeAttribute("aria-disabled");
      const section = button.closest("section");
      if (section.hidden && (section.contains(document.activeElement) || document.activeElement === document.body)) {
        (current ? get("openUsage") : get("usage")).focus({preventScroll:true});
      }
    }
  });
}
for (const [id,page] of [["usage","usage"],["openUsage","usage"],["openBilling","billing"]]) {
  action(id,async () => { await call("open",{page}); window.close(); });
}
function clearVerification() {
  detectedEmail = "";
  removalSequence = undefined;
  get("identity").textContent = "";
  get("connect").disabled = true;
}
action("identify",async () => {
  clearVerification();
  const {email,removal_sequence} = await call("identify");
  detectedEmail = email;
  removalSequence = removal_sequence;
  get("identity").textContent = "Claude · " + email;
  get("connect").disabled = false;
  notice(message("confirm_email"));
});
action("connect",async () => {
  try {
    await call("connect",{id:get("account").value,email:detectedEmail,
      removal_sequence:removalSequence,billing:get("billingEnabled").checked});
    await render();
  } catch (e) {
    if (e.key === "verify_again") clearVerification();
    else get("connect").disabled = !detectedEmail;
    throw e;
  }
});
action("toggle",async () => { await call(current.paused ? "resume" : "pause"); await render(); });
action("refresh",async () => { await call("refresh"); await render(); });
action("disconnect",async () => {
  await call("disconnect");
  clearVerification();
  await render();
});
chrome.storage?.onChanged?.addListener((changes, area) => {
  if (area !== "local" || !changes.binding || !current) return;
  const binding = changes.binding.newValue;
  if (!binding) render().catch(e => notice(e.message));
  else if (!pending) paint(binding);
});
notice(message("connecting"));
chooseLanguage().then(render).catch(e => notice(e.message));
