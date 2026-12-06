const HOST = "org.claudeuse.monitor";
const TAG = "#claudeuse-monitor";
const ALARM = "read-settings";
const REQUEST_ALARM = "check-refresh-request";
const intervalMinutes = 5;
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const settingsUrl = page => "https://claude.ai/settings/" + page + TAG;
const state = async () => (await chrome.storage.local.get("binding")).binding;
const save = binding => chrome.storage.local.set({binding, accountRemoved:false});
// Persist message keys so previously recorded results follow later language changes.
function issue(key, detail) {
  return detail ? {key, detail} : {key};
}
function fail(key, detail) {
  return Object.assign(new Error(key), {issue:issue(key, detail)});
}
const native = async message => {
  let reply;
  try { reply = await chrome.runtime.sendNativeMessage(HOST, message); }
  catch (e) { throw fail("native_offline", e.message); }
  if (!reply?.ok) throw fail("storage_failed", reply?.error);
  return reply.result;
};

async function disconnect(removed = false) {
  if (removed) await chrome.storage.local.set({binding:null, accountRemoved:true});
  else await chrome.storage.local.remove(["binding","accountRemoved"]);
  await schedule(null);
  await chrome.storage.session.remove(["managed_usage","managed_billing"]);
}

async function connection(binding) {
  let accounts;
  try {
    ({accounts} = await native({op:"list"}));
    if (!Array.isArray(accounts)) throw fail("unavailable");
  } catch (e) {
    if (!binding) throw e;
    return {binding, problem:e.issue || issue("unavailable", e.message)};
  }
  if (binding) {
    if (accounts.some(account => account.id === binding.id)) return {binding};
    await disconnect(true);
    return {accounts, removed:true};
  }
  return {accounts, removed:(await chrome.storage.local.get("accountRemoved")).accountRemoved};
}

async function canSync(binding) {
  const result = await connection(binding);
  if (result.problem) {
    binding.status = result.problem;
    await save(binding);
    return false;
  }
  return Boolean(result.binding);
}

// A Claude sign-in redirect can drop our fragment. Only the previously tracked
// tab may be recognized without it; discovery below still requires the marker.
function tabState(tab, page) {
  const matches = url => typeof url === "string" &&
    url.split(/[?#]/, 1)[0].replace(/\/$/, "") === "https://claude.ai/settings/" + page;
  if (tab.incognito) return "away";
  if (tab.pendingUrl) return matches(tab.pendingUrl) ? "loading" : "away";
  if (matches(tab.url)) return tab.status === "complete" ? "ready" : "loading";
  if (tab.status === "loading" && (!tab.url || tab.url === "about:blank")) return "loading";
  return "away";
}

async function managedTab(page, create, focus = false, recover = false) {
  const sessionKey = "managed_" + page;
  const cachedId = (await chrome.storage.session.get(sessionKey))[sessionKey];
  let tab = cachedId == null ? null : await chrome.tabs.get(cachedId).catch(() => null);
  // A known tab can be at the official sign-in flow. Wait for the user, without
  // opening another one every five minutes or navigating a repurposed tab.
  if (tab && tabState(tab, page) === "away") {
    if (!focus && !recover) return tab;
    tab = null;
  }
  if (!tab) tab = (await chrome.tabs.query({url:"https://claude.ai/settings/" + page + "*"}))
    .find(t => t.url === settingsUrl(page) && !t.incognito);
  if (!tab && create) tab = await chrome.tabs.create({url:settingsUrl(page),active:focus});
  else if (tab && focus) await chrome.tabs.update(tab.id, {active:true});
  if (tab?.id !== undefined && tab.id !== cachedId) await chrome.storage.session.set({[sessionKey]:tab.id});
  return tab;
}

async function inspect(page, {create = false, reload = false, recover = false} = {}) {
  const tab = await managedTab(page, create, false, recover);
  if (!tab) return {problem:"missing"};
  if (reload) {
    // Navigate to this safe settings URL only. Never reload a tab that navigated elsewhere.
    const status = tabState(await chrome.tabs.get(tab.id), page);
    if (status === "away") return {problem:"wrong_page"};
    if (status === "ready") await chrome.tabs.reload(tab.id);
  }
  let last = {problem:"loading"};
  // A settings page may first render its shell and then its authenticated account menu.
  for (let attempt = 0; attempt < 10; attempt++) {
    if (attempt || reload || create) await sleep(attempt < 3 ? 250 : 600);
    const status = tabState(await chrome.tabs.get(tab.id), page);
    if (status === "away") return {problem:"wrong_page"};
    if (status === "loading") continue;
    try {
      await chrome.scripting.executeScript({target:{tabId:tab.id},files:["parser.js"]});
      const [capture] = await chrome.scripting.executeScript({
        target:{tabId:tab.id}, func: p => globalThis.claudeUseReadSettings(p), args:[page]
      });
      last = capture?.result || {problem:"loading"};
      if (!last.problem) break;
    } catch { last = {problem:"loading"}; }
  }
  return last;
}

async function claimRequest(binding) {
  // Older native hosts keep collecting on the usual schedule.
  try {
    return (await native({op:"claim_refresh",id:binding.id,email:binding.email}))?.request_id || null;
  } catch { return null; }
}

async function failRequest(binding, requestId) {
  // The host also expires a claim if the browser closes before it can report back.
  await native({op:"fail_refresh",id:binding.id,email:binding.email,request_id:requestId}).catch(() => {});
}

async function sync(binding, reload, recover = false, requestId = null) {
  if (!await canSync(binding)) {
    if (requestId) await failRequest(binding, requestId);
    return false;
  }
  if (!requestId) requestId = await claimRequest(binding);
  if (requestId) {
    reload = true;
    recover = true;
    binding.lastRequestedAt = Date.now();
  }
  const reports = {};
  const pages = binding.billing ? ["usage","billing"] : ["usage"];
  const reads = await Promise.all(pages.map(async page => {
    try { return await inspect(page,{create:true,reload,recover}); } catch (e) { return {problem:"error",error:e.message}; }
  }));
  if (reads.some(read => read.problem === "workspace" || (read.email && read.email !== binding.email))) {
    binding.paused = true;
    binding.status = issue(reads.some(read => read.problem === "workspace") ? "workspace" : "switched");
    await schedule(null);
  } else {
    for (const [i,page] of pages.entries()) {
      const read = reads[i];
      if (read.problem || !read.email || !read.data) reports[page] = read.error ? issue("tab_error", read.error) : issue(read.problem || "identity");
      else {
        try {
          const snapshot = {op:"ingest",id:binding.id,email:read.email,data:read.data};
          if (page === "usage" && requestId) snapshot.request_id = requestId;
          await native(snapshot);
          reports[page] = {key:"updated", at:Date.now()};
        } catch (e) {
          // A deletion can commit while a settings page is loading.
          if (e.issue?.key === "storage_failed" && !await canSync(binding)) return false;
          reports[page] = e.issue || issue("storage_failed", e.message);
        }
      }
    }
    binding.status = {reports};
  }
  if (requestId && reports.usage?.key !== "updated") await failRequest(binding, requestId);
  await save(binding);
  return true;
}

async function schedule(binding) {
  for (const [name, periodInMinutes] of [[ALARM,intervalMinutes],[REQUEST_ALARM,1]]) {
    if (!binding || binding.paused) await chrome.alarms.clear(name);
    else if (!await chrome.alarms.get(name)) await chrome.alarms.create(name,{periodInMinutes});
  }
}

// Keep pause/disconnect and background refresh ordered, including during a native write.
let operations = Promise.resolve();
function serial(task) {
  const work = operations.then(task);
  operations = work.catch(() => {});
  return work;
}

async function command(msg) {
  let binding = await state();
  switch (msg.op) {
    case "language": {
      try { return await native({op:"language"}); }
      catch { return {}; }
    }
    case "state": {
      const result = await connection(binding);
      if (result.problem) return {binding:{...binding, status:result.problem}};
      return result;
    }
    case "open":
      if (!["usage","billing"].includes(msg.page)) throw fail("unknown_page");
      await managedTab(msg.page,true,true);
      return {};
    case "identify": {
      const {removal_sequence} = await native({op:"list"});
      const read = await inspect("usage", {create:true, recover:true});
      if (read.problem === "workspace") throw fail("workspace");
      if (!read.email) throw fail(read.problem || "identity");
      return {email:read.email, removal_sequence};
    }
    case "connect": {
      if (binding) throw fail("disconnect_first");
      const read = await inspect("usage");
      if (read.problem === "workspace") throw fail("workspace");
      if (!read.email || read.email !== msg.email) throw fail("changed");
      const fields = {op:"bind", id:msg.id || undefined, email:read.email};
      if (!msg.id && Number.isSafeInteger(msg.removal_sequence)) fields.removal_sequence = msg.removal_sequence;
      const account = await native(fields);
      if (account?.verify_again) throw fail("verify_again");
      if (!account?.id) throw fail("upgrade_host");
      binding = {id:account.id, name:account.name, email:read.email, billing:msg.billing === true, paused:false,
        status:issue("connected")};
      await save(binding);
      await schedule(binding);
      return await sync(binding,false) ? {binding} : {};
    }
    case "disconnect":
      await disconnect();
      return {};
    case "pause":
    case "resume":
    case "refresh":
      if (!binding) throw fail("connect_first");
      if (msg.op === "refresh" && binding.paused) throw fail("resume_first");
      if (msg.op !== "refresh") {
        binding.paused = msg.op === "pause";
        binding.status = issue(binding.paused ? "paused" : "resumed");
        await save(binding);
        await schedule(binding);
      }
      if (msg.op !== "pause" && !await sync(binding,true,true)) return {};
      if (msg.op === "refresh" && binding.status.reports?.usage?.key === "updated") {
        // The user can confirm an existing connection from the extension's connected screen.
        try { await native({op:"bind", id:binding.id, email:binding.email}); }
        catch (e) {
          if (e.issue?.key === "storage_failed" && !await canSync(binding)) return {};
          throw e;
        }
      }
      return {binding};
    default:
      throw fail("unknown_action");
  }
}

chrome.runtime.onMessage.addListener((message,sender,respond) => {
  if (sender.id !== chrome.runtime.id || sender.url !== chrome.runtime.getURL("popup.html") || sender.tab) return false;
  serial(() => command(message)).then(result => respond({ok:true,result})).catch(e => respond({ok:false,issue:e.issue || issue("unavailable", e.message)}));
  return true;
});
chrome.alarms.onAlarm.addListener(alarm => {
  if (alarm.name !== ALARM && alarm.name !== REQUEST_ALARM) return;
  return serial(async () => {
    const binding = await state();
    if (!binding || binding.paused) return;
    const sinceRequested = Date.now() - (binding.lastRequestedAt || 0);
    if (alarm.name === REQUEST_ALARM) {
      const requestId = await claimRequest(binding);
      if (requestId) await sync(binding,true,false,requestId);
    } else if (sinceRequested < 0 || sinceRequested >= 60_000) {
      // A request and the regular alarm can wake the worker at the same time.
      await sync(binding,true);
    }
  });
});
chrome.runtime.onStartup.addListener(() => serial(async () => {
  const binding = await state();
  await schedule(binding);
  if (binding?.paused) await canSync(binding);
  else if (binding) await sync(binding,true);
}));
chrome.runtime.onInstalled.addListener(() => serial(async () => schedule(await state())));
