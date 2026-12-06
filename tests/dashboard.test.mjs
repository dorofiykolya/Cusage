// Exercise the packaged HTML, JavaScript and CSS with a synthetic Tauri backend.
import assert from "node:assert/strict";
import {test} from "node:test";
import {openPage} from "./chromium.mjs";

function assertContrast(foreground, background, minimum, label) {
  // Computed opaque sRGB colors from the rendered page. Convert to linear light.
  function luminance(color) {
    const [, ...channels] = /^rgb\((\d+), (\d+), (\d+)\)$/.exec(color) || [];
    assert.equal(channels.length,3,label + " expected an opaque sRGB color: " + color);
    const [r,g,b] = channels.map(value => {
      const channel = Number(value) / 255;
      return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }
  const a = luminance(foreground), b = luminance(background);
  const ratio = (Math.max(a,b) + 0.05) / (Math.min(a,b) + 0.05);
  assert.ok(ratio >= minimum,`${label}: ${ratio.toFixed(2)}:1, expected at least ${minimum}:1`);
}

function installFixture(empty, launcherSupport, welcomeVisit) {
  window.fixtureErrors = [];
  window.addEventListener("error",event => window.fixtureErrors.push(event.message));
  const timestamp = Math.floor(Date.now() / 1000);
  const quota = (key, used_percent, expired = false) =>
    ({key, used_percent, reset_at:timestamp + (expired ? -120 : 7200), source:"code"});
  const pair = (short, week) => [quota("five_hour",short), quota("seven_day",week)];
  const account = (id, windows) => ({id, name:id, windows, sources:{code:timestamp}, workspace_dir:"/demo"});
  const records = [
    account("long", pair(19.5,0)), account("medium", pair(45,70)),
    account("low", pair(100,80)), account("missing", []),
    account("expired", [quota("five_hour",5,true),quota("seven_day",30,true)]),
    account("partial", [quota("five_hour",99,true),quota("seven_day",55)])
  ];
  records[0].name = "W".repeat(68) + " Ω кінець";
  if (empty) records.length = 0;
  const fixture = window.fixture = {records, language:"en", welcomeVisited:false,
    polls:0, calls:[], auth:{state:"idle"}, receipt:null};
  fixture.confirm = id => {
    let entry = records.find(row => row.id === id);
    if (!entry) { entry = {id, name:"verified@example.test", windows:[], sources:{}}; records.push(entry); }
    entry.authenticated = true;
    entry.code_paired = !fixture.noCli;
    fixture.auth = {state:"connected", id};
  };
  window.__TAURI__ = {core:{invoke:async (command, {action,params} = {}) => {
    if (command === "welcome_status") {
      const presentation = fixture.welcomeVisited ? null : welcomeVisit.presentation;
      fixture.welcomeVisited = true;
      fixture.welcomeResponse = {...welcomeVisit, presentation};
      return fixture.welcomeResponse;
    }
    if (command !== "dispatch") return fixture.update || {mode:"portable", stage:"idle", current:"test"};
    fixture.calls.push({action,params});
    if (action === "code_chat_sync_status") return structuredClone(fixture.sync ||
      {accounts:[],automatic:false,include_device:false,last_run:null,items:[],errors:[]});
    if (action === "code_chat_sync_history") return {runs:[],next_before:null};
    if (action === "menu_bar_status" || action === "menu_bar_set") {
      if (action === "menu_bar_set" && fixture.holdMenuBar) await new Promise(resolve => { fixture.finishMenuBar = resolve; });
      if (fixture.menuBarError) throw new Error("Menu bar preference unavailable");
      if (action === "menu_bar_set") fixture.menuBarEnabled = params.enabled;
      return {available:!!fixture.menuBarAvailable, enabled:!!fixture.menuBarEnabled};
    }
    if (action === "desktop_launchers_available") return launcherSupport;
    if (action === "workspace_binding_candidates") return structuredClone(fixture.bindingChoices || []);
    if (action === "workspace_bind_window") return null;
    if (action === "desktop_launchers_list") return structuredClone(fixture.launchers || []);
    if (action === "desktop_launchers_pick_icon") return "/fixture/river & sea.png";
    if (action === "desktop_launchers_action") {
      const {operation,name} = params;
      const rows = fixture.launchers ||= [];
      const row = rows.find(r => r.name === name);
      if (operation === "add") rows.push({name,is_default:params.default,running:false,broken:false});
      if (operation === "rename") row.name = params.new_name;
      if (operation === "open") row.running = true;
      if (operation === "quit") row.running = false;
      if (operation === "quit_all") rows.forEach(r => { r.running = false; });
      if (operation === "remove") rows.splice(rows.indexOf(row),1);
      if (operation === "repair") rows.forEach(r => { r.broken = false; });
      return {ok:true, output:"<report from " + operation + ">", rows:operation === "peers"
        ? [{account:"Work",status:"busy",session:"<example task>"}] : undefined};
    }
    if (action === "auth_start") return fixture.auth = {state:fixture.noCli ? "missing_cli" : "pending",...params};
    if (action === "auth_status") return fixture.auth;
    if (action === "auth_cancel") return fixture.auth = {state:"idle"};
    if (action === "browser_pairing") return fixture.receipt;
    if (action === "setup_browser") return {path:"/demo/extensions/Cusage"};
    if (action === "workspace_open_default" || action === "workspace_open_desktop") {
      if (fixture.holdLaunch) await new Promise(resolve => { fixture.finishLaunch = resolve; });
      return fixture.switchQueue?.shift() ||
        {mode:"opened",target:"desktop",first_launch:true,sidebar_status:"not_enrolled",skipped_count:0};
    }
    if (action === "workspace_open_web") return {target:"web", first_launch:true};
    if (action === "workspace_open_editor") return {target:"vscode", first_launch:true};
    if (action === "browser_request_refresh") return {id:params.id,request_id:"request-"+params.id,status:"queued"};
    if (action === "browser_refresh_status") {
      const replies = params.requests.map(request => ({...request,status:fixture.browserRefresh?.[request.id] || "queued"}));
      if (fixture.staleBrowserReply) replies.unshift(fixture.staleBrowserReply);
      return replies;
    }
    if (action === "usage_refresh") {
      if (fixture.beforeUsage) await fixture.beforeUsage(params.id);
      if (fixture.holdUsage) await new Promise(resolve => { fixture.finishUsage = resolve; });
      const account = records.find(a => a.id === params.id);
      if (fixture.detailsReport) account.details = structuredClone(fixture.detailsReport);
      if (fixture.usageError) throw new Error(fixture.usageError);
      if (fixture.reportUsage) {
        account.windows = pair(32,12).map(w => ({...w,observed_at:Math.floor(Date.now()/1000)}));
        account.sources.code = account.windows[0].observed_at;
      }
      return structuredClone(account);
    }
    if (action === "list") { fixture.polls++; return structuredClone(records); }
    if (action === "remove") {
      if (fixture.holdRemove) await new Promise(resolve => {fixture.releaseRemove = resolve;});
      if (fixture.removeError) throw new Error(fixture.removeError);
      const index = records.findIndex(a => a.id === params.id);
      if (index < 0) throw new Error("Unknown account");
      records.splice(index, 1);
      return {cleanup_warning:fixture.cleanupWarning || null};
    }
    if (action === "cli_info") return {command:"cusage", path:"/fixture/bin/cusage", shell:"Bash", on_path:true};
    if (action === "get_language") return fixture.language;
    if (action === "set_language") fixture.language = params.language;
  }}};
  const interval = window.setInterval.bind(window);
  window.setInterval = (callback, delay, ...args) => {
    if (delay === 4000) { fixture.poll = callback; return 0; }
    return interval(callback,delay,...args);
  };
}

function readSidebar() {
  const format = new Intl.NumberFormat(document.documentElement.lang,
    {style:"percent",maximumFractionDigits:1});
  const errors = [];
  const rows = {};
  for (const row of document.querySelectorAll("#accounts [data-select]")) {
    const name = row.querySelector(".account-name");
    const fullName = fixture.records.find(a => a.id === row.dataset.select).name;
    const box = row.getBoundingClientRect();
    const wrapper = row.closest(".account-row");
    const launch = wrapper.querySelector('button[data-ws-action="desktop"]');
    const outer = wrapper.getBoundingClientRect(), hitArea = launch.getBoundingClientRect();
    if (row.contains(launch) || hitArea.left < box.right - 1 || hitArea.right > outer.right + 1 ||
        hitArea.top < outer.top - 1 || hitArea.bottom > outer.bottom + 1 || hitArea.width < 24 || hitArea.height < 24)
      errors.push([row.dataset.select,"overlapping, clipped or undersized Desktop button"]);
    if (!launch.title.includes(fullName) || !launch.getAttribute("aria-label")?.includes(fullName))
      errors.push([row.dataset.select,"Desktop button missing the account name"]);
    if (name.title !== fullName || !row.getAttribute("aria-label")?.includes(fullName))
      errors.push([row.dataset.select,"missing full accessible name or tooltip"]);
    const parts = [...name.querySelectorAll(".account-local, .account-domain")];
    const [local,domain] = parts.map(part => part.getBoundingClientRect());
    const wrapped = !!domain && domain.top >= local.bottom - 1;
    if (parts.length && (parts.length !== 2 || parts.map(n => n.textContent).join("") !== fullName ||
        (!wrapped && domain.left < local.right - 1)))
      errors.push([row.dataset.select,"overlapping or incomplete email"]);
    for (const part of parts.length ? parts : [name]) {
      if (part.scrollWidth > part.clientWidth + 1 || part.scrollHeight > part.clientHeight + 1)
        errors.push([row.dataset.select,"account name does not fit",part.textContent]);
    }
    const readings = [...row.querySelectorAll(".quota-reading")];
    for (const reading of readings) {
      const range = document.createRange();
      range.selectNodeContents(reading);
      for (const rect of range.getClientRects()) {
        if (rect.left < box.left - 1 || rect.right > box.right + 1 ||
            rect.top < box.top - 1 || rect.bottom > box.bottom + 1)
          errors.push([row.dataset.select, "quota outside its button",reading.textContent]);
      }
      if (reading.scrollWidth > reading.clientWidth + 1)
        errors.push([row.dataset.select,"clipped quota",reading.textContent]);
    }
    rows[row.dataset.select] = {
      name:fullName, label:row.getAttribute("aria-label"), parts:parts.map(n => n.textContent), wrapped,
      values:readings.map(reading => reading.querySelector("b").textContent),
      bars:readings.map(reading => {
        const track = reading.querySelector(".quota-track");
        const fill = track.querySelector("i");
        return {level:reading.dataset.level, width:track.getBoundingClientRect().width,
          fill:fill?.getBoundingClientRect().width || 0, decorative:!!track.closest('[aria-hidden="true"]')};
      })
    };
  }
  return {rows, errors, full:format.format(1), decimal:format.format(0.805), tiny:format.format(0.001), zero:format.format(0),
    waiting:CusageI18n.t("waiting"), ended:CusageI18n.t("ended"),
    overflow:document.documentElement.scrollWidth - window.innerWidth};
}

async function openDashboard(t, empty = false, launcherSupport = false, welcomeVisit = {version:"0.11.0",previousVersion:null,presentation:null}, setup) {
  const {send,evaluate} = await openPage(t);
  const waitFor = async predicate => {
    for (let attempt = 0; attempt < 100; attempt++) {
      if (await evaluate(predicate)) return;
      await new Promise(resolve => setTimeout(resolve,30));
    }
    const details = await evaluate('[location.href, window.fixtureErrors, document.querySelector("#error")?.textContent, document.body.innerText.slice(0,240)]');
    assert.fail("Dashboard did not reach " + predicate + ": " + JSON.stringify(details));
  };
  await send("Page.enable");
  await send("Page.addScriptToEvaluateOnNewDocument",{source:`(${installFixture})(${empty}, ${launcherSupport}, ${JSON.stringify(welcomeVisit)});` +
    (setup ? `(${setup})();` : "")});
  await send("Page.navigate",{url:new URL("../ui/index.html",import.meta.url).href});
  await send("Page.bringToFront");
  await waitFor(empty ? `!!document.querySelector('[data-auth="start"]')` :
    'document.querySelectorAll("#accounts [data-select]").length === 6');
  let launchNumber = 0;
  async function restartDashboard() {
    // Carry preferences written through the bridge into the next webview instance.
    const saved = await evaluate("({language:fixture.language,welcomeVisited:fixture.welcomeVisited,menuBarEnabled:fixture.menuBarEnabled})");
    const number = ++launchNumber;
    const script = await send("Page.addScriptToEvaluateOnNewDocument",{
      source:`Object.assign(fixture,${JSON.stringify({...saved,launchNumber:number})})`
    });
    try {
      await send("Page.reload");
      await waitFor(`window.fixture?.launchNumber === ${number} && !!fixture.welcomeResponse`);
    } finally {
      await send("Page.removeScriptToEvaluateOnNewDocument",{identifier:script.identifier});
    }
  }
  async function clickVisible(selector) {
    const [x,y] = await evaluate(`(() => {
      const node = document.querySelector(${JSON.stringify(selector)});
      if (!node?.checkVisibility()) throw Error("Control is hidden: " + ${JSON.stringify(selector)});
      node.scrollIntoView({block:"nearest",inline:"nearest"});
      const r = node.getBoundingClientRect();
      const x = r.left + r.width / 2, y = r.top + r.height / 2;
      if (!node.contains(document.elementFromPoint(x,y))) throw Error("Control is covered: " + ${JSON.stringify(selector)});
      return [x,y];
    })()`);
    for (const type of ["mousePressed","mouseReleased"])
      await send("Input.dispatchMouseEvent",{type,x,y,button:"left",clickCount:1});
  }
  async function openMenu() {
    if (!await evaluate('document.querySelector("#app-menu").checkVisibility()')) {
      await clickVisible("#open-app-menu");
      await waitFor('document.querySelector("#app-menu").checkVisibility()');
    }
  }
  async function openTool(selector) {
    await openMenu();
    await clickVisible(selector);
  }
  async function changeLanguageAndReturn(lang) {
    await openMenu();
    await evaluate(`(() => {
      const select = document.getElementById("language-choice");
      select.value = ${JSON.stringify(lang)};
      select.dispatchEvent(new Event("change",{bubbles:true}));
    })()`);
    await waitFor(`document.documentElement.lang === ${JSON.stringify(lang)} && !document.querySelector("#language-choice").disabled`);
    await clickVisible("#app-menu-back");
    await waitFor('!document.querySelector("#app-menu").checkVisibility()');
  }
  return {send,evaluate,waitFor,clickVisible,openMenu,openTool,changeLanguageAndReturn,restartDashboard};
}

test("Dashboard shows all account readings and the nearest reported reset, including model-specific limits", async t => {
  const {evaluate,waitFor} = await openDashboard(t);
  await waitFor('document.querySelector("#dashboard")?.checkVisibility()');
  assert.equal(await evaluate('document.querySelector("#open-dashboard").getAttribute("aria-current")'), "page");
  assert.equal(await evaluate('document.querySelectorAll("#accounts [aria-current=page]").length'), 0);
  const readings = await evaluate(`Object.fromEntries(Array.from(document.querySelectorAll("[data-dashboard-account]"), row => [
    row.dataset.dashboardAccount, [...row.querySelectorAll(".dash-value,.dash-unknown")].map(cell => cell.textContent)
  ]))`);
  assert.deepEqual(Object.keys(readings).sort(), ["expired","long","low","medium","missing","partial"]);
  assert.deepEqual(readings.long, ["80.5%","100%"]);
  assert.deepEqual(readings.low, ["0%","20%"]);
  assert.deepEqual(readings.expired, ["Period ended","Period ended"]);
  assert.deepEqual(readings.missing, ["Waiting for data","Waiting for data"]);
  assert.deepEqual(readings.partial, ["Period ended","45%"]);

  await evaluate(`const fixed = Math.floor(Date.now()/1000); Date.now = () => fixed*1000;
    const target = fixture.records.find(a => a.id==="partial");
    target.name = "North <Lab>"; target.windows.push({key:"seven_day_sonnet",reset_at:fixed+1800});
    fixture.records.find(a => a.id==="low").windows.push({key:"seven_day_sonnet",reset_at:fixed+14400});
    fixture.records.find(a => a.id==="missing").windows = [{key:"five_hour",reset_at:"unreported"}];
    fixture.poll()`);
  const reset = 'document.querySelector(".dash-reset")';
  await waitFor(`${reset}?.innerText.includes("North <Lab>")`);
  assert.ok(await evaluate(`${reset}.innerText.includes("Sonnet") && ${reset}.innerText.includes("30 min")`));
  assert.equal(await evaluate(`${reset}.querySelector("time").dateTime`), await evaluate('new Date((fixed+1800)*1000).toISOString()'));
  assert.ok(!await evaluate(`${reset}.querySelector("lab")`));
  const extra = `document.querySelector('[data-dashboard-account="partial"] .dash-extra-reset')`;
  assert.ok(await evaluate(`${extra}?.innerText.includes("Sonnet") && ${extra}.innerText.includes("30 min")`));
  assert.equal(await evaluate(`${extra}.querySelector("time[datetime]").dateTime`), await evaluate('new Date((fixed+1800)*1000).toISOString()'));
  assert.equal(await evaluate(`!!document.querySelector('[data-dashboard-account="low"] .dash-extra-reset')`), false);
  await evaluate("Date.now = () => (fixed + 1800) * 1000; fixture.poll()");
  await waitFor(`!${extra}`);
  await evaluate(`fixture.records.forEach(a => a.windows.forEach(w => w.reset_at = fixed));
    target.windows.at(-1).reset_at = 1e15; fixture.poll()`);
  await waitFor(`${reset}?.innerText.includes("No upcoming reset time reported") && !${reset}.querySelector("time")`);
  assert.equal(await evaluate('!!document.querySelector(".dash-extra-reset")'),false);
  assert.ok(await evaluate('document.querySelector("#error").hidden'));
});

test("each Dashboard quota counts down independently, also when its percentage is unavailable", async t => {
  const {send,evaluate,waitFor} = await openDashboard(t,false,false,undefined,() => {
    fixture.clock = fixture.records[0].sources.code;
    Date.now = () => fixture.clock * 1000;
    const [first,second] = fixture.records;
    first.windows[0].reset_at = fixture.clock + 300;
    first.windows[1].reset_at = fixture.clock + 2*86400 + 4*3600;
    second.windows[0].reset_at = fixture.clock + 5400;
    second.windows[0].used_percent = null;
    second.windows[1].reset_at = null;
    fixture.records.find(a => a.id === "missing").windows = [{key:"seven_day",reset_text:"later <local>"}];
  });
  const base = await evaluate("fixture.clock");
  const iso = seconds => new Date((base+seconds)*1000).toISOString();
  const row = id => `[data-dashboard-account="${id}"]`;
  const read = id => evaluate(`[...document.querySelector('${row(id)}').querySelectorAll(".dash-reading")].map(cell => {
    const value = cell.querySelector(".dash-value,.dash-unknown");
    const reset = cell.querySelector(".dash-reading-reset");
    const time = cell.querySelector("time[datetime]");
    return {value:value.innerText, text:reset?.innerText || "", date:time?.dateTime || null,
      visible:!time || (time.closest(".dash-reading-reset") === reset && time.checkVisibility() &&
        time.getBoundingClientRect().top >= value.getBoundingClientRect().bottom - 1)};
  })`);
  const first = await read("long"), second = await read("medium");
  assert.deepEqual(first.map(cell => cell.date),[iso(300),iso(2*86400 + 4*3600)]);
  assert.deepEqual(second.map(cell => cell.date),[iso(5400),null]);
  assert.match(first[0].text,/5 min/);
  assert.match(first[1].text,/2 days? 4 hr/);
  assert.match(second[0].text,/1 hr[^0-9]*30 min/);
  assert.equal(second[0].value,"Waiting for data");
  assert.equal(second[1].value,"30%");
  assert.equal(second[1].text,"Reset time unknown");
  const sourceOnly = (await read("missing"))[1];
  assert.equal(sourceOnly.date,null);
  assert.equal(sourceOnly.text,"At last check · later <local>");
  assert.ok([...first,...second].every(cell => cell.visible),"each countdown appears below its own reading");

  await send("Emulation.setDeviceMetricsOverride",{width:390,height:750,deviceScaleFactor:1,mobile:false});
  assert.ok((await read("long")).every(cell => cell.visible),"countdowns stay below their readings on a narrow window");
  await evaluate(`document.querySelector('${row("medium")}').focus(); fixture.clock += 60; fixture.poll()`);
  await waitFor(`document.querySelector('${row("long")} .dash-reading-reset').innerText.includes("4 min")`);
  assert.match((await read("medium"))[0].text,/1 hr[^0-9]*29 min/);
  assert.equal(await evaluate("document.activeElement.dataset.dashboardAccount"),"medium");

  await evaluate("fixture.clock += 240; fixture.poll()");
  const [ended,weekly] = await read("long");
  assert.equal(ended.date,null,"the countdown ends at its deadline");
  assert.equal(ended.value,"Period ended");
  assert.doesNotMatch(ended.text,/[-−]\d|\b\d+\s*(min|hr|day)/,"no stale or negative countdown");
  assert.equal(weekly.date,first[1].date);
  assert.match((await read("medium"))[0].text,/1 hr[^0-9]*25 min/);
  assert.equal(await evaluate("document.activeElement.dataset.dashboardAccount"),"medium");
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("Dashboard preserves keyboard focus across polls and opens the selected account after a menu return", async t => {
  const {send,evaluate,waitFor,clickVisible,changeLanguageAndReturn,restartDashboard} = await openDashboard(t);
  const row = 'document.querySelector(\'[data-dashboard-account="medium"]\')';
  await waitFor(`${row}?.checkVisibility()`);
  await evaluate(`${row}.focus(); fixture.records[1].windows[1].used_percent = 7; fixture.poll()`);
  await waitFor(`${row}.innerText.includes("93%")`);
  assert.ok(await evaluate(`document.activeElement === ${row}`));
  for (const type of ["keyDown","keyUp"])
    await send("Input.dispatchKeyEvent",{type,key:"Enter",code:"Enter",windowsVirtualKeyCode:13,text:type==="keyDown"?"\r":""});
  await waitFor('document.querySelector("#content h1")?.innerText === "medium" && document.activeElement.matches("#content h1")');
  assert.equal(await evaluate('document.querySelector("#accounts [aria-current=page]").dataset.select'), "medium");
  assert.equal(await evaluate('fixture.calls.filter(c => c.action.startsWith("workspace_open")).length'), 0);
  await clickVisible("#open-dashboard");
  await waitFor('document.activeElement.id === "dashboard-heading"');
  await changeLanguageAndReturn("uk");
  assert.equal(await evaluate('document.querySelector("#dashboard-heading").innerText'), "Дашборд");
  assert.ok(await evaluate('document.querySelector("#dashboard").checkVisibility() && document.activeElement.id === "open-app-menu"'));
  await restartDashboard();
  await waitFor('document.documentElement.lang === "uk" && document.querySelector("#dashboard").checkVisibility()');
  assert.ok(await evaluate('document.querySelector(".dash-reset").innerText.includes("Найближче скидання ліміту")'));
  await evaluate(`${row}.focus(); fixture.records.splice(1,1); fixture.poll()`);
  await waitFor(`!${row} && document.activeElement.id === "dashboard-heading"`);
  assert.deepEqual(await evaluate('fixtureErrors'), []);
});

test("an empty Dashboard offers the account sign-in flow", async t => {
  const {evaluate,waitFor,clickVisible} = await openDashboard(t,true);
  await clickVisible("#open-dashboard");
  await waitFor('document.querySelector("[data-dashboard-add]")?.checkVisibility()');
  assert.equal(await evaluate('document.querySelectorAll("[data-dashboard-account], .dash-reset time").length'), 0);
  await clickVisible("[data-dashboard-add]");
  await waitFor('document.activeElement.matches(\'[data-auth="start"]\') && document.querySelector("#dashboard").hidden');
  assert.equal(await evaluate('fixture.calls.some(c=>c.action==="auth_start")'), false);
});

test("paired quota disclosures align across wrapping text and expansion and stack on narrow windows", async t => {
  const {send,evaluate,waitFor,clickVisible} = await openDashboard(t);
  await send("Emulation.setDeviceMetricsOverride",{width:1080,height:740,deviceScaleFactor:1,mobile:false});
  await clickVisible('[data-select="medium"]');
  await evaluate(`const limit = fixture.records[1].windows[0]; limit.reset_at = null;
    limit.reset_text = "The exact reset time will be shown after the next synchronization with the selected workspace."; fixture.poll()`);
  await waitFor('document.querySelector(".meter-foot").innerText.includes("selected workspace")');
  const positions = () => evaluate(`[...document.querySelectorAll(".limit-details summary")].map(s => {
    const {left,top}=s.getBoundingClientRect();return {left,top};
  })`);
  const initial = await positions();
  assert.ok(initial[0].left < initial[1].left && Math.abs(initial[0].top - initial[1].top) < 2);
  await clickVisible("#limit-toggle-five_hour");
  const expanded = await positions();
  assert.ok(Math.abs(expanded[0].top - expanded[1].top) < 2);
  await send("Emulation.setDeviceMetricsOverride",{width:320,height:700,deviceScaleFactor:1,mobile:false});
  const stacked = await positions();
  assert.ok(Math.abs(stacked[0].left - stacked[1].left) < 2 && stacked[0].top < stacked[1].top);
  assert.ok(await evaluate('document.documentElement.scrollWidth <= innerWidth+1'));
});

test("macOS menu bar switch is localized, keyboard accessible and restores the native preference after restart", async t => {
  const {openMenu, evaluate, waitFor, send, clickVisible, changeLanguageAndReturn, restartDashboard} =
    await openDashboard(t, false, false, undefined, () => { fixture.menuBarAvailable = true; });
  await openMenu();
  await waitFor('document.querySelector("#menu-bar-enabled").checkVisibility()');
  assert.equal(await evaluate('document.querySelector("#menu-bar-enabled").checked'), false);
  await evaluate('document.querySelector("#menu-bar-enabled").focus()');
  for (const type of ["keyDown","keyUp"])
    await send("Input.dispatchKeyEvent",{type,key:" ",code:"Space",windowsVirtualKeyCode:32});
  await waitFor('fixture.menuBarEnabled === true && document.activeElement.id === "menu-bar-enabled"');
  await restartDashboard();
  await openMenu();
  await waitFor('document.querySelector("#menu-bar-enabled").checked');

  const labels = new Set();
  for (const language of ["en","es","pt","it","de","uk","fr"]) {
    await changeLanguageAndReturn(language);
    await openMenu();
    const {label, description} = await evaluate(`(() => {
      const control = document.querySelector("#menu-bar-enabled");
      const ref = name => document.getElementById(control.getAttribute(name)).textContent;
      return {label:ref("aria-labelledby"), description:ref("aria-describedby")};
    })()`);
    assert.match(label,/Cusage/);
    assert.match(description,/Cusage/);
    labels.add(label);
  }
  assert.equal(labels.size,7);
  await clickVisible("#menu-bar-enabled");
  await waitFor('fixture.menuBarEnabled === false && !document.querySelector("#menu-bar-enabled").checked');
});

test("menu bar setting recovers from failed reads and writes and prevents overlapping toggles", async t => {
  const {openMenu, clickVisible, evaluate, waitFor} = await openDashboard(t, false, false, undefined, () => {
    Object.defineProperty(navigator, "platform", {get: () => "MacIntel"});
    Object.assign(fixture, {menuBarAvailable:true, menuBarError:true});
  });
  await openMenu();
  await waitFor('document.querySelector("#menu-bar-retry").checkVisibility()');
  assert.ok(await evaluate('document.querySelector("#menu-bar-enabled").disabled'));
  assert.match(await evaluate('document.querySelector("#menu-bar-error").textContent'), /read/);
  await evaluate("fixture.menuBarError = false");
  await clickVisible("#menu-bar-retry");
  await waitFor('!document.querySelector("#menu-bar-enabled").disabled && !document.querySelector("#menu-bar-retry").checkVisibility()');
  await evaluate("fixture.menuBarError = true");
  await clickVisible("#menu-bar-enabled");
  await waitFor('document.querySelector("#menu-bar-retry").checkVisibility()');
  assert.match(await evaluate('document.querySelector("#menu-bar-error").textContent'), /change/);
  assert.equal(await evaluate('document.querySelector("#menu-bar-enabled").checked'), false);
  await evaluate("Object.assign(fixture, {menuBarError:false,holdMenuBar:true})");
  await clickVisible("#menu-bar-retry");
  await waitFor('typeof fixture.finishMenuBar === "function"');
  await clickVisible("#menu-bar-enabled");
  assert.deepEqual(await evaluate('fixture.calls.filter(c => c.action === "menu_bar_set").map(c => c.params)'), [{enabled:true},{enabled:true}]);
  await evaluate("fixture.finishMenuBar()");
  await waitFor('document.querySelector("#menu-bar-enabled").checked && !document.querySelector("#menu-bar-retry").checkVisibility()');
});

test("menu bar preference stays hidden when the platform does not support it", async t => {
  const {openMenu, evaluate, waitFor} = await openDashboard(t);
  await openMenu();
  await waitFor('fixture.calls.some(c => c.action === "menu_bar_status")');
  assert.ok(await evaluate('document.querySelector("#menu-bar-setting").hidden && document.querySelector("#menu-bar-enabled").disabled'));
});

test("first launch offers three offline lessons, respects reduced motion and opens the chosen screen", async t => {
  const visit = {version:"0.11.0",previousVersion:null,presentation:"intro"};
  const {evaluate,send,waitFor,clickVisible,openTool,restartDashboard} = await openDashboard(t,true,true,visit);
  await waitFor("document.querySelector('#welcome-dialog')?.open");
  const choices = await evaluate("[...document.querySelectorAll('.welcome-choice')].map(b => b.dataset.welcomeKey)");
  assert.deepEqual(choices.sort(), ["connect","continue","handoff"]);
  await send("Emulation.setEmulatedMedia",{features:[{name:"prefers-reduced-motion",value:"reduce"}]});
  await clickVisible('[data-welcome-key="handoff"]');
  await waitFor("document.querySelector('.lesson-player')?.dataset.playing === 'false'");
  assert.equal(await evaluate("document.querySelector('.lp-frame.lp-current').innerText.includes('Atlas')"), true);
  for (let i = 2; i <= 5; i++) {
    await clickVisible('[data-lp="next"]');
    await waitFor("document.querySelector('.lesson-player').dataset.step === '" + i + "'");
  }
  assert.match(await evaluate("document.querySelector('.lp-frame.lp-current').innerText"), /Notes/);
  await clickVisible(".lp-trouble summary");
  await clickVisible('[data-lp="play"]');
  await waitFor("document.querySelector('.lesson-player').dataset.step === '1'");
  await clickVisible('[data-lp="play"]');
  await clickVisible('[data-lp="exit"]');
  await waitFor("document.activeElement.dataset.welcomeKey === 'handoff'");
  await clickVisible('[data-welcome-key="connect"]');
  await clickVisible('[data-lp="try"]');
  await waitFor("!document.querySelector('dialog[open]') && document.activeElement.dataset.auth === 'start'");
  assert.equal(await evaluate("fixture.calls.some(c => c.action === 'auth_start' || c.action === 'desktop_launchers_action')"), false);
  await restartDashboard();
  assert.equal(await evaluate("fixture.welcomeResponse.presentation"),null);
  await openTool("#open-user-guide");
  await clickVisible('[data-open-welcome="intro"]');
  await clickVisible('[data-welcome-key="continue"]');
  await clickVisible('[data-lp="try"]');
  await waitFor("!document.querySelector('#sync-center').hidden");
  assert.equal(await evaluate("fixture.calls.some(c => c.action === 'code_chat_sync_run')"), false);
});

test("the first-launch language picker works by keyboard and the saved choice reaches lessons and future launches", async t => {
  const visit = {version:"0.11.2",previousVersion:null,presentation:"intro"};
  const {evaluate,send,waitFor,clickVisible,openTool,restartDashboard} = await openDashboard(t,true,true,visit);
  await waitFor("document.querySelector('#welcome-dialog')?.open");
  const picker = "document.querySelector('#welcome-language-choice')";
  async function checkPickerLayout(language) {
    for (const width of [320,1080]) {
      await send("Emulation.setDeviceMetricsOverride",{width,height:700,deviceScaleFactor:1,mobile:false});
      const layout = await evaluate(`(() => {
        const select = ${picker};
        const icon = select.labels[0].querySelector('svg').getBoundingClientRect();
        const field = select.getBoundingClientRect();
        const dialog = select.closest('dialog').getBoundingClientRect();
        const inside = box => box.width > 0 && box.height > 0 && box.left >= dialog.left &&
          box.right <= dialog.right && box.top >= dialog.top && box.bottom <= dialog.bottom;
        return {language:select.value, separate:icon.right < field.left, inside:inside(icon) && inside(field)};
      })()`);
      assert.deepEqual(layout,{language,separate:true,inside:true}, `Welcome language picker at ${width}px`);
    }
  }
  assert.deepEqual(await evaluate(`Object.fromEntries([...${picker}.options].map(o => [o.value,o.text]))`),
    {en:"English",es:"Español",pt:"Português",it:"Italiano",de:"Deutsch",uk:"Українська",fr:"Français"});
  await checkPickerLayout("en");
  if (!await evaluate(`document.activeElement === ${picker}`)) {
    for (const type of ["keyDown","keyUp"]) await send("Input.dispatchKeyEvent",{type,key:"Tab",code:"Tab",windowsVirtualKeyCode:9});
  }
  await waitFor(`document.activeElement === ${picker}`);
  // Type the first letter of Українська in the native select.
  await send("Input.dispatchKeyEvent",{type:"keyDown",key:"у",code:"KeyE",windowsVirtualKeyCode:69,text:"у"});
  await send("Input.dispatchKeyEvent",{type:"keyUp",key:"у",code:"KeyE",windowsVirtualKeyCode:69});
  await waitFor("fixture.language === 'uk' && document.documentElement.lang === 'uk'");
  await checkPickerLayout("uk");
  assert.equal(await evaluate("document.querySelector('#welcome-title').textContent"),"З чого хочете почати?");
  assert.equal(await evaluate(`document.activeElement === ${picker} && ${picker}.value === 'uk'`),true);
  assert.equal(await evaluate("document.querySelector('#language-choice').value"),"uk");
  await clickVisible('[data-welcome-key="connect"]');
  assert.equal(await evaluate("document.querySelector('.lp-frame.lp-current h3').textContent"),"Почніть вхід у Cusage");
  await clickVisible('[data-lp="exit"]');
  assert.equal(await evaluate(`${picker}.value`),"uk");
  await clickVisible(".welcome-footer button");

  // Remove the webview cache to verify restoration from the preference shared with the CLI.
  await evaluate("localStorage.removeItem('cusage-language')");
  await restartDashboard();
  assert.equal(await evaluate("fixture.language"),"uk");
  await waitFor("fixture.calls.some(c => c.action === 'get_language') && document.documentElement.lang === 'uk'");
  await openTool("#open-user-guide");
  await clickVisible('[data-open-welcome="intro"]');
  assert.equal(await evaluate(`${picker}.value`),"uk");
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("the release overview keeps an explicit language choice through a late initial read and a failed save", async t => {
  function delayInitialRead() {
    const invoke = window.__TAURI__.core.invoke;
    window.__TAURI__.core.invoke = async (command, args) => {
      if (args?.action === "get_language") {
        const saved = await invoke(command,args);
        await new Promise(resolve => { fixture.releaseLanguageRead = resolve; });
        return saved;
      }
      if (args?.action === "set_language" && fixture.rejectLanguage) throw Error("Fixture preference store is locked");
      return invoke(command,args);
    };
  }
  const visit = {version:"0.11.2",previousVersion:"0.11.0",presentation:"news"};
  const {evaluate,waitFor,clickVisible} = await openDashboard(t,true,true,visit,delayInitialRead);
  await waitFor("document.querySelector('#welcome-dialog')?.open && typeof fixture.releaseLanguageRead === 'function'");
  const picker = "document.querySelector('#welcome-language-choice')";
  async function choose(code) {
    await evaluate(`(() => { const select = ${picker}; select.focus(); select.value = ${JSON.stringify(code)};
      select.dispatchEvent(new Event('change',{bubbles:true})); })()`);
  }
  await choose("fr");
  await waitFor("fixture.language === 'fr' && document.querySelector('#welcome-title').textContent === 'Nouveautés'");
  await evaluate("fixture.releaseLanguageRead(); new Promise(requestAnimationFrame)");
  assert.equal(await evaluate("document.documentElement.lang"),"fr");
  await evaluate("fixture.rejectLanguage = true");
  await choose("de");
  const error = "document.querySelector('#welcome-dialog [role=alert]')";
  await waitFor(`${error}?.checkVisibility() && ${error}.textContent.trim() && !${picker}.disabled`);
  assert.equal(await evaluate(`${picker}.value`),"fr");
  assert.equal(await evaluate("fixture.language + '/' + document.documentElement.lang"),"fr/fr");
  await evaluate("fixture.rejectLanguage = false");
  await choose("de");
  await waitFor("fixture.language === 'de' && document.documentElement.lang === 'de'");
  assert.equal(await evaluate(`Boolean(${error}?.checkVisibility() && ${error}.textContent.trim())`),false);
  await clickVisible(".welcome-releases .welcome-actions .primary");
  await waitFor(`document.activeElement === ${picker} && ${picker}.value === 'de'`);
  await clickVisible('[data-welcome-key="handoff"]');
  assert.equal(await evaluate("document.querySelector('.lp-title').textContent"),await evaluate("CusageLocales.de.lessonHandoff"));
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("lessons from feature screens restore keyboard focus and take the user to the actual launchers", async t => {
  const {evaluate,send,waitFor,clickVisible,openTool} = await openDashboard(t,true,true);
  await clickVisible('[data-lesson="connect"]');
  await waitFor("document.querySelector('#lesson-dialog').open");
  await send("Input.dispatchKeyEvent",{type:"keyDown",key:"Escape",code:"Escape",windowsVirtualKeyCode:27});
  await send("Input.dispatchKeyEvent",{type:"keyUp",key:"Escape",code:"Escape",windowsVirtualKeyCode:27});
  await waitFor("document.activeElement.dataset.lesson === 'connect' && !document.querySelector('#lesson-dialog').open");
  await openTool("#open-launchers");
  await clickVisible('[data-lesson="handoff"]');
  await clickVisible('[data-lp="try"]');
  await waitFor("!document.querySelector('#launchers').hidden && !document.querySelector('dialog[open]')");
  assert.equal(await evaluate("document.activeElement.dataset.launcherAction"), "peers");
});

test("release overview spans skipped versions, can be reopened and keeps unavailable launchers out of actions", async t => {
  const visit = {version:"0.11.0",previousVersion:"0.9.4",presentation:"news"};
  const {evaluate,waitFor,clickVisible,openTool,restartDashboard} = await openDashboard(t,true,false,visit);
  await waitFor("document.querySelector('#welcome-dialog')?.open");
  const versions = "[...document.querySelectorAll('.welcome-version')].map(v => v.textContent)";
  assert.deepEqual(await evaluate(versions), ["0.11.0","0.10.0"]);
  await clickVisible('[data-welcome-key="demo-0.11.0"]');
  assert.equal(await evaluate("document.querySelector('[data-lp=try]').hidden && !!document.querySelector('.lp-mac-only').innerText"),true);
  await clickVisible('[data-lp="exit"]');
  await clickVisible(".welcome-footer button");
  await restartDashboard();
  assert.equal(await evaluate("fixture.welcomeResponse.presentation"),null);
  await openTool("#open-user-guide");
  await clickVisible('[data-open-welcome="news"]');
  assert.deepEqual(await evaluate(versions), ["0.11.0","0.10.0"]);
  await clickVisible('[data-welcome-key="demo-0.10.0"]');
  await clickVisible('[data-lp="try"]');
  await waitFor("!document.querySelector('#sync-center').hidden");
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("the macOS update walkthrough shows the menu bar icon and focuses its switch without enabling it", async t => {
  const visit = {version:"0.13.0",previousVersion:"0.12.1",presentation:"news"};
  function allowMenuBar() { fixture.menuBarAvailable = true; }
  const {evaluate,send,waitFor,clickVisible,openTool,restartDashboard} = await openDashboard(t,true,false,visit,allowMenuBar);
  await waitFor("document.querySelector('#welcome-dialog')?.open");
  const demo = '[data-welcome-key="demo-0.13.0"]';
  await send("Emulation.setEmulatedMedia",{features:[{name:"prefers-reduced-motion",value:"reduce"}]});
  await clickVisible(demo);
  assert.equal(await evaluate("document.querySelector('.lesson-player').dataset.playing"),"false");
  assert.equal(await evaluate("document.querySelector('.lp-current .ls-menu-bar-icon').childElementCount"),3);
  await clickVisible('[data-lp="next"]');
  assert.equal(await evaluate("document.querySelector('.lp-frame.lp-current .ls-highlight').innerText.includes('Atlas')"),true);
  await clickVisible('[data-lp="try"]');
  const focused = "document.activeElement === document.querySelector('#menu-bar-enabled') && !document.activeElement.checked";
  await waitFor(focused);
  await restartDashboard();
  assert.equal(await evaluate("document.querySelector('#welcome-dialog')?.open || false"),false);
  await openTool("#open-user-guide");
  await clickVisible('[data-open-welcome="news"]');
  await clickVisible('[data-welcome-try="menuBar"]');
  await waitFor(focused);
  assert.equal(await evaluate('fixture.calls.some(c => c.action === "menu_bar_set")'),false);
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("an update with only a macOS walkthrough skips the popup on other platforms", async t => {
  const visit = {version:"0.13.0",previousVersion:"0.12.1",presentation:"news"};
  const {evaluate,waitFor,clickVisible,openTool} = await openDashboard(t,true,false,visit);
  await waitFor('fixture.welcomeVisited && fixture.calls.some(c => c.action === "menu_bar_status")');
  assert.equal(await evaluate("document.querySelector('#welcome-dialog')?.open || false"),false);
  await openTool("#open-user-guide");
  await clickVisible('[data-open-welcome="news"]');
  await waitFor("document.querySelector('.welcome-empty')?.checkVisibility()");
  assert.equal(await evaluate("document.querySelector('.welcome-version')"),null);
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("skipping to 0.13.0 keeps earlier release highlights on systems without a menu bar icon", async t => {
  const visit = {version:"0.13.0",previousVersion:"0.12.0",presentation:"news"};
  const {evaluate,waitFor} = await openDashboard(t,true,true,visit);
  await waitFor("document.querySelector('#welcome-dialog')?.open");
  assert.deepEqual(await evaluate("[...document.querySelectorAll('.welcome-version')].map(v => v.textContent)"),["0.12.1"]);
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("the dashboard release highlight spans upgrades, translates and opens the comparison", async t => {
  const visit = {version:"0.14.0",previousVersion:"0.12.0",presentation:"news"};
  const {evaluate,waitFor,clickVisible,openTool} = await openDashboard(t,false,false,visit);
  await waitFor("document.querySelector('#welcome-dialog')?.open");
  assert.deepEqual(await evaluate("[...document.querySelectorAll('.welcome-version')].map(v => v.textContent)"),["0.14.0","0.12.1"]);
  const copy = new Set();
  for (const language of ["en","es","pt","it","de","uk","fr"]) {
    await evaluate(`(() => { const select = document.getElementById('welcome-language-choice');
      select.value = "${language}"; select.dispatchEvent(new Event("change",{bubbles:true})); })()`);
    await waitFor(`fixture.language === "${language}"`);
    const [message, dashboard] = await evaluate("[document.querySelector('.welcome-releases li p').textContent, CusageI18n.t('dashboardHome')]");
    assert.ok(message.includes(dashboard),language);
    copy.add(message);
  }
  assert.equal(copy.size,7);
  await clickVisible(".welcome-footer button");
  await openTool("#open-user-guide");
  await clickVisible('[data-open-welcome="news"]');
  const calls = await evaluate("fixture.calls.length");
  await clickVisible('[data-welcome-key="try-0.14.0"]');
  await waitFor('document.querySelector("#dashboard").checkVisibility() && document.activeElement.id==="dashboard-heading"');
  assert.ok(await evaluate(`fixture.calls.slice(${calls}).every(c => !/(?:^set_|_set$|^remove$|^auth_start$)/.test(c.action))`));
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("chat, browser and editor launch for the selected account", {timeout:45000}, async t => {
  const {evaluate,waitFor} = await openDashboard(t);
  await evaluate(`Object.assign(fixture.records[1],{authenticated:true,code_paired:true,
    verified_email:"second@example.test"}); fixture.poll()`);
  await evaluate(`document.querySelector('[data-select="medium"]').click()`);
  await waitFor(`document.querySelector('.ws-panel')?.textContent.includes('second@example.test')`);
  assert.equal(await evaluate(`document.querySelector('[data-ws-action="bind-window"]').checkVisibility()`),false);
  assert.equal(await evaluate("document.querySelector('#ws-signin-help').open"),false);
  await evaluate(`document.querySelector('#ws-signin-summary').click()`);
  assert.ok(await evaluate(`document.querySelector('#ws-signin-help').open &&
    ['phone','browser','SSO'].every(word=>document.querySelector('#ws-signin-help').innerText.includes(word))`));
  await evaluate(`render(true)`);
  assert.ok(await evaluate("document.querySelector('#ws-signin-help').open"));
  for (const [control, expected] of [['open','workspace_open_default'],['web','workspace_open_web'],['editor','workspace_open_editor']]) {
    await evaluate(`document.querySelector('[data-ws-action="${control}"]').click()`);
    await waitFor(`fixture.calls.some(c=>c.action==="${expected}" && c.params.id==="medium")`);
  }
  await evaluate(`document.querySelector('[data-select="low"]').click();
    document.querySelector('[data-ws-action="open"]').click()`);
  await waitFor(`fixture.calls.some(c=>c.action==="workspace_open_default" && c.params.id==="low")`);
  assert.deepEqual(await evaluate('fixture.calls.filter(c=>c.action.startsWith("workspace_open")).map(c=>c.params.id)'),
    ["medium","medium","medium","low"]);
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("Desktop restart requires consent for each fresh receipt and reports skipped chats", async t => {
  const {evaluate,send,waitFor,clickVisible} = await openDashboard(t);
  const modal = 'document.getElementById("desktop-restart")';
  const open = '[data-ws-action="open"]';
  const calls = 'fixture.calls.filter(c=>c.action==="workspace_open_default").map(c=>c.params)';
  await evaluate(`Object.assign(fixture.records[1], {verified_email:"second@example.test",authenticated:true,code_paired:true});
    const proposal = receipt => ({mode:"restart_required",target:"desktop",pending_count:3,receipt});
    fixture.switchQueue = [proposal("cancelled"),proposal("old"),proposal("new"),
      {mode:"opened",target:"desktop",sidebar_status:"ready",skipped_count:2}]; fixture.poll()`);
  await clickVisible('[data-select="medium"]');
  assert.deepEqual(await evaluate(calls),[]);
  await clickVisible(open);
  await waitFor(`${modal}.open && ${modal}.textContent.includes('second@example.test') && ${modal}.textContent.includes('3')`);
  assert.equal(await evaluate('document.activeElement.value'),'cancel');
  await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Escape',code:'Escape',windowsVirtualKeyCode:27});
  await send('Input.dispatchKeyEvent',{type:'keyUp',key:'Escape',code:'Escape',windowsVirtualKeyCode:27});
  await waitFor(`!${modal}.open && !('wsBusy' in document.body.dataset)`);
  assert.deepEqual(await evaluate(calls),[{id:'medium'}]);
  assert.equal(await evaluate('document.activeElement.dataset.wsAction'),'open');
  await clickVisible(open);
  await waitFor(`${modal}.open`);
  await clickVisible('#desktop-restart [value="restart"]');
  await waitFor(`${modal}.open && ${calls}.length === 3`);
  assert.equal(await evaluate('document.activeElement.value'),'cancel');
  await clickVisible('#desktop-restart [value="restart"]');
  await waitFor(`!${modal}.open && document.querySelector('[data-switch-note]').textContent.includes('2')`);
  assert.deepEqual(await evaluate(calls), [{id:'medium'},{id:'medium'},
    {id:'medium',receipt:'old'},{id:'medium',receipt:'new'}]);
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("the sidebar launches the named Desktop profile by keyboard without losing selection or launching twice", async t => {
  const {evaluate,send,waitFor,clickVisible} = await openDashboard(t);
  await clickVisible('[data-select="long"]');
  const row = '#accounts .account-row[data-ws-section="medium"]';
  const launch = row + ' button[data-ws-action="desktop"]';
  const launchButton = `document.querySelector(${JSON.stringify(launch)})`;
  const activeAccount = 'document.querySelector("#accounts [aria-current=page]").dataset.select';
  const calls = 'fixture.calls.filter(c=>c.action.startsWith("workspace_open")).map(c=>[c.action,c.params])';
  const press = async (key,code,virtualKey) => {
    const text = key === "Enter" ? "\r" : key === " " ? " " : "";
    await send("Input.dispatchKeyEvent",{type:"keyDown",key,code,windowsVirtualKeyCode:virtualKey,text});
    await send("Input.dispatchKeyEvent",{type:"keyUp",key,code,windowsVirtualKeyCode:virtualKey});
  };

  assert.equal(await evaluate(activeAccount),"long");
  await evaluate(`fixture.holdLaunch = true; document.querySelector('[data-select="medium"]').focus()`);
  await press("Tab","Tab",9);
  assert.ok(await evaluate(`${launchButton}?.matches(":focus-visible")`));
  await press("Enter","Enter",13);
  await waitFor('typeof fixture.finishLaunch === "function"');
  // A fresh quota changes the live sidebar DOM while the native app is still starting.
  await evaluate('fixture.records[1].windows[1].used_percent = 95; fixture.poll()');
  await waitFor(`!!document.querySelector('[data-select="medium"] .quota-reading[data-level="low"]')`);
  assert.ok(await evaluate(`document.activeElement === ${launchButton}`));
  assert.equal(await evaluate(`${launchButton}.getAttribute("aria-busy")`),"true");
  await press("Enter","Enter",13);
  await evaluate(`${launchButton}.click()`);
  assert.deepEqual(await evaluate(calls),[["workspace_open_desktop",{id:"medium"}]]);
  assert.equal(await evaluate(activeAccount),"long");
  await evaluate('fixture.holdLaunch = false; fixture.finishLaunch()');
  await waitFor(`!('wsBusy' in document.body.dataset)`);
  await press(" ","Space",32);
  await waitFor(`${calls}.length === 2`);
  assert.deepEqual(await evaluate(calls),[
    ["workspace_open_desktop",{id:"medium"}], ["workspace_open_desktop",{id:"medium"}]
  ]);
  assert.equal(await evaluate(activeAccount),"long");
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("a sidebar Desktop restart requires consent for the clicked account while another account's settings stay open", async t => {
  const {evaluate,waitFor,clickVisible} = await openDashboard(t);
  const launch = '#accounts [data-ws-section="medium"] [data-ws-action="desktop"]';
  const modal = 'document.getElementById("desktop-restart")';
  const calls = 'fixture.calls.filter(c=>c.action.startsWith("workspace_open")).map(c=>[c.action,c.params])';
  await evaluate(`Object.assign(fixture.records[1], {authenticated:true,code_paired:true,verified_email:"second@example.test"});
    const proposal = receipt => ({mode:"restart_required",target:"desktop",pending_count:2,receipt});
    fixture.switchQueue = [proposal("cancelled"),proposal("selected-window")]; fixture.poll()`);
  await clickVisible('[data-select="low"]');
  await clickVisible('[data-page="settings"]');
  await evaluate('document.getElementById("account-name").value = "My unsaved edit"');
  await clickVisible(launch);
  await waitFor(`${modal}.open && document.getElementById("desktop-restart-detail").textContent.includes("second@example.test")`);
  assert.equal(await evaluate('document.activeElement.value'),"cancel");
  await clickVisible('#desktop-restart [value="cancel"]');
  await waitFor(`!${modal}.open && !('wsBusy' in document.body.dataset)`);
  assert.deepEqual(await evaluate(calls),[["workspace_open_desktop",{id:"medium"}]]);
  assert.ok(await evaluate(`document.activeElement.matches(${JSON.stringify(launch)})`));
  await clickVisible(launch);
  await waitFor(`${modal}.open`);
  await clickVisible('#desktop-restart [value="restart"]');
  await waitFor(`!${modal}.open && !('wsBusy' in document.body.dataset)`);
  assert.deepEqual(await evaluate(calls),[
    ["workspace_open_desktop",{id:"medium"}], ["workspace_open_desktop",{id:"medium"}],
    ["workspace_open_desktop",{id:"medium",receipt:"selected-window"}]
  ]);
  assert.deepEqual(await evaluate(`[document.querySelector("#accounts [aria-current=page]").dataset.select,
    document.getElementById("account-name").value]`),["low","My unsaved edit"]);
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("overlapping sidebar launches ask separately before restarting each profile", async t => {
  const {evaluate,waitFor,clickVisible} = await openDashboard(t);
  const modalDetail = 'document.querySelector("#desktop-restart[open] #desktop-restart-detail")?.textContent';
  const calls = 'fixture.calls.filter(c=>c.action==="workspace_open_desktop").map(c=>c.params)';
  await evaluate(`const ids = ["medium","low"];
    fixture.switchQueue = ids.map(id=>({mode:"restart_required",target:"desktop",pending_count:1,receipt:id+"-receipt"}));
    for (const id of ids) {
      document.querySelector('#accounts [data-ws-section="'+id+'"] [data-ws-action="desktop"]').click();
    }`);
  await waitFor(`${modalDetail}?.includes("medium")`);
  await clickVisible('#desktop-restart [value="restart"]');
  await waitFor(`${modalDetail}?.includes("low")`);
  assert.equal(await evaluate('document.activeElement.value'),"cancel");
  await clickVisible('#desktop-restart [value="cancel"]');
  await waitFor(`!('wsBusy' in document.body.dataset)`);
  assert.deepEqual(await evaluate(calls),[{id:"medium"},{id:"low"},{id:"medium",receipt:"medium-receipt"}]);
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("linking an open Desktop window previews the profile exchange and binds only the confirmed selection", async t => {
  const {evaluate,waitFor,clickVisible} = await openDashboard(t,false,true);
  await evaluate(`Object.assign(fixture.records[1], {verified_email:"second@example.test",authenticated:true,code_paired:true});
    fixture.poll()`);
  await clickVisible('[data-select="medium"]');
  const action = '[data-ws-action="bind-window"]';
  const dialog = 'document.getElementById("desktop-binding")';
  const calls = 'fixture.calls.filter(c=>c.action==="workspace_bind_window").map(c=>c.params)';
  await clickVisible(action);
  await waitFor(`${dialog}.open && document.querySelector("#binding-apply").hidden && ${dialog}.textContent.includes("second@example.test")`);
  await clickVisible('#desktop-binding [value="cancel"]');
  await waitFor(`!${dialog}.open && !('wsBusy' in document.body.dataset)`);
  await evaluate(`fixture.bindingChoices = [
    {owner_id:"work",owner_name:"Work",receipt:"one"},
    {owner_id:"travel",owner_name:"Travel <Desk>",receipt:"two"}
  ]`);
  await clickVisible(action);
  await waitFor(`${dialog}.open && document.querySelector("#binding-detail").textContent.includes("Work")`);
  assert.equal(await evaluate('document.activeElement.value'),'cancel');
  await clickVisible('#desktop-binding [value="cancel"]');
  await waitFor(`!${dialog}.open && !('wsBusy' in document.body.dataset)`);
  assert.deepEqual(await evaluate(calls),[]);
  await clickVisible(action);
  await waitFor(`${dialog}.open`);
  await evaluate(`const pick=document.querySelector("#binding-window");pick.selectedIndex=1;pick.dispatchEvent(new Event("change"))`);
  assert.match(await evaluate('document.querySelector("#binding-detail").textContent'),/Travel <Desk>/);
  await clickVisible('#binding-apply');
  await waitFor(`!${dialog}.open && ${calls}.length===1`);
  assert.deepEqual(await evaluate(calls),[{id:'medium',receipt:'two'}]);
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("dark quota bars follow the sidebar thresholds on a darker workspace", async t => {
  const {send,evaluate,waitFor} = await openDashboard(t);
  const theme = value => send("Emulation.setEmulatedMedia",{features:[
    {name:"prefers-color-scheme",value}, {name:"forced-colors",value:"none"}
  ]});
  await theme("dark");
  await evaluate(`const windows = fixture.records[1].windows;
    windows[0].used_percent = 54;
    windows[1].used_percent = 55;
    fixture.records.find(a => a.id === "low").windows[1].used_percent = 85;
    windows.push({...windows[1],key:"seven_day_sonnet",used_percent:85},
                 {...windows[1],key:"seven_day_opus",reset_at:1});
    fixture.poll()`);
  await evaluate(`document.querySelector('[data-select="medium"]').click()`);
  await waitFor(`document.documentElement.dataset.theme === "dark" && document.querySelectorAll(".meter").length === 4`);
  const samples = await evaluate(`Array.from(document.querySelectorAll(".meter progress"), bar => {
    const fill = document.querySelector('.quota-reading[data-level="' + bar.dataset.level + '"] .quota-track i');
    return [bar.value,bar.dataset.level,getComputedStyle(bar).color,getComputedStyle(fill).backgroundColor,getComputedStyle(bar).backgroundColor];
  })`);
  assert.deepEqual(samples.map(([value,level]) => [value,level]), [[46,"high"],[45,"medium"],[15,"low"]]);
  assert.equal(new Set(samples.map(sample => sample[2])).size,3);
  for (const [,level,fill,sidebarFill,track] of samples) {
    assert.equal(sidebarFill,fill,level + " uses the same fill in the account list and detail view");
    assertContrast(fill,track,3,level + " quota fill against its track");
    const channels = fill.match(/\d+/g).map(Number);
    assert.ok(Math.max(...channels) > Math.min(...channels),level + " fill must have color");
  }
  const [workspace,rail] = await evaluate(`["#workspace",".rail"].map(selector => {
    let element = document.querySelector(selector);
    while (getComputedStyle(element).backgroundColor === "rgba(0, 0, 0, 0)") element = element.parentElement;
    return getComputedStyle(element).backgroundColor;
  })`);
  const channels = color => color.match(/\d+/g).map(Number);
  assert.ok(channels(workspace).every((value,i) => value < channels(rail)[i]),"workspace darker than sidebar");
  await theme("light");
  await waitFor(`document.documentElement.dataset.theme === "light"`);
  const light = await evaluate(`Array.from(document.querySelectorAll(".meter progress"),bar => getComputedStyle(bar).color)`);
  assert.notEqual(light[0],light[1]);
  assert.equal(light[1],light[2],"light theme retains its weekly color for model windows");
});

test("dark text, keyboard focus and primary actions remain legible", async t => {
  const {send,evaluate,waitFor,openMenu,openTool} = await openDashboard(t,false,true);
  await send("Emulation.setEmulatedMedia",{features:[
    {name:"prefers-color-scheme",value:"dark"}, {name:"forced-colors",value:"none"}
  ]});
  await evaluate('document.querySelector(\'[data-select="medium"]\').click()');
  await waitFor('document.documentElement.dataset.theme === "dark" && document.querySelector(".meter .timestamp")?.checkVisibility()');

  async function colors(selector, background, property = "color", pseudo = null) {
    return evaluate(`(() => {
      const node = document.querySelector(${JSON.stringify(selector)});
      if (!node?.checkVisibility()) throw Error("Missing visible contrast sample " + ${JSON.stringify(selector)});
      let surface = document.querySelector(${JSON.stringify(background)});
      while (getComputedStyle(surface).backgroundColor === "rgba(0, 0, 0, 0)") surface = surface.parentElement;
      return [getComputedStyle(node, ${JSON.stringify(pseudo)})[${JSON.stringify(property)}], getComputedStyle(surface).backgroundColor];
    })()`);
  }
  const selected = ".account[aria-current=page]";
  for (const [selector,surface] of [
    [selected + " .quota-reading",selected], [selected + " .quota-reading b",selected],
    [".meter .timestamp",".meter"], [".meter .source",".meter"]
  ]) {
    assertContrast(...await colors(selector,surface),7,selector);
  }
  assertContrast(...await colors(".account-row:has("+selected+")",".rail","backgroundColor","::before"),3,"selected account indicator");
  const launch = '.account-row:has('+selected+') [data-ws-action="desktop"]';
  assertContrast(...await colors(launch,launch),3,"sidebar Desktop icon");
  assertContrast(...await colors("#search",".search","color","::placeholder"),4.5,"search placeholder");
  await evaluate('document.querySelector("#search").focus()');
  assert.notEqual(await evaluate('getComputedStyle(document.querySelector(".search")).outlineStyle'),"none");
  assertContrast(...await colors(".search",".rail","outlineColor"),3,"focused search outline");

  await openMenu();
  assertContrast(...await colors("#open-launchers","#open-launchers"),4.5,"menu navigation");
  await openTool("#open-launchers");
  const action = '#launchers [data-launcher-action="add"]';
  await waitFor('document.querySelector("#open-launchers").getAttribute("aria-current") === "page" && !CusageLaunchers.busy');
  assertContrast(...await colors("#open-app-menu","#open-app-menu"),4.5,"sidebar navigation");
  const [text,fill] = await colors(action,action);
  assertContrast(text,fill,4.5,"primary action");
  assert.ok(new Set(fill.match(/\d+/g)).size > 1,"primary action has a colored fill");
});

test("the Appearance zoom picker scales every account and survives reopening the dashboard", async t => {
  const {send,evaluate,waitFor,openMenu,clickVisible} = await openDashboard(t);
  await clickVisible('[data-select="long"]');
  await clickVisible('[data-page="settings"]');
  const zoom = 'document.querySelector("#zoom-choice")';
  const zoomPickers = `Array.from(document.querySelectorAll('select[id*="zoom"]'), select => select.id)`;
  const height = 'document.querySelector(".brand-mark").getBoundingClientRect().height';
  const original = await evaluate(height);
  assert.deepEqual(await evaluate(zoomPickers),["zoom-choice"]);
  await evaluate('document.querySelector("#account-name").value = "Unsubmitted rename"');
  const select = (id,value) => evaluate(`(() => {
    const choice = document.getElementById(${JSON.stringify(id)});
    choice.value = ${JSON.stringify(value)};
    choice.dispatchEvent(new Event("change",{bubbles:true}));
  })()`);
  await openMenu();
  assert.ok(await evaluate(`${zoom}.closest('[aria-labelledby="app-menu-preferences"]') && ${zoom}.checkVisibility()`));
  assert.ok(await evaluate(`${zoom}.getAttribute("aria-describedby") === "zoom-scope"
    && document.getElementById("zoom-scope").innerText === CusageLocales.en.interfaceZoomScope`));
  assert.equal(await evaluate(`${zoom}.value`),"100");
  await select("theme-choice","dark");
  await select("zoom-choice","125");
  await waitFor(`${height} === ${original * 1.25} && localStorage.getItem("cusage-zoom") === "125"`);
  await clickVisible("#app-menu-back");
  assert.equal(await evaluate('document.querySelector("#account-name").value'),"Unsubmitted rename");
  await clickVisible('[data-select="medium"]');
  await clickVisible('[data-page="settings"]');
  assert.ok(await evaluate(`document.querySelector("#content h1").textContent === "medium" && ${height} === ${original * 1.25}`));
  assert.deepEqual(await evaluate(zoomPickers),["zoom-choice"]);
  await openMenu();
  assert.equal(await evaluate(`${zoom}.value`),"125");
  await select("zoom-choice","150");
  await waitFor(`${height} === ${original * 1.5}`);
  await select("language-choice","uk");
  await waitFor(`document.documentElement.lang === "uk" && !document.querySelector("#language-choice").disabled`);
  assert.equal(await evaluate(`${zoom}.getAttribute("aria-label")`),await evaluate("CusageLocales.uk.interfaceZoom"));
  assert.equal(await evaluate('document.getElementById("zoom-scope").innerText'),await evaluate("CusageLocales.uk.interfaceZoomScope"));
  assert.equal(await evaluate(`${zoom}.value`),"150");

  // Destroy the original document. Only preferences written to storage can survive this.
  await send("Page.navigate",{url:"about:blank"});
  await waitFor("location.href === 'about:blank'");
  await send("Page.navigate",{url:new URL("../ui/index.html",import.meta.url).href});
  await waitFor(`${zoom}?.value === "150" && ${height} === ${original * 1.5}`);
  assert.equal(await evaluate('document.querySelector("#theme-choice").value'),"dark");

  const accelerator = await evaluate('/Mac/.test(navigator.platform)') ? 4 : 2;
  async function shortcut(key,code,virtual,modifiers = accelerator) {
    for (const type of ["rawKeyDown","keyUp"])
      await send("Input.dispatchKeyEvent",{type,key,code,modifiers,windowsVirtualKeyCode:virtual});
  }
  await shortcut("-","Minus",189);
  await waitFor(`${zoom}.value === "125" && ${height} === ${original * 1.25}`);
  await shortcut("+","Equal",187,accelerator | 8);
  await waitFor(`${zoom}.value === "150"`);
  await shortcut("0","Digit0",48);
  await waitFor(`${zoom}.value === "100" && ${height} === ${original}`);
  await shortcut("-","Minus",189,2 | 4); // Ctrl and Command together.
  assert.equal(await evaluate(`${zoom}.value`),"100");
  const wheel = await evaluate(`(() => {
    const choice = ${zoom};
    const scroll = (deltaY,modifiers) => {
      const event = new WheelEvent("wheel",{deltaY,cancelable:true,ctrlKey:true,...modifiers});
      window.dispatchEvent(event);
      return [event.defaultPrevented,choice.value];
    };
    const unrelated = scroll(-100,{shiftKey:true});
    for (let i = 0; i < 9; i++) scroll(-10);
    const partial = choice.value;
    return {unrelated, partial, full:scroll(-10), reverse:scroll(3,{deltaMode:WheelEvent.DOM_DELTA_LINE})};
  })()`);
  assert.deepEqual(wheel,{unrelated:[false,"100"], partial:"100", full:[true,"110"], reverse:[true,"100"]});
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("desktop zoom works without accounts and the focused menu picker stays reachable at maximum scale", async t => {
  const {send,evaluate,waitFor,openMenu} = await openDashboard(t,true);
  const resize = (width,height) => send("Emulation.setDeviceMetricsOverride",{width,height,deviceScaleFactor:1,mobile:false});
  await send("Page.addScriptToEvaluateOnNewDocument",{source:`
    window.fixture.zoomRequests = [];
    window.__TAURI__.webview = {getCurrentWebview: () => ({
      setZoom: async factor => {
        fixture.zoomRequests.push(factor);
        if (fixture.holdZoom) await new Promise(resolve => {fixture.finishZoom = resolve;});
      }
    })};
  `});
  await evaluate("localStorage.setItem('cusage-zoom','200')");
  // The minimum native window (590 by 500) has half as many CSS pixels at 200%.
  await resize(295,250);
  await send("Page.reload");
  const zoom = 'document.querySelector("#zoom-choice")';
  await waitFor(`${zoom}?.value === "200" && window.fixture?.zoomRequests?.at(-1) === 2`);
  assert.equal(await evaluate('getComputedStyle(document.documentElement).zoom'),"1","CSS and native zoom must not multiply");
  await openMenu();
  assert.equal(await evaluate('fixture.records.length'),0);
  assert.ok(await evaluate(`(() => {
    const choice = ${zoom};
    choice.scrollIntoView({block:"center"});
    const r = choice.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && r.left >= 0 && r.right <= innerWidth &&
      document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2) === choice;
  })()`),"the zoom menu can be reached and selected at the maximum scale");
  await evaluate(`${zoom}.value = "100"; ${zoom}.dispatchEvent(new Event("change",{bubbles:true}))`);
  await waitFor("fixture.zoomRequests.at(-1) === 1 && localStorage.getItem('cusage-zoom') === '100'");
  await resize(1080,745);
  await evaluate('document.querySelector("#theme-choice").focus()');
  for (const type of ["rawKeyDown","keyUp"])
    await send("Input.dispatchKeyEvent",{type,key:"Tab",code:"Tab",windowsVirtualKeyCode:9});
  assert.ok(await evaluate(`document.activeElement === ${zoom}`));
  await evaluate(`const choice = ${zoom};
    fixture.holdZoom = true; choice.value = "200";
    choice.dispatchEvent(new Event("change",{bubbles:true}));`);
  await waitFor("fixture.zoomRequests.at(-1) === 2 && !!fixture.finishZoom");
  // A native zoom collapses the sidebar before setZoom resolves and changes the scrolling container.
  await resize(540,373);
  await evaluate("fixture.finishZoom()");
  await waitFor(`(() => {
    const selected = document.activeElement, r = selected.getBoundingClientRect();
    return selected.id === "zoom-choice" && r.top >= 0 && r.bottom <= innerHeight && document.documentElement.scrollWidth <= innerWidth + 1;
  })()`);
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("sidebar shows both quotas, accessible names and bounded account rows across translated layouts", {timeout:45000}, async t => {
  const {send,evaluate,waitFor,openMenu,clickVisible} = await openDashboard(t);
  await clickVisible('[data-select="long"]');
  await evaluate(`fixture.records[1].name = "marta+studio@northshore-mail.example.test";
    fixture.records[5].name = "hi@ox.test";
    fixture.records[3].name = "long-alias-".repeat(5) + "user@" + "regional-support-domain.".repeat(5) + "example.test";
    fixture.records[2].windows[1].used_percent = 99.9; fixture.poll()`);
  await waitFor(`document.querySelector('[data-select="medium"] .account-domain')?.textContent === "@northshore-mail.example.test"`);
  assert.equal(await evaluate('document.querySelectorAll("#accounts ul > li.account-row").length'),6);
  const addInsets = await evaluate(`(() => {
    const button = document.querySelector('#add').getBoundingClientRect();
    const mark = document.querySelector('#add .plus-mark').getBoundingClientRect();
    return [mark.left - button.left, button.right - mark.right, mark.top - button.top, button.bottom - mark.bottom];
  })()`);
  assert.equal(addInsets[0], addInsets[1]);
  assert.equal(addInsets[2], addInsets[3]);
  await openMenu();
  const wrapStates = new Set();
  for (const width of [295,590,800]) {
    await send("Emulation.setDeviceMetricsOverride",{width,height:760,deviceScaleFactor:1,mobile:false});
    for (const language of ["en","es","pt","it","de","uk","fr"]) {
      await evaluate(`(() => { const input = document.querySelector("#language-choice");
        input.value = "${language}"; input.dispatchEvent(new Event("change")); })()`);
      await waitFor(`document.documentElement.lang === "${language}" && !document.querySelector("#language-choice").disabled`);
      const snapshot = await evaluate(`(${readSidebar})()`);
      const {rows,errors,full,decimal,tiny,zero,waiting,ended,overflow} = snapshot;
      const layout = language + " at " + width + "px";
      assert.deepEqual(errors,[],layout);
      assert.ok(overflow <= 1,layout + " page overflow " + overflow);
      assert.deepEqual(rows.long.values,[decimal,full]);
      assert.ok(rows.long.label.startsWith(rows.long.name));
      assert.deepEqual(rows.medium.parts,["marta+studio","@northshore-mail.example.test"]);
      wrapStates.add(rows.medium.wrapped);
      assert.deepEqual(rows.partial.parts,["hi","@ox.test"]);
      assert.equal(rows.partial.wrapped,false,layout + " short email stays on one line");
      assert.equal(rows.missing.wrapped,true,layout + " long email wraps at the domain");
      assert.deepEqual(rows.low.values,[zero,tiny]);
      assert.ok(rows.expired.label.includes(ended));
      assert.ok(rows.missing.label.includes(waiting));
      assert.deepEqual(rows.expired.values,["—","—"]);
      assert.deepEqual(rows.missing.values,["—","—"]);
      assert.equal(rows.partial.values[0],"—");
      const expected = {
        long:[["high",80.5],["high",100]], medium:[["high",55],["medium",30]], low:[["low",0],["low",0.1]],
        partial:[["unknown",0],["medium",45]], expired:[["unknown",0],["unknown",0]],
        missing:[["unknown",0],["unknown",0]]
      };
      for (const [id,periods] of Object.entries(expected)) {
        assert.equal(rows[id].bars.length,2);
        for (const [index,[level,remaining]] of periods.entries()) {
          const bar = rows[id].bars[index];
          const label = layout + " " + id + " period " + index;
          assert.equal(bar.level,level,label);
          assert.ok(bar.decorative && bar.width > 0,label);
          assert.ok(Math.abs(bar.fill - bar.width * remaining / 100) < 2,label + " inaccurate fill " + bar.fill);
          assert.equal(bar.fill > 0,remaining > 0,label + " tiny positive and zero quotas stay distinct");
        }
      }
    }
  }
  assert.equal(wrapStates.size,2,"the same address wraps or fits on one line as the sidebar width changes");
  await clickVisible("#app-menu-back");
  await evaluate(`document.querySelector('[data-select="medium"]').focus();
    fixture.records[1].windows[1].used_percent = 95; fixture.poll()`);
  await waitFor(`!!document.querySelector('[data-select="medium"] .quota-reading[data-level="low"]')`);
  assert.equal(await evaluate("document.activeElement.dataset.select"),"medium");
  await evaluate(`document.querySelector('[data-page="settings"]').click();
    const input = document.querySelector("#account-name");
    input.focus(); input.value="Unsaved rename"; input.setSelectionRange(2,7);
    fixture.records[0].name="Server rename"; fixture.poll()`);
  await waitFor(`document.querySelector("#account-name").defaultValue === "Server rename"`);
  assert.deepEqual(await evaluate(`[document.activeElement.id, document.activeElement.value,
    document.activeElement.selectionStart, document.activeElement.selectionEnd]`),
    ["account-name","Unsaved rename",2,7]);

});

test("compact sidebar gives accounts the available height and keeps sync and the app menu within reach", async t => {
  const {send,evaluate,waitFor,openMenu,clickVisible} = await openDashboard(t,false,true,undefined,() => {
    fixture.update = {mode:"self",stage:"available",current:"1.0.0",version:"1.0.1"};
  });
  await waitFor('document.querySelector("#open-app-menu .update-dot").checkVisibility()');
  await evaluate(`fixture.records.push(...Array.from({length:28},(_,i) => ({
    ...fixture.records[1],id:'more-'+i,name:'team-member-'+i+'@example.test'
  }))); fixture.poll()`);
  await waitFor('document.querySelectorAll("#accounts [data-select]").length === 34');
  for (const [width,height] of [[1080,680],[800,500],[704,416]]) {
    // The last dimensions represent an 880 x 520 native viewport at 125% webview zoom.
    await send("Emulation.setDeviceMetricsOverride",{width,height,deviceScaleFactor:1,mobile:false});
    const snapshot = await evaluate(`(() => {
      const rail = document.querySelector('.rail'), accounts = document.getElementById('accounts');
      const footer = rail.querySelector('.rail-footer');
      const heading = rail.querySelector('#account-list-heading').getBoundingClientRect(), add = rail.querySelector('#add').getBoundingClientRect();
      const list = accounts.getBoundingClientRect(), bar = footer.getBoundingClientRect();
      return {actions:[...footer.querySelectorAll('button')].filter(b=>b.checkVisibility()).map(b=>b.id),
        list:list.height, scrollable:accounts.scrollHeight>accounts.clientHeight,
        headerAligned:Math.abs((heading.y+heading.height/2)-(add.y+add.height/2))<=1,
        panes:[...document.querySelector('.shell').children].map(el => el.tagName),
        typicalRow:accounts.querySelector('[data-ws-section="medium"]').getBoundingClientRect().height,
        footer:bar.height,
        docked:list.bottom<=bar.top+1 && bar.bottom<=innerHeight+1 && rail.scrollHeight<=rail.clientHeight+1,
        hiddenTools:[...document.querySelectorAll('#open-cli-help,#open-launchers,#open-user-guide,#open-updates,#theme-choice,#language-choice,#zoom-choice')].every(b=>!b.checkVisibility())};
    })()`);
    assert.deepEqual(snapshot.actions,["open-sync","open-app-menu"]);
    assert.deepEqual(snapshot.panes,["ASIDE","MAIN"],"account controls stay in the same sidebar");
    assert.ok(snapshot.headerAligned,"the list heading and add control share a line");
    assert.ok(snapshot.typicalRow <= 60,`a short account occupies ${snapshot.typicalRow}px at ${width}px`);
    assert.ok(snapshot.list >= height * .45 && snapshot.scrollable && snapshot.docked,`account list at ${width}×${height}: ${JSON.stringify(snapshot)}`);
    assert.ok(snapshot.footer <= 84 && snapshot.hiddenTools,JSON.stringify(snapshot));
    await evaluate('document.querySelector("#accounts .account-row:last-child [data-select]").scrollIntoView({block:"nearest"})');
    assert.ok(await evaluate(`document.querySelector('#accounts').scrollTop > 0 &&
      document.querySelector('#accounts .account-row:last-child [data-select]').getBoundingClientRect().bottom <= document.querySelector('.rail-footer').getBoundingClientRect().top + 1`));
  }
  await evaluate(`const filter = document.querySelector("#search"); filter.value = "team-member-27"; filter.dispatchEvent(new Event("input"))`);
  await waitFor('document.querySelector("#account-count").textContent === "1 / 34" && document.querySelectorAll("#accounts [data-select]").length === 1');
  await evaluate('filter.value = "unmatched@example.test"; filter.dispatchEvent(new Event("input"))');
  await waitFor('document.querySelector("#account-count").textContent === "0 / 34" && document.querySelector("#accounts .rail-note")?.textContent === CusageI18n.t("noMatch")');
  assert.equal(await evaluate('document.querySelector("#accounts .account-group")'),null);
  await evaluate('filter.value = ""; filter.dispatchEvent(new Event("input"))');
  await waitFor('document.querySelector("#account-count").textContent === "34"');
  // A regular rail, the narrowest two-column rail and a native 590px window at 200% zoom.
  for (const width of [1080,704,295]) {
    await send("Emulation.setDeviceMetricsOverride",{width,height:640,deviceScaleFactor:1,mobile:false});
    for (const language of ["es","pt","it","de","uk","fr","en"]) {
      await evaluate(`(() => {
        const select = document.getElementById('language-choice');
        select.value = ${JSON.stringify(language)};
        select.dispatchEvent(new Event('change', {bubbles:true}));
      })()`);
      const footer = await evaluate(`(() => {
        const bar = document.querySelector('.rail-footer');
        const [sync,menu] = bar.querySelectorAll('button');
        const dot = menu.querySelector('.update-dot').getBoundingClientRect();
        const contained = (box, outer) => box.left >= outer.left - 1 && box.right <= outer.right + 1 &&
          box.top >= outer.top - 1 && box.bottom <= outer.bottom + 1;
        const fits = button => {
          const label = button.querySelector('[data-i18n]');
          if (!label?.checkVisibility() || label.scrollWidth > label.clientWidth + 1) return false;
          const range = document.createRange();
          range.selectNodeContents(label);
          const rects = [...range.getClientRects()];
          return rects.length === 1 && rects.every(rect => rect.width > 0 && rect.height > 0 &&
            contained(rect, button.getBoundingClientRect()) &&
            (rect.right <= dot.left || rect.left >= dot.right || rect.bottom <= dot.top || rect.top >= dot.bottom));
        };
        const a = sync.getBoundingClientRect(), b = menu.getBoundingClientRect();
        const outer = bar.getBoundingClientRect();
        const icons = [sync,menu].map(button => button.querySelector('.preference-icon').getBoundingClientRect());
        const labels = [sync,menu].map(button => button.querySelector('[data-i18n]').getBoundingClientRect());
        const fullWidth = button => Math.abs(button.left - outer.left) < 1 && Math.abs(button.right - outer.right) < 1;
        const locale = CusageLocales[${JSON.stringify(language)}];
        return {labels:[sync.innerText.trim(),menu.innerText.trim()],
          expected:[locale.syncMenu,locale.menuLabel], fits:fits(sync) && fits(menu),
          stacked:a.bottom <= b.top && fullWidth(a) && fullWidth(b),
          icons:icons.every((icon,i) => icon.width > 0 && icon.height > 0 && contained(icon,[a,b][i]) && icon.right <= labels[i].left),
          aligned:Math.abs(icons[0].left - icons[1].left) < 1 && Math.abs(labels[0].left - labels[1].left) < 1,
          badge:dot.width > 0 && dot.height > 0 && contained(dot,b),
          accessibleMenu:menu.getAttribute('aria-label')};
      })()`);
      const context = `${language} at ${width}px: ${JSON.stringify(footer)}`;
      assert.deepEqual(footer.labels,footer.expected,context);
      if (language === "uk") assert.deepEqual(footer.labels,["Синхронізація","Меню"],context);
      assert.ok(footer.accessibleMenu?.includes(footer.labels[1]) && footer.accessibleMenu.includes("1.0.1"),context);
      assert.ok(footer.fits && footer.stacked && footer.icons && footer.aligned && footer.badge,context);
    }
  }
  await send("Emulation.setDeviceMetricsOverride",{width:1080,height:760,deviceScaleFactor:1,mobile:false});
  await evaluate('document.querySelector("#open-sync").focus()');
  const press = async (key,virtual) => {
    await send("Input.dispatchKeyEvent",{type:"keyDown",key,code:key,windowsVirtualKeyCode:virtual,text:key==="Enter" ? "\r" : ""});
    await send("Input.dispatchKeyEvent",{type:"keyUp",key,code:key,windowsVirtualKeyCode:virtual});
  };
  await press("Tab",9);
  await waitFor('document.querySelector("#open-app-menu").matches(":focus-visible")');
  await press("Enter",13);
  await waitFor('document.querySelector("#app-menu").checkVisibility() && document.activeElement.id==="app-menu-heading"');
  assert.ok(await evaluate(`["language-choice","theme-choice","zoom-choice","open-launchers","open-user-guide","open-cli-help","open-updates"].every(id=>document.querySelector('#app-menu #'+id)?.checkVisibility())`));
  for (const theme of ["light","dark"]) {
    await send("Emulation.setEmulatedMedia",{features:[{name:"prefers-color-scheme",value:theme}]});
    await waitFor(`document.documentElement.dataset.theme === "${theme}"`);
    await send("Input.dispatchMouseEvent",{type:"mouseMoved",x:0,y:0});
    const idle = await evaluate('getComputedStyle(document.querySelector("#open-updates")).backgroundColor');
    const hoverColors = [];
    for (const id of ["open-launchers","open-user-guide","open-cli-help","open-updates"]) {
      const [x,y] = await evaluate(`(() => {
        const button=document.getElementById("${id}");
        button.scrollIntoView({block:"nearest"});
        const r=button.getBoundingClientRect(); return [r.right-6,r.y+r.height/2];
      })()`);
      await send("Input.dispatchMouseEvent",{type:"mouseMoved",x,y});
      await waitFor(`document.getElementById("${id}").matches(":hover")`);
      hoverColors.push(await evaluate(`getComputedStyle(document.getElementById("${id}")).backgroundColor`));
    }
    assert.equal(new Set(hoverColors).size,1,theme+" utility rows have the same hover");
    assert.notEqual(hoverColors[0],idle,theme+" hover is visible at the row edge");
  }
  await press("Escape",27);
  await waitFor('!document.querySelector("#app-menu").checkVisibility() && document.activeElement.id==="open-app-menu"');
  await clickVisible("#open-sync");
  await waitFor('document.querySelector("#sync-center").checkVisibility()');
  await openMenu();
  await clickVisible("#app-menu-back");
  await waitFor('document.querySelector("#sync-center").checkVisibility()');
  await send("Emulation.setDeviceMetricsOverride",{width:320,height:600,deviceScaleFactor:1,mobile:false});
  await openMenu();
  assert.ok(await evaluate('document.documentElement.scrollWidth<=innerWidth+1 && document.querySelector("#zoom-choice").checkVisibility()'));
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("an available update marks the closed app menu and the dialog restores menu focus", async t => {
  const {send,evaluate,waitFor,openMenu,clickVisible} = await openDashboard(t,true);
  await send("Page.addScriptToEvaluateOnNewDocument",{source:`fixture.update={mode:'self',stage:'available',current:'1.0.0',version:'1.0.1'}`});
  await send("Page.reload");
  await waitFor('document.querySelector("#open-app-menu .update-dot")?.checkVisibility()');
  assert.ok(await evaluate('!document.querySelector("#open-updates").checkVisibility() && !document.querySelector("#app-menu").checkVisibility()'));
  await openMenu();
  assert.ok(await evaluate('document.querySelector("#open-updates .update-dot").checkVisibility()'));
  await clickVisible("#open-updates");
  await waitFor('document.querySelector("#updates-panel").matches(":modal")');
  await clickVisible("#updates-close");
  await waitFor('!document.querySelector("#updates-panel").open && document.activeElement.id==="open-updates" && document.activeElement.checkVisibility()');
});

const guideActive = `document.querySelector("#workspace #cli-guide").checkVisibility()
  && document.querySelector('#open-cli-help').getAttribute("aria-current") === "page"`;
const commands = `Array.from(document.querySelectorAll("#cli-guide .cli-command code"), e => e.textContent)`;

test("CLI menu opens in the workspace and preserves the account across polls, translations and Updates", {timeout:45000}, async t => {
  const {send,evaluate,waitFor,openMenu,openTool,clickVisible} = await openDashboard(t);
  await send("Emulation.setDeviceMetricsOverride",{width:1100,height:760,deviceScaleFactor:1,mobile:false});
  await evaluate(`document.querySelector('[data-select="medium"]').click();
    document.querySelector('[data-page="settings"]').click();
    document.querySelector("#account-name").value = "My unsaved draft"`);
  await openTool("#open-cli-help");
  await waitFor(`${guideActive} && ${commands}.includes("cusage show medium") && ${commands}.includes("cusage refresh medium")`);
  assert.ok(await evaluate(`(() => {
    const menu = document.querySelector("#app-menu #open-cli-help");
    const panel = document.getElementById(menu.getAttribute("aria-controls")).getBoundingClientRect();
    const rail = document.querySelector(".rail").getBoundingClientRect();
    const workspace = document.querySelector("#workspace").getBoundingClientRect();
    return panel.width > 0 && panel.left >= rail.right - 1 && panel.right <= workspace.right + 1;
  })()`),"CLI guide should render to the right of the sidebar within the workspace");
  assert.deepEqual(await evaluate(`[document.querySelector("#app-menu #open-cli-help").hasAttribute("aria-haspopup"),
    !!document.querySelector("dialog:modal"), !!document.querySelector("#accounts [aria-current=page]"),
    document.querySelector("#cli-title").checkVisibility(), getComputedStyle(document.querySelector(".shell")).filter]`),
    [false,false,false,true,"none"]);

  await evaluate(`fixture.records[1].windows[0].used_percent = 100; fixture.poll()`);
  await waitFor(`!!document.querySelector('[data-select="medium"] .quota-reading[data-level="low"]')`);
  assert.ok(await evaluate(`${guideActive} && ${commands}.includes("cusage watch medium --interval 5")`));
  await openMenu();
  await evaluate(`const language = document.querySelector("#language-choice");
    language.value = "uk"; language.dispatchEvent(new Event("change"))`);
  await waitFor('document.documentElement.lang === "uk"');
  await openTool("#open-cli-help");
  await waitFor(`document.documentElement.lang === "uk"
    && document.querySelector("#cli-title").textContent === CusageHelpLocales.uk.title`);
  assert.ok(await evaluate(`${guideActive} && ${commands}.includes("cusage show medium")`));

  // Hosted macOS runners can enable Reduce Transparency. Exercise both preferences explicitly.
  const transparency = value => send("Emulation.setEmulatedMedia", {features:[
    {name:"prefers-reduced-transparency",value}, {name:"forced-colors",value:"none"}
  ]});
  await transparency("no-preference");
  await openTool("#open-updates");
  await waitFor(`document.querySelector("#updates-panel").matches(":modal")`);
  assert.deepEqual(await evaluate(`[getComputedStyle(document.querySelector(".shell")).filter,
    getComputedStyle(document.querySelector("#updates-panel")).filter,
    document.querySelector("#updates-panel").contains(document.activeElement),
    !!document.getElementById(document.querySelector("#updates-panel").getAttribute("aria-labelledby"))?.textContent.trim()]`),
    ["blur(2px)","none",true,true]);
  await transparency("reduce");
  await waitFor(`getComputedStyle(document.querySelector(".shell")).filter === "none"`);
  await transparency("no-preference");
  await waitFor(`getComputedStyle(document.querySelector(".shell")).filter === "blur(2px)"`);
  await evaluate(`document.querySelector("#updates-close").click()`);
  await waitFor(`!document.querySelector("dialog:modal") && document.querySelector("#app-menu").checkVisibility()
    && getComputedStyle(document.querySelector(".shell")).filter === "none"`);

  await evaluate(`document.querySelector('[data-select="medium"]').click()`);
  await waitFor(`!document.querySelector("#cli-help").checkVisibility() && document.querySelector("#account-name")?.checkVisibility()`);
  assert.equal(await evaluate(`document.querySelector("#account-name").value`),"My unsaved draft");
  assert.equal(await evaluate(`document.querySelector('#accounts [aria-current="page"]').dataset.select`),"medium");
  await openTool("#open-cli-help");
  await clickVisible('[data-select="low"]');
  await waitFor(`!document.querySelector("#cli-help").checkVisibility()
    && document.querySelector('#accounts [aria-current="page"]')?.dataset.select === "low"`);
  await openTool("#open-cli-help");
  await waitFor(`${guideActive} && ${commands}.includes("cusage show low")`);
  assert.deepEqual(await evaluate("window.fixtureErrors"),[]);
});

test("CLI menu is available before adding an account", {timeout:45000}, async t => {
  const {evaluate,waitFor,openTool} = await openDashboard(t,true);
  await openTool("#open-cli-help");
  await waitFor(`${guideActive} && ${commands}.includes("cusage show work")`);
  await evaluate(`fixture.lastPoll = fixture.polls; fixture.poll()`);
  await waitFor(`fixture.polls > fixture.lastPoll && ${guideActive}`);
  assert.equal(await evaluate(`!!document.querySelector("dialog:modal")`),false);
  await evaluate(`document.querySelector("#add").click()`);
  await waitFor(`document.querySelector('[data-auth="start"]')?.checkVisibility()`);
  assert.equal(await evaluate("document.activeElement.dataset.auth"),"start");
  assert.deepEqual(await evaluate("window.fixtureErrors"),[]);
});

test("browser sign-in precedes creation, settings and quota configuration", {timeout:45000}, async t => {
  const {send,evaluate,waitFor,changeLanguageAndReturn} = await openDashboard(t,true);
  const exists = selector => `!!document.querySelector(${JSON.stringify(selector)})`;
  const click = selector => evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
  const sign = '[data-auth="start"]';
  await send("Emulation.setDeviceMetricsOverride",{width:320,height:600,deviceScaleFactor:1,mobile:false});
  const texts = new Set();
  for (const language of ["en","es","pt","it","de","uk","fr"]) {
    await changeLanguageAndReturn(language);
    texts.add(await evaluate(`document.querySelector('${sign}').textContent`));
    assert.ok(await evaluate(`document.documentElement.scrollWidth <= innerWidth + 1`));
    assert.equal(await evaluate(exists("#account-name, [data-page=settings]")),false);
  }
  assert.equal(texts.size,7);
  await click(sign);
  await waitFor(exists('[data-auth="cancel"]:not(:disabled)'));
  assert.equal(await evaluate("fixture.records.length"),0);
  await click('[data-auth="cancel"]');
  await waitFor(exists(sign));
  await click(sign);
  await waitFor(exists('[data-auth="cancel"]:not(:disabled)'));
  await evaluate(`fixture.auth = {state:"failed", error:"Timed out"}; fixture.poll()`);
  await waitFor(`document.querySelector(".auth-view [role=alert]")?.textContent.includes("Timed out")`);
  await click(sign);
  await waitFor(exists('[data-auth="cancel"]:not(:disabled)'));
  await evaluate(`fixture.confirm("verified"); fixture.poll()`);
  await waitFor(exists('[data-page="settings"]'));
  assert.equal(await evaluate(`document.querySelector('#accounts [aria-current]').dataset.select`),"verified");
  await waitFor(`document.querySelector('.soft-box')?.textContent.includes(CusageI18n.t("usageEmpty"))`);
  assert.equal(await evaluate(`fixture.calls.filter(c=>c.action==="usage_refresh" && c.params.id==="verified").length`),1);
  await click('[data-action="connect-browser"]');
  await waitFor(exists('.soft-box [data-action="open_extension"]'));
  assert.equal(await evaluate("document.activeElement.id"),"first-usage-title");
  assert.ok(await evaluate(`document.querySelector(".soft-box").innerText.includes("/demo/extensions/Cusage")
    && document.querySelector(".soft-box").innerText.includes("verified@example.test")
    && document.documentElement.scrollWidth <= innerWidth + 1`));
  await click('.soft-box [data-action="open_usage"]');
  assert.equal(await evaluate(`fixture.calls.filter(c=>c.action==="open_usage").length`),1);
  await click('[data-action="close-browser-setup"]');
  assert.equal(await evaluate("document.activeElement.dataset.action"),"connect-browser");
  assert.equal(await evaluate(`fixture.calls.filter(c=>c.action==="auth_start").length`),3);
  assert.equal(await evaluate(`fixture.calls.some(c=>c.action==="add")`),false);
  assert.deepEqual(await evaluate("window.fixtureErrors"),[]);
});

test("missing CLI opens Claude in browser and waits for a fresh verified extension pairing", {timeout:45000}, async t => {
  const {evaluate,waitFor} = await openDashboard(t,true);
  await evaluate(`fixture.noCli = true; fixture.receipt = {id:"other",sequence:3};
    document.querySelector('[data-auth="start"]').click()`);
  await waitFor(`!!document.querySelector(".auth-extension")`);
  assert.deepEqual(await evaluate(`fixture.calls.filter(c=>["auth_start","browser_pairing","setup_browser","open_usage"].includes(c.action)).map(c=>c.action)`),
    ["auth_start","browser_pairing","setup_browser","open_usage"]);
  assert.equal(await evaluate("fixture.records.length"),0);
  await evaluate(`fixture.receipt = {id:"earlier",sequence:1}; fixture.confirm("earlier"); fixture.records[0].browser_paired = true; fixture.poll()`);
  await waitFor(`!!document.querySelector('[data-select="earlier"]')`);
  assert.ok(await evaluate(`!!document.querySelector(".auth-extension")`),"Old receipt cannot complete new sign-in");
  await evaluate(`fixture.receipt = {id:"earlier",sequence:4}; fixture.poll()`);
  await waitFor(`document.querySelector('#accounts [aria-current]')?.dataset.select === "earlier"
    && !!document.querySelector('[data-page="settings"]')`);
  assert.ok(await evaluate(`document.querySelector(".soft-box").textContent.includes(CusageI18n.t("authBrowserQuota"))
    && !document.querySelector('.soft-box [data-ws-action="code"]')`));
  assert.equal(await evaluate('fixture.calls.some(c=>c.action==="usage_refresh")'),false);
  assert.deepEqual(await evaluate("window.fixtureErrors"),[]);
});

test("selected Claude Code profiles check and retry usage without duplicate or cross-account reads", {timeout:45000}, async t => {
  const {evaluate,waitFor} = await openDashboard(t);
  const calls = 'fixture.calls.filter(c=>c.action==="usage_refresh")';
  const read = '[data-action="read-usage"]';
  await evaluate(`fixture.holdUsage = true;
    const profile = fixture.records.find(a=>a.id==="missing");
    profile.code_paired = true; profile.authenticated = true;
    fixture.poll();`);
  await evaluate(`document.querySelector('[data-select="missing"]').click()`);
  await waitFor(`document.querySelector('${read}')?.getAttribute('aria-busy')==='true' && typeof fixture.finishUsage==="function"`);
  await evaluate(`fixture.poll(); document.querySelector('[data-select="low"]').click()`);
  assert.equal(await evaluate(`document.querySelector('${read}')===null`),true);
  await evaluate(`fixture.usageError = "Profile is offline"; fixture.holdUsage = false; fixture.finishUsage()`);
  await waitFor(`!document.querySelector(".usage-error")`);
  await evaluate(`document.querySelector('[data-select="missing"]').click()`);
  await waitFor(`document.querySelector(".usage-error")?.textContent==="Profile is offline" && document.querySelector('${read}').getAttribute('aria-busy')==='false'`);
  assert.deepEqual(await evaluate(`${calls}.map(c=>c.params.id)`),["missing"]);
  await evaluate(`fixture.usageError = ""; fixture.reportUsage = true; document.querySelector('${read}').click()`);
  await waitFor(`document.querySelectorAll(".meter").length===2 && document.querySelector('${read}').getAttribute('aria-busy')==='false'`);
  assert.ok(await evaluate(`document.querySelector(".meter progress").value===68 && !document.querySelector(".usage-error")`));
  await evaluate(`const realNow = Date.now; const started = realNow(); Date.now = () => started + 14*60*1000; fixture.poll()`);
  assert.equal(await evaluate(`${calls}.length`),2);
  await evaluate(`Date.now = () => started + 16*60*1000; fixture.poll()`);
  await waitFor(`${calls}.length===3 && document.querySelector('${read}').getAttribute('aria-busy')==='false'`);
  assert.deepEqual(await evaluate(`${calls}.map(c=>c.params.id)`),["missing","missing","missing"]);
  assert.deepEqual(await evaluate("window.fixtureErrors"),[]);
});

test("the sidebar refreshes all paired accounts despite filtering and shares an ongoing individual refresh", async t => {
  const {evaluate,waitFor,clickVisible,changeLanguageAndReturn} = await openDashboard(t,false,false,undefined,() => {
    for (const account of fixture.records.slice(0,3)) {
      account.code_paired = true;
      account.authenticated = true;
      account.details = {observed_at:account.sources.code};
      account.windows.forEach(w => w.observed_at = account.sources.code);
    }
    fixture.reportUsage = true;
    fixture.beforeUsage = async id => {
      if (id === "long") await new Promise(resolve => { fixture.releaseUsage = resolve; });
      if (id === "medium") throw new Error("Profile is offline");
    };
  });
  const bulk = 'document.getElementById("refresh-all-usage")';
  const calls = 'fixture.calls.filter(c => c.action === "usage_refresh").map(c => c.params.id)';
  const individual = '[data-action="read-usage"]';
  await changeLanguageAndReturn("uk");
  assert.match(await evaluate(`${bulk}.title`),/оновити.*ліміти.*акаунтів/i);
  assert.equal(await evaluate(`${bulk}.getAttribute("aria-label")`),await evaluate(`${bulk}.title`));
  await changeLanguageAndReturn("en");
  await clickVisible('[data-select="long"]');
  assert.deepEqual(await evaluate(calls),[],"fresh cached data does not start a request");
  await clickVisible(individual);
  await waitFor('typeof fixture.releaseUsage === "function"');
  await evaluate(`const search = document.getElementById("search"); search.value = "medium";
    search.dispatchEvent(new Event("input")); ${bulk}.focus()`);
  assert.deepEqual(await evaluate('[...document.querySelectorAll("#accounts [data-select]")].map(n=>n.dataset.select)'),["medium"]);
  await evaluate(`${bulk}.click(); ${bulk}.click(); document.querySelector('${individual}').click()`);
  await waitFor(`${bulk}.getAttribute("aria-busy") === "true"`);
  assert.ok(await evaluate(`document.activeElement === ${bulk}`),"progress feedback preserves keyboard focus");
  await evaluate("fixture.releaseUsage()");
  await waitFor(`${bulk}.getAttribute("aria-busy") !== "true" && document.getElementById("usage-refresh-status").textContent.trim()`);
  assert.deepEqual(await evaluate(`${calls}.sort()`),["long","low","medium"]);
  assert.equal(await evaluate("document.getElementById('content').querySelector('h1').textContent"),await evaluate("fixture.records[0].name"));
  assert.ok(await evaluate(`document.activeElement === ${bulk}`),"finishing a batch preserves keyboard focus");
  const result = await evaluate('document.getElementById("usage-refresh-status").textContent');
  assert.ok(result.includes(await evaluate('CusageI18n.t("refreshAllDone",{count:2})')),"the summary counts successful refreshes");
  assert.ok(result.includes(await evaluate('CusageI18n.t("refreshAllFailed",{names:"medium"})')),"the summary names the failed account");
  await clickVisible("#open-dashboard");
  const values = id => evaluate(`[...document.querySelectorAll('[data-dashboard-account="${id}"] .dash-value')].map(cell=>cell.innerText)`);
  assert.deepEqual(await values("long"),["68%","88%"]);
  assert.deepEqual(await values("low"),["68%","88%"]);
  assert.deepEqual(await values("medium"),["55%","30%"],"the failed account retains its last readings");
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("refresh all prefers Code, falls back to the paired browser, and reports extension acknowledgements", async t => {
  const {evaluate,waitFor,clickVisible} = await openDashboard(t,false,false,undefined,() => {
    fixture.records[0].code_paired = fixture.records[1].code_paired = true;
    for (const account of fixture.records.slice(0,4)) account.browser_paired = true;
    fixture.reportUsage = true;
    fixture.beforeUsage = id => { if (id === "medium") throw new Error("Code connection unavailable"); };
  });
  const calls = action => `fixture.calls.filter(c=>c.action === "${action}").map(c=>c.params.id).sort()`;
  const result = 'document.getElementById("usage-refresh-status").textContent';
  await clickVisible("#refresh-all-usage");
  await waitFor(`${calls("browser_request_refresh")}.length === 3`);
  assert.deepEqual(await evaluate(calls("usage_refresh")),["long","medium"]);
  assert.deepEqual(await evaluate(calls("browser_request_refresh")),["low","medium","missing"]);

  await evaluate(`fixture.browserRefresh = {low:"running",medium:"queued",missing:"queued"};
    fixture.staleBrowserReply = {id:"medium",request_id:"previous-request",status:"updated"}; fixture.poll()`);
  await waitFor('fixture.calls.some(c=>c.action==="browser_refresh_status")');
  const requested = await evaluate(`fixture.calls.filter(c=>c.action==="browser_refresh_status")
    .flatMap(c=>c.params.requests.map(r=>r.id+":"+r.request_id))`);
  for (const id of ["low","medium","missing"]) assert.ok(requested.includes(id+":request-"+id));
  await waitFor(`${result}.includes("medium")`);
  await evaluate(`fixture.browserRefresh = {low:"updated",medium:"expired",missing:"failed"};
    fixture.records.find(a=>a.id==="low").windows[0].used_percent = 24; fixture.poll()`);
  await waitFor(`${result}.includes(CusageI18n.t("refreshAllBrowserExpired",{names:"medium"}))`);
  const summary = await evaluate(result);
  assert.ok(summary.includes(await evaluate('CusageI18n.t("refreshAllDone",{count:2})')));
  assert.ok(summary.includes(await evaluate('CusageI18n.t("refreshAllFailed",{names:"missing"})')));
  assert.ok(summary.includes("partial"),"unpaired profiles are identified in the summary");
  assert.equal(await evaluate(`document.querySelector('[data-dashboard-account="low"] .dash-value').innerText`),"76%");
  assert.deepEqual(await evaluate(calls("browser_request_refresh")),["low","medium","missing"]);
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("the global refresh is disabled before an account is added", async t => {
  const {evaluate} = await openDashboard(t,true);
  assert.ok(await evaluate(`document.getElementById("refresh-all-usage").disabled`));
  await evaluate('document.getElementById("refresh-all-usage").click()');
  assert.equal(await evaluate('fixture.calls.some(c => c.action === "usage_refresh")'),false);
});

test("existing empty records sign in in place and retain their display name", {timeout:45000}, async t => {
  const {evaluate,waitFor} = await openDashboard(t);
  await evaluate(`fixture.records.push({id:"old",name:"Old project",sources:{},windows:[]},
    {id:"other",name:"Other project",sources:{},windows:[]}); fixture.poll()`);
  await waitFor(`!!document.querySelector('[data-select="old"]')`);
  await evaluate(`document.querySelector('[data-select="old"]').click();
    document.querySelector('[data-auth="start"]').click();`);
  await waitFor(`!!document.querySelector('[data-auth="cancel"]:not(:disabled)')`);
  await evaluate(`document.querySelector('[data-select="other"]').click(); document.querySelector("#add").click()`);
  assert.equal(await evaluate(`document.querySelector("#auth-title").textContent`),"Old project");
  assert.deepEqual(await evaluate(`fixture.calls.find(c=>c.action==="auth_start").params`),{id:"old"});
  await evaluate(`fixture.confirm("old"); fixture.poll()`);
  await waitFor(`!!document.querySelector('[data-page="settings"]')`);
  assert.equal(await evaluate(`document.querySelector("#content h1").textContent`),"Old project");
  assert.deepEqual(await evaluate("window.fixtureErrors"),[]);
});

test("account details show observed fields and preserve disclosure state across updates", {timeout:45000}, async t => {
  const {send,evaluate,waitFor,clickVisible,changeLanguageAndReturn} = await openDashboard(t);
  await clickVisible('[data-select="long"]');
  await evaluate(`
    const person = fixture.records.find(a=>a.id==="long");
    const at = Math.floor(Date.now()/1000);
    person.details = {email:"demo@example.test",subscription_type:"max",organization_name:"<b>Example</b>",
      organization_id:"demo-org",auth_method:"claude.ai",api_provider:"firstParty",client_version:"2.1.273",
      analytics_disabled:true, login_expires_at:"2027-03-11", config_directory:"/fixture/"+"p".repeat(230),
      preferences:{model:"sonnet","permissions.defaultMode":"plan",fastMode:false,cleanupPeriodDays:0,
        env:{PRIVATE:"must-never-render"}},
      extra_usage:{is_enabled:true,used_credits:0,monthly_limit:2500,utilization:0,currency:"USD",observed_at:at}, observed_at:at};
    person.billing = {plan:"Max",price:"$20",observed_at:at,source:"browser"};
    Object.assign(person.windows[0],{group:"subscription",kind:"session",severity:"warning",is_active:false,model:"Haiku",
      observed_at:at-60, reset_at:at-60+9000, elapsed_percent_at_observation:50});
    fixture.poll()`);
  await waitFor(`document.querySelector("#account-info")?.checkVisibility()`);
  const info = 'document.querySelector("#account-info")';
  const facts = `Object.fromEntries(Array.from(${info}.querySelectorAll('dt'),e=>[e.textContent,e.nextElementSibling.textContent]))`;
  const first = await evaluate(facts);
  assert.equal(first.Plan,"Max");
  assert.equal(first.Organization,"<b>Example</b>");
  assert.equal(await evaluate(`!!${info}.querySelector('b')`),false);
  assert.equal(first["Extra usage spend"].replace(/\s/g," "),"USD 0.00");
  assert.equal(first["Monthly spending limit"].replace(/\s/g," "),"USD 25.00");
  const amounts = await evaluate(`[spendAmount(123.45,"EUR"),spendAmount(125,"JPY"),spendAmount(15,"KWD"),
    spendAmount(12.04,"XYZ"),spendAmount(11,null)].map(v=>v.replaceAll("\u00a0"," "))`);
  assert.deepEqual(amounts,["EUR 1.2345","JPY 125","KWD 0.015","12.04 XYZ minor currency units","11 minor currency units"]);
  assert.ok(await evaluate(`document.querySelector('.limit-alert')?.textContent.includes('Warning')`));

  assert.equal(first["Spending limit used"],"0%");
  assert.equal(first["Claude Code analytics"],"Off");
  assert.equal(first["Default permission mode"],"plan");
  assert.equal(first["Session history retention"],"0 days");
  assert.ok(!first["Sign-in expires"].includes(":"));
  assert.equal(await evaluate(`Array.from(document.querySelectorAll('.detail-row h3'),e=>e.textContent).includes('Plan')`),false);
  assert.equal(await evaluate(`${info}.textContent.includes('must-never-render')`),false);
  await evaluate(`document.querySelector('#profile-details-toggle').click();
    document.querySelector('#limit-toggle-five_hour').click(); document.querySelector('#profile-details-toggle').focus();
    person.details.extra_usage = {is_enabled:false,monthly_limit:null,used_credits:null,utilization:null,observed_at:at};
    fixture.poll()`);
  await waitFor(`!${info}.innerText.includes('Monthly spending limit')`);
  const update = await evaluate(facts);
  assert.equal(update["Extra usage"],"Off");
  assert.ok(!Object.hasOwn(update,"Extra usage spend"));
  assert.ok(await evaluate(`document.querySelector('#claude-profile-details').open && document.querySelector('#limit-detail-five_hour').open
    && document.activeElement.id==='profile-details-toggle'`));
  const elapsed = await evaluate(`Array.from(document.querySelectorAll('#limit-detail-five_hour dt')).find(e=>e.textContent==='Time elapsed at last check')?.nextElementSibling.innerText`);
  assert.equal(elapsed, "50%");
  assert.ok(!await evaluate(`windowDetails({...person.windows[0],reset_at:at-1}).includes('Time elapsed at last check')`));
  await send("Emulation.setDeviceMetricsOverride",{width:320,height:700,deviceScaleFactor:1,mobile:false});
  const labels = new Set();
  for (const lang of ["en","de","es","it","pt","uk","fr"]) {
    await changeLanguageAndReturn(lang);
    labels.add(await evaluate(`document.querySelector("#account-info-heading").textContent`));
    assert.ok(await evaluate(`document.documentElement.scrollWidth <= innerWidth + 1`));
  }
  assert.equal(labels.size,7);
  assert.deepEqual(await evaluate("window.fixtureErrors"),[]);
});

test("an upgraded Code profile backfills account details even if quotas are fresh and the usage request fails", {timeout:45000}, async t => {
  const {evaluate,waitFor} = await openDashboard(t);
  await evaluate(`const a=fixture.records.find(r=>r.id==="medium"); a.code_paired=true;
    a.windows.forEach(w=>w.observed_at=Math.floor(Date.now()/1000));
    fixture.detailsReport = {email:"fixture@example.test",subscription_type:"team",observed_at:Math.floor(Date.now()/1000)};
    fixture.usageError = "No limits for this plan"; fixture.poll()`);
  await evaluate(`document.querySelector('[data-select="medium"]').click()`);
  await waitFor(`document.querySelector('#account-info')?.textContent.includes("Team") &&
     document.querySelector('.usage-error')?.textContent.includes("No limits for this plan")`);
  assert.equal(await evaluate(`fixture.calls.filter(c=>c.action==="usage_refresh").length`),1);
  await evaluate(`document.querySelector('[data-select="low"]').click()`);
  assert.equal(await evaluate(`!!document.querySelector('#account-info')`),false);
  assert.deepEqual(await evaluate("window.fixtureErrors"),[]);
});

test("removal confirms the named account, keeps drafts on cancel and selects a neighbor", {timeout:45000}, async t => {
  const {send, evaluate, waitFor} = await openDashboard(t);
  const modal = 'document.querySelector("#remove-account-dialog")';
  const trigger = '[data-action="request-remove"]';
  const click = selector => evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
  await click('[data-select="medium"]');
  await click('[data-page="settings"]');
  await evaluate('document.querySelector("#account-name").value = "My draft"');
  await click(trigger);
  assert.equal(await evaluate(`${modal}.matches(":modal") && document.activeElement.id === "remove-cancel"`), true);
  assert.equal(await evaluate('document.querySelector("#remove-title").textContent'), 'Remove “medium” from Cusage?');
  await evaluate('fixture.poll()');
  await send("Input.dispatchKeyEvent", {type:"keyDown",key:"Escape",code:"Escape",windowsVirtualKeyCode:27});
  await send("Input.dispatchKeyEvent", {type:"keyUp",key:"Escape",code:"Escape",windowsVirtualKeyCode:27});
  await waitFor(`!${modal}.open && document.activeElement.matches('${trigger}')`);
  assert.deepEqual(await evaluate('[document.querySelector("#account-name").value,fixture.calls.filter(c=>c.action==="remove").length]'), ["My draft",0]);

  await click(trigger);
  await evaluate('fixture.removeError = "Fixture error"');
  await click('#remove-confirm');
  await waitFor('document.querySelector("#remove-error").textContent.includes("Fixture error")');
  assert.equal(await evaluate(`${modal}.open && !document.querySelector("#remove-cancel").disabled`),true);
  await evaluate('fixture.removeError = ""; fixture.holdRemove = true; fixture.cleanupWarning = "Local profile needs attention";');
  await click('#remove-confirm');
  await waitFor('typeof fixture.releaseRemove === "function"');
  await click('#remove-confirm');
  await send("Input.dispatchKeyEvent", {type:"keyDown",key:"Escape",code:"Escape",windowsVirtualKeyCode:27});
  assert.equal(await evaluate(`${modal}.open && document.querySelector("#remove-cancel").disabled`),true);
  await evaluate('fixture.releaseRemove()');
  await waitFor(`!${modal}.open && !document.querySelector('[data-select="medium"]') && document.querySelector('#accounts [aria-current]')?.dataset.select === "low"`);
  assert.deepEqual(await evaluate('fixture.calls.filter(c=>c.action==="remove").map(c=>c.params.id)'),["medium","medium"]);
  assert.equal(await evaluate("document.querySelector('#content h1').textContent"),"low");
  await waitFor(`!document.querySelector("#error").hidden && document.querySelector("#error").textContent === fixture.cleanupWarning`);

  await click('[data-page="settings"]');
  await click(trigger);
  await evaluate('fixture.records.splice(1,1); fixture.poll()');
  await waitFor(`!${modal}.open && !document.querySelector('[data-select="low"]')`);
  assert.equal(await evaluate('fixture.calls.filter(c=>c.action==="remove").length'),2);
  assert.deepEqual(await evaluate("window.fixtureErrors"),[]);
});

test("an unconnected or last account can be removed and pending sign-in follows external removal", {timeout:45000}, async t => {
  const {evaluate,waitFor} = await openDashboard(t,true);
  const click = selector => evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
  await evaluate(`fixture.records.push({id:"local",name:"<Local & Co>",windows:[],sources:{}},
    {id:"extra",name:"Another account",windows:[],sources:{}}); fixture.poll()`);
  await waitFor(`!!document.querySelector('[data-select="local"]')`);
  await click('[data-select="local"]');
  await click('[data-auth="start"]');
  await waitFor(`!!document.querySelector('[data-auth="cancel"]:not(:disabled)')`);
  assert.equal(await evaluate(`!!document.querySelector('[data-action="request-remove"]')`),false);
  await evaluate('fixture.records.shift(); fixture.poll()');
  await waitFor(`document.querySelector("#auth-title")?.textContent === "Another account" && fixture.auth.state === "idle"`);
  await click('[data-action="request-remove"]');
  await click('#remove-confirm');
  await waitFor(`!document.querySelector("#remove-account-dialog").open && !document.querySelector("[data-select]") && !!document.querySelector('[data-auth="start"]')`);
  assert.equal(await evaluate(`!!document.querySelector('[data-action="request-remove"]')`),false);
  assert.equal(await evaluate('localStorage.getItem("cusage-account")'),"");
  assert.deepEqual(await evaluate("window.fixtureErrors"),[]);
});

async function openChats(t, launcherSupport = false) {
  const browser = await openDashboard(t, false, launcherSupport);
  const {evaluate} = browser;
  const click = selector => evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
  const destination = id => evaluate(`(() => {
    const input = document.querySelector('#chat-target');
    input.value = ${JSON.stringify(id)}; input.dispatchEvent(new Event('change',{bubbles:true}));
  })()`);
  const last = action => evaluate(`fixture.calls.filter(c => c.action === ${JSON.stringify(action)}).at(-1)?.params`);
  await evaluate(`Object.assign(fixture.records[1],{authenticated:true,code_paired:true,verified_email:"source@example.test"});
    Object.assign(fixture.records[2],{authenticated:true,code_paired:true,verified_email:"target@example.test"});
    fixture.chatData = {medium:[{id:"a",title:"First"},{id:"b",title:"<img src=x>"}], low:[]};
    fixture.codeData = [{id:"s1",title:"Red",project:"/demo"},{id:"s2",title:"Blue",project:"/demo"}];
    fixture.archive = [];
    fixture.desktop = [
      {id:"desktop-one",title:"Shared title",project:"/demo/harbor",source:"default"},
      {id:"desktop-two",title:"Shared title",project:"/demo/orchard",source:"profile"},
      {id:"desktop-incomplete",title:"Incomplete",project:"/demo",source:"profile",unavailable:"missing"}
    ];
    fixture.device = [{id:"d1",title:"Older terminal session",project:"/demo"},
      {id:"d2",title:"Earlier VS Code session",project:"/demo"}];
    const prior = __TAURI__.core.invoke;
    __TAURI__.core.invoke = async (command, payload) => {
      const {action,params} = payload || {};
      if (action?.startsWith("code_chat_sync_") || !/^(code_)?chat_/.test(action)) return prior(command,payload);
      fixture.calls.push({action,params});
      const {id,target,chat,ids} = params;
      if (action === "chat_list") return structuredClone(fixture.chatData[id] || []);
      if (action === "chat_pick_import") {
        if (fixture.holdPicker) await new Promise(resolve => {fixture.finishPicker = resolve;});
        return fixture.preview || null;
      }
      if (action === "chat_import" || action === "chat_copy") {
        const source = action === "chat_import" ? fixture.preview.items : fixture.chatData[id];
        const dest = fixture.chatData[target || id];
        const added = source.filter(row => ids.includes(row.id) && !dest.some(r => r.id === row.id));
        dest.push(...added);
        return added.length;
      }
      if (action === "chat_delete") {fixture.chatData[id] = fixture.chatData[id].filter(row=>!ids.includes(row.id)); return ids.length;}
      if (action === "chat_continue") return fixture.handoff || null;
      if (action === "code_chat_desktop_discover") {
        if (fixture.holdDesktop) await new Promise(resolve => {fixture.finishDesktop = resolve;});
        const shared = (fixture.launcherSessions || {})[params.launcher];
        return {items:structuredClone(shared || fixture.desktop),can_continue:!fixture.desktopReadOnly,
          launchers:Object.keys(fixture.launcherSessions || {})};
      }
      if (action === "code_chat_desktop_continue") {
        if (fixture.desktopError) throw new Error(fixture.desktopError);
        if (fixture.desktopResult) return structuredClone(fixture.desktopResult);
        return {opened:true,mode:params.receipt ? "direct":"verify",session_id:"fixture-id",receipt:"fixture-receipt",email:fixture.records.find(a=>a.id===target)?.verified_email};
      }
      if (action === "code_chat_list") return structuredClone(params.archived ? fixture.archive : fixture.codeData);
      if (action === "code_chat_discover") return structuredClone(fixture.device);
      if (action === "code_chat_import") {
        if (fixture.conflict === chat) throw new Error("Destination has changed");
        if (!fixture.codeData.some(row => row.id === chat))
          fixture.codeData.push(fixture.device.find(row => row.id === chat));
      }
      if (action === "code_chat_copy" && fixture.conflict === chat) throw new Error("Destination has changed");
      if (action === "code_chat_delete") {
        const index = fixture.archive.findIndex(row => row.id === chat);
        if (index < 0) throw new Error("Missing archived session");
        fixture.archive.splice(index,1);
      }
      if (action === "code_chat_archive" || action === "code_chat_restore") {
        const [from,to] = action === "code_chat_archive" ? [fixture.codeData,fixture.archive] : [fixture.archive,fixture.codeData];
        to.push(...from.splice(from.findIndex(row=>row.id === chat),1));
      }
    };
    fixture.poll()`);
  await click('[data-select="medium"]');
  assert.equal(await last("chat_list"),undefined);
  await click('[data-page="chats"]');
  await browser.waitFor('!!document.querySelector(\'[data-chat-id="s1"]\')');
  assert.deepEqual(await last("code_chat_list"),{id:"medium",archived:false});
  assert.equal(await last("chat_list"),undefined);
  assert.equal(await last("code_chat_discover"),undefined);
  return {...browser,click,destination,last};
}

test("global sync stays accessible without a selected or second account", async t => {
  const {evaluate,waitFor} = await openDashboard(t,true);
  await evaluate('document.querySelector("#open-sync").click()');
  await waitFor('document.querySelector("#sync-select-all")?.disabled === true');
  assert.equal(await evaluate('document.getElementById("sync-run").disabled'),true);
  await evaluate('fixture.confirm("only"); fixture.poll()');
  await waitFor('!!document.querySelector("[data-sync-account=only]")');
  await evaluate('document.getElementById("sync-select-all").click()');
  assert.equal(await evaluate('document.querySelector("[data-sync-account=only]").checked && document.getElementById("sync-run").disabled'),true);
  await evaluate('document.querySelector("#sync-center [data-open-guide=sync]").click(); document.getElementById("guide-back").click();');
  assert.equal(await evaluate('document.querySelector("[data-sync-account=only]").checked'),true);
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("sync settings group profiles and preferences and keep the focused checkbox visible in a long list", async t => {
  const {evaluate,send,waitFor,clickVisible} = await openDashboard(t);
  await evaluate(`for (let i=0; i<26; i++) fixture.records.push({
      id:"team-"+i,name:"Team "+i,verified_email:"long-team-member-"+i+"@example.test",
      authenticated:true,code_paired:true,windows:[],sources:{}
    });
    fixture.sync = {accounts:[],automatic:false,include_device:false,items:[],errors:[],
      finder:{available:true,enabled:false,email:"home@example.test"}};
    fixture.poll()`);
  await clickVisible("#open-sync");
  await waitFor('document.querySelectorAll(".sync-profiles [data-sync-account]").length === 26');
  assert.ok(await evaluate('!document.querySelector("#sync-settings").open && document.querySelector("#sync-pick").checkVisibility()'));
  await clickVisible("#sync-settings summary");
  assert.ok(await evaluate(`document.querySelector("#sync-configuration > details#sync-settings").open &&
    [".sync-accounts","#sync-finder","#sync-select-all"].every(sel=>document.querySelector("fieldset.sync-profiles "+sel)?.checkVisibility()) &&
    ["#sync-device","#sync-auto"].every(sel=>document.querySelector("fieldset.sync-preferences "+sel)?.checkVisibility()) &&
    document.querySelector("#sync-settings .sync-actions #sync-run")?.disabled &&
    document.getElementById("sync-run").getAttribute("aria-describedby")?.split(/\\s+/).includes("sync-minimum") &&
    document.getElementById("sync-minimum").checkVisibility()`));
  for (const width of [1100,704,320]) {
    await send("Emulation.setDeviceMetricsOverride",{width,height:710,deviceScaleFactor:1,mobile:false});
    if (width !== 704) {
      const sameRow = await evaluate(`(() => {
        const [first,second]=document.querySelectorAll(".sync-accounts label");
        return first.getBoundingClientRect().top===second.getBoundingClientRect().top;
      })()`);
      assert.equal(sameRow,width===1100,"responsive profile grid at "+width+"px");
    }
    assert.ok(await evaluate(`(() => {
      const config = document.getElementById("sync-configuration").getBoundingClientRect();
      return document.documentElement.scrollWidth<=innerWidth+1 && config.left>=0 && config.right<=innerWidth+1 &&
        [...document.querySelectorAll("#sync-configuration fieldset,#sync-configuration button,#sync-configuration label")].every(el=>{
          const r=el.getBoundingClientRect(); return r.left>=config.left-1 && r.right<=config.right+1;
        });
    })()`),"settings and actions fit at "+width+"px");
  }
  const selected = n => `document.querySelector("#sync-settings .sync-bulk [role=status]")?.textContent === CusageI18n.t("syncSelected",{n:${n}})`;
  assert.ok(await evaluate(selected(0)));
  const last = '#sync-member-team-25';
  const before = await evaluate(`(() => {
    const input=document.querySelector(${JSON.stringify(last)}); input.scrollIntoView({block:"center"}); input.focus();
    return document.querySelector(".sync-accounts").scrollTop;
  })()`);
  assert.ok(before > 0,"the account list scrolls independently");
  await send("Input.dispatchKeyEvent",{type:"keyDown",key:" ",code:"Space",windowsVirtualKeyCode:32,text:" "});
  await send("Input.dispatchKeyEvent",{type:"keyUp",key:" ",code:"Space",windowsVirtualKeyCode:32});
  await waitFor(selected(1));
  assert.ok(await evaluate(`document.activeElement.matches(${JSON.stringify(last)}) && document.activeElement.checked &&
    Math.abs(document.querySelector(".sync-accounts").scrollTop-${before})<=1 && document.getElementById("sync-run").disabled`));
  await clickVisible("#sync-finder");
  await waitFor(selected(2));
  assert.ok(await evaluate(`!document.getElementById("sync-run").disabled && !document.getElementById("sync-auto").disabled &&
    !document.getElementById("sync-minimum")`));
  await clickVisible("#sync-auto");
  await clickVisible("#sync-device");
  assert.ok(await evaluate(selected(2)),"device history and scheduling are preferences, not profiles");
  await clickVisible("#sync-settings summary");
  assert.ok(await evaluate(`!document.getElementById("sync-settings").open &&
    ["#sync-save","#sync-run"].every(sel=>!document.querySelector(sel)?.checkVisibility())`));
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("Finder is opt-in and each open profile has a separate restart action after automatic sync", async t => {
  const {waitFor,click,evaluate,last} = await openChats(t,true);
  await evaluate(`fixture.sync = {accounts:[],automatic:false,include_device:false,items:[],errors:[],
    finder:{available:true,enabled:false,email:'home@example.test'},pending_restarts:[]};
    const backend = __TAURI__.core.invoke;
    const every = window.setInterval;
    window.setInterval = (f,n,...rest) => n === 10000 ? (fixture.readSync=f,0) : every(f,n,...rest);
    __TAURI__.core.invoke = async (command,args) => {
      const {action,params} = args || {};
      if (!['code_chat_sync_status','code_chat_sync_configure','code_chat_sync_run','code_chat_sync_open_finder'].includes(action))
        return backend(command,args);
      fixture.calls.push({action,params});
      if (action === 'code_chat_sync_configure') {
        Object.assign(fixture.sync,{accounts:params.accounts,automatic:params.automatic});
        fixture.sync.finder.enabled=params.include_finder;
      }
      if (action === 'code_chat_sync_open_finder') {
        if (!params.receipt) return {mode:'restart_required',pending_count:2,receipt:'finder-only'};
        fixture.sync.pending_restarts=fixture.sync.pending_restarts.filter(x=>x.target!=='@finder');
        return {mode:'opened',target:'desktop',sidebar_status:'ready',skipped_count:0};
      }
      return structuredClone(fixture.sync);
    };`);
  await click('#chat-sync');
  await waitFor('!!document.querySelector("#sync-finder")');
  await click('#sync-select-all');
  assert.equal(await evaluate('document.getElementById("sync-finder").checked'),false);
  await click('#sync-select-all');
  await click('[data-sync-account="medium"]');
  assert.equal(await evaluate('document.getElementById("sync-run").disabled'),true);
  await click('#sync-finder');
  await click('#sync-auto');
  await click('#sync-run');
  await waitFor('fixture.calls.some(c=>c.action==="code_chat_sync_run")');
  assert.deepEqual(await last('code_chat_sync_configure'),{accounts:['medium'],include_device:false,automatic:true,include_finder:true});
  await evaluate(`fixture.sync.pending_restarts=[{target:'@finder',pending_count:2},{target:'low',pending_count:0,migration:true}];fixture.readSync()`);
  await waitFor('document.querySelectorAll("#sync-pending li").length===2');
  assert.match(await evaluate('document.getElementById("sync-pending").textContent'),/home@example.test/);
  assert.equal(await last('code_chat_sync_open_finder'),undefined);
  await click('#sync-pending [data-ws-section="@finder"] button');
  await waitFor('document.getElementById("desktop-restart").open && document.getElementById("desktop-restart-detail").textContent.includes("Finder")');
  assert.deepEqual(await last('code_chat_sync_open_finder'),{});
  await click('#desktop-restart [value="cancel"]');
  await waitFor("!('wsBusy' in document.body.dataset)");
  assert.deepEqual(await last('code_chat_sync_open_finder'),{});
  await click('#sync-pending [data-ws-section="@finder"] button');
  await waitFor('document.getElementById("desktop-restart").open');
  await click('#desktop-restart [value="restart"]');
  await waitFor('document.querySelectorAll("#sync-pending li").length===1');
  assert.deepEqual(await last('code_chat_sync_open_finder'),{receipt:'finder-only'});
  assert.match(await evaluate('document.getElementById("sync-pending").textContent'),/One-time restart/);
  await evaluate('fixture.switchQueue = [{mode:"restart_required",target:"desktop",pending_count:0,migration:true,receipt:"old-profile"}]');
  await click('#sync-pending [data-ws-section="low"] button');
  await waitFor('document.getElementById("desktop-restart").open');
  const reason = await evaluate('document.getElementById("desktop-restart-detail").textContent');
  assert.match(reason,/target@example.test/);
  assert.match(reason,/once.*Finder/);
  assert.deepEqual(await last('workspace_open_default'),{id:'low'});
  await click('#desktop-restart [value="cancel"]');
  await click('#sync-finder');
  await click('#sync-stop');
  await waitFor('fixture.sync.finder.enabled===false');
  assert.deepEqual(await last('code_chat_sync_configure'),{accounts:[],include_device:false,automatic:false,include_finder:false});
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("a transferred Finder membership can be removed on other platforms without offering Mac restarts", async t => {
  const {waitFor,click,evaluate,last} = await openChats(t);
  await evaluate(`const backend=__TAURI__.core.invoke;
    fixture.sync={accounts:['medium'],items:[],errors:[],automatic:false,include_device:false,
      finder:{available:false,enabled:true,email:'home@example.test'},pending_restarts:[{target:'@finder',pending_count:1}]};
    __TAURI__.core.invoke=async (cmd,args)=>{
      if (args?.action==='code_chat_sync_status') return structuredClone(fixture.sync);
      if (args?.action==='code_chat_sync_configure') {
        fixture.calls.push(args);
        Object.assign(fixture.sync,{accounts:[],finder:{available:false,enabled:false}});
        return structuredClone(fixture.sync);
      }
      return backend(cmd,args);
    };`);
  await click('#chat-sync');
  await waitFor('document.getElementById("sync-finder")?.checked');
  assert.equal(await evaluate('document.getElementById("sync-run").disabled'),true);
  assert.equal(await evaluate('!!document.querySelector("#sync-pending, #sync-desktop")'),false);
  await click('#sync-finder');
  await click('#sync-stop');
  await waitFor('!document.getElementById("sync-finder")');
  assert.deepEqual(await last('code_chat_sync_configure'),{accounts:[],include_device:false,automatic:false,include_finder:false});
});

test("syncs all Code chats only between chosen accounts and shows a verified destination", async t => {
  const {evaluate,waitFor,click,last} = await openChats(t,true);
  await evaluate(`
    fixture.sync = {accounts:[],automatic:false,include_device:false,interval_seconds:300,background:"off",last_run:null,items:[],errors:[]};
    const normalInterval = window.setInterval;
    window.setInterval = (f,delay,...args) => {
      if (delay === 10000) { fixture.readSync = f; return 0; }
      return normalInterval(f,delay,...args);
    };
    const original = __TAURI__.core.invoke;
    __TAURI__.core.invoke = async (command,args) => {
      const {action,params} = args || {};
      if (action !== "code_chat_open_desktop" && !action?.startsWith("code_chat_sync_")) return original(command,args);
      fixture.calls.push({action,params});
      if (action === "code_chat_open_desktop") return params.receipt
        ? {opened:true,mode:"direct",session_id:params.chat}
        : {opened:true,mode:"verify",receipt:"managed-ticket",email:"target@example.test"};
      if (action === "code_chat_sync_history") {
        if (!fixture.sync.last_run) return {runs:[],next_before:null};
        return params.before ? {runs:[{id:3,started_at:1500000000,finished_at:1500000001,automatic:true,event_count:0,counts:{}}],next_before:null}
          : {runs:[{id:4,started_at:1700000000,finished_at:1700000002,automatic:false,event_count:3,counts:{copied:1,archived:1,deleted:1}}],next_before:4};
      }
      if (action === "code_chat_sync_events") return params.before ? {events:[
        {seq:1,at:1700000000,id:"old",title:"Deleted draft",source:"low",target:"low",state:"deleted"}
      ],next_before:null} : {events:[
        {seq:3,at:1700000001,id:"s1",title:"<img> First",source:"medium",target:"low",state:"copied"},
        {seq:2,at:1700000000,id:"a",title:"Old notes",source:"low",target:"low",state:"archived"}
      ],next_before:2};
      if (action === "code_chat_sync_configure") Object.assign(fixture.sync,params,{background:params.automatic ? "installed" : "off"});
      if (action === "code_chat_sync_run") {
        fixture.sync.last_run = 1700000000;
        fixture.sync.items = [
          {id:"s1",title:"<img> First",source:"@device",target:"low",state:"copied",at:1700000000},
          {id:"s2",title:"Busy",source:"@desktop:medium",target:"low",state:"pending",at:1700000000},
          {id:"different",title:"Two branches",source:"medium",target:"low",state:"conflict",at:1700000000}
        ];
      }
      return structuredClone(fixture.sync);
    };`);
  await click('#chat-sync');
  await waitFor('!!document.querySelector("#sync-settings")');
  await click("#sync-settings summary");
  assert.equal(await evaluate('document.querySelector("#sync-auto").checked'),false);
  assert.equal(await evaluate('document.querySelector("#sync-device").checked'),false);
  await click('[data-sync-account="medium"]');
  assert.equal(await evaluate('document.getElementById("sync-run").disabled'),true);
  await click('#sync-select-all');
  assert.equal(await evaluate('document.querySelectorAll("[data-sync-account]:checked").length'),2);
  await click('#sync-select-all');
  assert.equal(await evaluate('document.querySelectorAll("[data-sync-account]:checked").length'),0);
  await click('#sync-select-all');
  await click('#sync-auto');
  await click('#sync-device');
  assert.equal(await last("code_chat_sync_configure"),undefined);
  await click('#sync-run');
  await waitFor('document.querySelectorAll(".sync-results li").length === 3');
  assert.deepEqual(await last("code_chat_sync_configure"),{accounts:["low","medium"],automatic:true,include_device:true});
  assert.deepEqual(await last("code_chat_sync_run"),{});
  assert.equal(await evaluate('document.getElementById("open-sync").getAttribute("aria-current")'),"page");
  await waitFor('!!document.querySelector("[data-sync-run]")');
  if (await evaluate('document.querySelector("[data-sync-run]").getAttribute("aria-expanded")==="false"')) await click('[data-sync-run]');
  await waitFor('document.querySelector(".sync-events")?.textContent.includes("Old notes")');
  assert.equal(await evaluate('document.querySelectorAll(".sync-events img").length'),0);
  await click('#sync-older-events');
  await waitFor('document.querySelector(".sync-events")?.textContent.includes("Deleted locally")');
  assert.deepEqual(await last("code_chat_sync_events"),{run_id:4,limit:40,before:2});
  await click('#sync-older-runs');
  await waitFor('document.querySelector("#sync-history-runs").textContent.includes("Automatic sync")');
  assert.deepEqual(await last("code_chat_sync_history"),{limit:12,before:4});
  await click('#sync-desktop summary');
  await evaluate('const dest = document.querySelector("#sync-desktop-account"); dest.value="low"; dest.dispatchEvent(new Event("change",{bubbles:true}));');
  await evaluate('fixture.switchQueue = [{mode:"opened",target:"desktop",sidebar_status:"needs_identity",skipped_count:0}]');
  await click('#sync-desktop [data-ws-action="open"]');
  await waitFor('document.querySelector("#sync-desktop [data-switch-note]").textContent.includes("target@example.test")');
  assert.deepEqual(await last("workspace_open_default"),{id:"low"});
  assert.equal(await last("code_chat_sync_desktop_library"),undefined);
  await click('#sync-results-tab');
  assert.equal(await evaluate('document.querySelectorAll(".sync-results img").length'),0);
  assert.match(await evaluate('document.querySelector("#chat-sync-panel").textContent'),/even after you close Cusage/);
  await evaluate(`{const group=document.getElementById("sync-state");group.value="attention";group.dispatchEvent(new Event("change",{bubbles:true}));}`);
  assert.deepEqual(await evaluate('Array.from(document.querySelectorAll(".sync-results strong"),e=>e.textContent)'),["Two branches"]);
  await click('#sync-device');
  await evaluate('fixture.sync.background="app_only"; fixture.sync.background_error="Schedule <denied>"; fixture.readSync()');
  await waitFor('document.querySelector("#chat-sync-panel").textContent.includes("minimize the window")');
  assert.equal(await evaluate('document.getElementById("sync-device").checked'),false,"unsaved choice survives status refresh");
  await click('#sync-schedule-details summary');
  assert.equal(await evaluate('document.querySelector("#sync-schedule-details p").textContent'),"Schedule <denied>");
  await click('#sync-save');
  await waitFor('!document.querySelector("#sync-save")');
  await evaluate(`{const group=document.getElementById("sync-state");group.value="ready";group.dispatchEvent(new Event("change",{bubbles:true}));}`);
  await click('[data-sync-session="s1"][data-sync-target="low"]');
  await waitFor('document.querySelector("[data-select=low]").getAttribute("aria-current")==="page" && document.querySelector("[data-chat-id=s1]")?.checked');
  await click('#chat-open-desktop');
  await waitFor('document.querySelector("#chat-open-desktop")?.getAttribute("aria-describedby") === "chat-status"');
  assert.deepEqual(await last("code_chat_open_desktop"),{id:"low",chat:"s1"});
  await click('#chat-open-desktop');
  await waitFor('document.querySelector("#chat-status").textContent.includes("Asked Desktop")');
  assert.deepEqual(await last("code_chat_open_desktop"),{id:"low",chat:"s1",receipt:"managed-ticket"});
  assert.equal(await last("code_chat_desktop_continue"),undefined,"synced chats do not require a Desktop source index");
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

const reviewFirst = "11111111-1111-4111-8111-111111111111";
const reviewSecond = "22222222-2222-4222-8222-222222222222";

function installSyncReviewFixture(first, second) {
  fixture.sync = {accounts:[], automatic:false, include_device:false, items:[], errors:[],
    finder:{available:true,enabled:false,email:"home@example.test"}};
  fixture.catalog = [
    {id:first, title:"<img> Notes",sources:["medium","@finder-history","@launcher:Atlas"],modified_at:1700000000},
    {id:second,title:"<img> Notes",sources:["@finder","@device"],modified_at:1699999990},
    {id:"incomplete",title:"Unfinished",sources:["@finder"],unavailable:"missing",modified_at:1699999980}
  ];
  fixture.codeData = fixture.catalog.slice(0,2).map(({id,title}) => ({id,title,project:"/demo"}));
  fixture.catalogErrors = [];
  fixture.previewNumber = 0;
  const normal = __TAURI__.core.invoke;
  __TAURI__.core.invoke = async (command,args) => {
    const {action,params} = args || {};
    if (!["code_chat_sync_catalog","code_chat_catalog_preview","code_chat_catalog_apply"].includes(action)) return normal(command,args);
    fixture.calls.push({action,params});
    if (action === "code_chat_sync_catalog") {
      if (fixture.catalogError) throw new Error(fixture.catalogError);
      return structuredClone({chats:fixture.catalog,errors:fixture.catalogErrors});
    }
    const items = params.ids.flatMap(id=>params.targets.map(target=>({
      id,target,title:"<img> Notes",source:id===first ? "medium":"@device",
      state:target === "medium" ? "current" : id === first ? "copied" : "updated"
    })));
    if (action === "code_chat_catalog_preview") {
      if (fixture.previewError) throw new Error(fixture.previewError);
      return {receipt:"review-" + ++fixture.previewNumber,items,errors:[]};
    }
    if (fixture.stale) return {stale:true};
    if (fixture.partialError) return {items:items.map(r=>({...r,state:"pending"})),errors:[{source:"@finder",detail:fixture.partialError}],pending_restarts:[]};
    return {items,errors:[],pending_restarts:[]};
  };
}

async function reviewFixture(t) {
  const browser = await openChats(t,true);
  await browser.evaluate(`(${installSyncReviewFixture})(${JSON.stringify(reviewFirst)},${JSON.stringify(reviewSecond)})`);
  async function choose() {
    await browser.clickVisible("#open-sync");
    await browser.waitFor('document.querySelector("#sync-pick")?.disabled === false');
    await browser.clickVisible("#sync-pick");
    await browser.waitFor('document.querySelector("#sync-preview-filter")?.checkVisibility()');
  }
  return {...browser,choose};
}

const chatChoice = id => `[data-preview-id="${id}"]`;
const recipient = id => `[data-preview-target="${id}"]`;

test("one catalog lists the sources of each chat independently of Finder, recipients and group settings", async t => {
  const {evaluate,clickVisible,last,choose,waitFor} = await reviewFixture(t);
  await choose();
  const ids = () => evaluate('[...document.querySelectorAll("[data-preview-id]")].map(el=>el.dataset.previewId)');
  assert.deepEqual((await ids()).sort(),[reviewFirst,reviewSecond,"incomplete"].sort());
  assert.equal(await evaluate('document.querySelector("[data-preview-id=incomplete]").disabled'),true);
  const content = await evaluate('document.querySelector("#sync-preview-panel").innerText');
  assert.match(content,/Atlas/);
  assert.match(content,/source@example.test/);
  assert.match(content,/Finder/);
  assert.match(content,/<img> Notes/);
  assert.equal(await evaluate('document.querySelectorAll("#sync-preview-panel img").length'),0);
  await clickVisible(chatChoice(reviewFirst));
  assert.ok(await evaluate('document.querySelector("#sync-preview").disabled'));
  for (const id of ["@finder","low","@finder"]) await clickVisible(recipient(id));
  assert.deepEqual((await ids()).sort(),[reviewFirst,reviewSecond,"incomplete"].sort());
  assert.equal(await evaluate('fixture.calls.filter(c=>c.action==="code_chat_sync_catalog").length'),1);
  await clickVisible("#sync-preview");
  await waitFor('document.querySelector("#sync-apply")?.disabled === false');
  assert.deepEqual(await last("code_chat_catalog_preview"),{ids:[reviewFirst],targets:["low"]});
  assert.equal(await evaluate('document.querySelectorAll("[data-preview-route]").length'),1);
  await clickVisible("#sync-preview-close");
  for (const action of ["code_chat_catalog_apply","code_chat_sync_run","code_chat_sync_configure"])
    assert.equal(await last(action),undefined);
});

test("the picker preserves selections across searches and confirms only the checked chats and destinations", async t => {
  const {evaluate,clickVisible,waitFor,last,choose,send} = await reviewFixture(t);
  await choose();
  await clickVisible("#sync-preview-all");
  await clickVisible(recipient("low"));
  await clickVisible(recipient("@finder"));
  await evaluate('const q=document.querySelector("#sync-preview-filter");q.value="absent chat";q.dispatchEvent(new Event("input",{bubbles:true}))');
  await waitFor('!document.querySelector("[data-preview-id]")');
  await evaluate('const search=document.querySelector("#sync-preview-filter");search.value="";search.dispatchEvent(new Event("input",{bubbles:true}))');
  await waitFor('document.querySelectorAll("[data-preview-id]:checked").length === 2');
  await clickVisible(chatChoice(reviewSecond));
  await clickVisible("#sync-preview");
  await waitFor('document.querySelectorAll("[data-preview-route]").length === 2');
  assert.deepEqual((await last("code_chat_catalog_preview")).targets.sort(),["@finder","low"]);
  await send("Emulation.setDeviceMetricsOverride",{width:320,height:740,deviceScaleFactor:1,mobile:false});
  for (const language of ["uk","de","fr","es","it","pt","en"]) {
    await evaluate(`{const el=document.querySelector("#language-choice"); el.value=${JSON.stringify(language)}; el.dispatchEvent(new Event("change",{bubbles:true}));}`);
    await waitFor(`document.documentElement.lang===${JSON.stringify(language)} && !document.getElementById("language-choice").disabled`);
    assert.ok(await evaluate(`document.documentElement.scrollWidth<=innerWidth+1 && [...document.querySelectorAll("[data-preview-route]")].every(el=>el.scrollWidth<=el.clientWidth+1 && el.textContent.includes(CusageI18n.t("previewAdd")))`),language);
  }
  await clickVisible("#sync-apply");
  await waitFor('document.querySelector("[data-sync-outcome]")?.checkVisibility()');
  const applied = await last("code_chat_catalog_apply");
  assert.deepEqual(applied.ids,[reviewFirst]);
  assert.deepEqual(applied.targets.sort(),["@finder","low"]);
  assert.equal(applied.receipt,"review-1");
  assert.deepEqual(await evaluate('fixture.sync.accounts'),[]);
  assert.equal(await last("code_chat_sync_configure"),undefined);
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("account selection enters the unified picker and a stale receipt requires another review", async t => {
  const {evaluate,clickVisible,waitFor,last} = await reviewFixture(t);
  await clickVisible("#chat-refresh");
  await waitFor(`document.querySelector('${chatChoice(reviewFirst).replace("data-preview-id","data-chat-id")}')?.disabled===false`);
  await clickVisible(`[data-chat-id="${reviewFirst}"]`);
  await clickVisible("#chat-sync");
  await waitFor(`document.querySelector('${chatChoice(reviewFirst)}')?.checked`);
  await clickVisible(recipient("low"));
  await clickVisible("#sync-preview");
  await waitFor('document.querySelector("#sync-apply")?.disabled === false');
  await evaluate('fixture.stale=true');
  await clickVisible("#sync-apply");
  await waitFor('document.querySelector("#sync-preview-refresh")?.checkVisibility()');
  assert.ok(await evaluate('!document.querySelector("#sync-apply:not(:disabled)")'));
  await evaluate('fixture.stale=false');
  await clickVisible("#sync-preview-refresh");
  await waitFor('document.querySelector("#sync-apply")?.disabled === false');
  assert.equal(await evaluate('fixture.calls.filter(c=>c.action==="code_chat_catalog_apply").length'),1);
  await clickVisible("#sync-apply");
  await waitFor('document.querySelector("[data-sync-outcome]")?.checkVisibility()');
  assert.deepEqual(await last("code_chat_catalog_apply"),{ids:[reviewFirst],targets:["low"],receipt:"review-2"});
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("a partial transfer names its destination and preserves the recurring group", async t => {
  const {evaluate,clickVisible,waitFor,choose,last} = await reviewFixture(t);
  await evaluate('fixture.partialError="Finder profile is unavailable"; fixture.sync.accounts=["medium","low"];fixture.sync.automatic=true');
  await choose();
  await clickVisible(chatChoice(reviewSecond));
  await clickVisible(recipient("@finder"));
  await clickVisible("#sync-preview");
  await waitFor('document.querySelector("#sync-apply")?.disabled === false');
  await clickVisible("#sync-apply");
  await waitFor('document.querySelector("[data-sync-outcome=partial]")?.checkVisibility()');
  assert.match(await evaluate('document.getElementById("sync-preview-panel").innerText'),/Finder profile is unavailable/);
  assert.equal(await last("code_chat_sync_configure"),undefined);
  assert.deepEqual(await evaluate('fixture.sync.accounts'),["medium","low"]);
  assert.ok(await evaluate('fixture.sync.automatic'));
});

test("chat library imports and transfers only the selected conversations", async t => {
  const {evaluate,waitFor,click,destination,last} = await openChats(t);
  const texts = selector => evaluate(`document.querySelector(${JSON.stringify(selector)}).textContent`);
  await click('#chat-chat');
  await waitFor('!!document.querySelector(\'[data-chat-id="a"]\')');
  assert.equal(await evaluate('document.querySelectorAll("#chat-rows img").length'),0);
  assert.equal(await evaluate('document.querySelector("#chat-continue").disabled'),true);
  await click('#chat-export');
  assert.deepEqual(await last("chat_open_export"),{id:"medium"});
  await click('#chat-history');
  assert.deepEqual(await last("chat_open_history"),{id:"medium"});
  assert.match(await texts("#chat-library [role=status]"),/source@example.test/);
  await click("#chat-pick"); // Cancelled native picker.
  assert.equal(await last("chat_import"),undefined);
  await evaluate(`fixture.preview={path:'/fixture/export.zip',items:[{id:'x',title:'Design notes'},{id:'y',title:'Other conversation'}]}`);
  await click("#chat-pick");
  await waitFor('!!document.querySelector(\'[data-chat-id="x"]\')');
  assert.equal(await evaluate('document.querySelector("#chat-import").disabled'),true);
  assert.match(await texts("#chat-import"),/source@example.test/);
  await click('[data-chat-id="x"]');
  await click('#chat-import');
  await waitFor('!!document.querySelector("#chat-target")');
  assert.deepEqual(await last("chat_import"),{id:"medium",path:"/fixture/export.zip",ids:["x"]});
  assert.equal(await evaluate('document.querySelector(\'[data-chat-id="y"]\')'),null);
  await click('[data-chat-id="x"]');
  await destination("low");
  await evaluate(`document.querySelector('[data-chat-id="x"]').focus();
    fixture.records[2].name="Target"; fixture.poll()`);
  await waitFor('document.querySelector("#chat-target option[value=low]").textContent.includes("Target")');
  assert.deepEqual(await evaluate('[document.activeElement.dataset.chatId,document.activeElement.checked,document.querySelector("#chat-target").value]'),["x",true,"low"]);
  await click('#chat-copy');
  await waitFor('document.querySelector("#chat-library [role=status]").textContent.includes("Copied")');
  assert.deepEqual(await last("chat_copy"),{id:"medium",target:"low",ids:["x"]});
  await click('[data-chat-id="x"]');
  await evaluate(`fixture.handoff={path:'/fixture/notes.txt',opened:false,error:'Browser unavailable'}`);
  await click('#chat-continue');
  await waitFor('document.querySelector("#chat-library [role=alert]")?.textContent.includes("Browser unavailable")');
  assert.match(await texts("#chat-library [role=status]"),/notes\.txt/);
  assert.deepEqual(await last("chat_continue"),{id:"medium",target:"low",chat:"x"});
  await click('#chat-delete');
  await waitFor('document.querySelector("#chat-confirm").open');
  assert.match(await texts("#chat-confirm-title"),/local copies · 1/);
  assert.match(await texts("#chat-confirm-help"),/source@example\.test/);
  assert.match(await texts("#chat-confirm-help"),/Claude’s chat history/);
  assert.equal(await texts("#chat-confirm-list"),"Design notes");
  await click('#chat-confirm-cancel');
  assert.equal(await last("chat_delete"),undefined);
  await click('#chat-delete');
  await click('#chat-approve');
  await waitFor('!document.querySelector(\'[data-chat-id="x"]\')');
  assert.deepEqual(await last("chat_delete"),{id:"medium",ids:["x"]});
  assert.deepEqual(await evaluate('fixture.chatData.low.map(c=>c.id)'),["x"]);
  await evaluate('fixture.holdPicker=true');
  await click('#chat-pick');
  await waitFor('!!fixture.finishPicker');
  await click('[data-select="low"]');
  await waitFor('!!document.querySelector(\'[data-chat-id="x"]\')');
  await evaluate('fixture.finishPicker()');
  assert.equal(await evaluate('document.querySelector("#chat-import")'),null);
  assert.deepEqual(await last("code_chat_list"),{id:"medium",archived:false});
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("Claude Code sessions resume, fork, report a partial copy and restore from the archive", async t => {
  const {evaluate,waitFor,click,destination,last} = await openChats(t);
  assert.equal(await evaluate("document.querySelector('.chat-modes button').id"),"chat-code");
  assert.equal(await evaluate('document.querySelector("#chat-target").options.length'),2);
  await click('[data-chat-id="s1"]');
  await click('#chat-continue');
  assert.deepEqual(await last("code_chat_resume"),{id:"medium",chat:"s1"});
  await destination("low");
  await click('#chat-continue');
  assert.deepEqual(await last("code_chat_continue"),{id:"medium",target:"low",chat:"s1"});
  assert.equal(await last("code_chat_copy"),undefined);
  await click('[data-chat-id="s2"]');
  assert.equal(await evaluate('document.querySelector("#chat-continue").disabled'),true);
  await evaluate('fixture.conflict="s2"');
  await click('#chat-copy');
  await waitFor('document.querySelector("#chat-library [role=alert]")?.textContent.includes("Destination has changed")');
  assert.match(await evaluate('document.querySelector("#chat-library [role=status]").textContent'),/target@example\.test · 1/);
  assert.deepEqual(await evaluate('[...document.querySelectorAll("[data-chat-id]:checked")].map(n=>n.dataset.chatId)'),["s2"]);
  await click('#chat-archive');
  assert.match(await evaluate('document.querySelector("#chat-confirm-help").textContent'),/Close these sessions/);
  await click('#chat-approve');
  await waitFor('!document.querySelector(\'[data-chat-id="s2"]\')');
  assert.deepEqual(await last("code_chat_archive"),{id:"medium",chat:"s2"});
  await click('#chat-archived');
  await waitFor('!!document.querySelector("#chat-restore")');
  await click('[data-chat-id="s2"]');
  await click('#chat-restore');
  await waitFor('!document.querySelector(\'[data-chat-id="s2"]\')');
  assert.deepEqual(await last("code_chat_restore"),{id:"medium",chat:"s2"});
  assert.deepEqual(await evaluate('fixture.codeData.map(c=>c.id)'),["s1","s2"]);
  await evaluate('fixture.archive.push({id:"s3",title:"Archived session"});');
  await click('#chat-refresh');
  await waitFor('!!document.querySelector(\'[data-chat-id="s3"]\')');
  await click('[data-chat-id="s3"]');
  await click('#chat-delete');
  assert.match(await evaluate('document.querySelector("#chat-confirm-title").textContent'),/Permanently delete archived sessions · 1/);
  assert.match(await evaluate('document.querySelector("#chat-confirm-help").textContent'),/local archive of medium · source@example.test/);
  assert.equal(await evaluate('document.querySelector("#chat-confirm-list").textContent'),"Archived session");
  await click('#chat-confirm-cancel');
  assert.equal(await last("code_chat_delete"),undefined);
  await click('#chat-delete');
  await click('#chat-approve');
  await waitFor('!document.querySelector(\'[data-chat-id="s3"]\')');
  assert.deepEqual(await last("code_chat_delete"),{id:"medium",chat:"s3"});
  assert.deepEqual(await evaluate('fixture.codeData.map(c=>c.id)'),["s1","s2"]);
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("translated chat controls stay inside a narrow window and preserve intentional destinations", async t => {
  const {send,evaluate,waitFor,click,destination,last,changeLanguageAndReturn} = await openChats(t);
  await send("Emulation.setDeviceMetricsOverride",{width:320,height:760,deviceScaleFactor:1,mobile:false});
  await click('[data-chat-id="s1"]');
  await destination("low");
  for (const language of ["en","es","pt","it","de","uk","fr"]) {
    await changeLanguageAndReturn(language);
    const layout = await evaluate(`(() => {
      const library = document.querySelector("#chat-library");
      return {
        overflow:document.documentElement.scrollWidth > innerWidth + 1,
        clipped:[...library.querySelectorAll('button:not([hidden]),input[type=search],select')].filter(el => {
          const rect=el.getBoundingClientRect();
          return rect.left < -1 || rect.right > innerWidth+1 || el.tagName === 'BUTTON' && el.scrollWidth>el.clientWidth+1;
        }).map(el=>el.id),
        rawKeys:[...library.querySelectorAll('button')].map(el=>el.textContent).filter(text=>/^chat[A-Z]/.test(text)),
        selection:!!library.querySelector('[data-chat-id=s1]:checked'),
        destination:library.querySelector('select').value,
      };
    })()`);
    assert.deepEqual(layout,{overflow:false,clipped:[],rawKeys:[],selection:true,destination:"low"},language);
  }
  // A removed destination requires a fresh choice before a transfer or browser launch.
  await evaluate('fixture.records.splice(fixture.records.findIndex(a=>a.id==="low"),1); fixture.poll()');
  await waitFor('document.querySelector("#chat-target").value === ""');
  assert.equal(await evaluate('document.querySelector("#chat-continue").disabled'),true);
  assert.equal(await evaluate('document.querySelector("#chat-copy").disabled'),true);
  await evaluate('fixture.codeData=[]');
  await click('#chat-refresh');
  await waitFor('!document.querySelector("[data-chat-id]")');
  assert.equal(await evaluate('document.querySelector("#chat-select-shown").checkVisibility()'),false);
  assert.equal(await evaluate('document.querySelector("#chat-discover").checkVisibility()'),true);
  assert.equal(await last("chat_list"),undefined);
  assert.equal(await last("code_chat_discover"),undefined);
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("discover existing local sessions on demand and import only the selected transcripts", async t => {
  const {evaluate,waitFor,click,last} = await openChats(t);
  await evaluate("fixture.codeData=[]");
  await click('#chat-refresh');
  await waitFor('!!document.querySelector("#chat-library [data-ws-action=editor]")');
  await click('#chat-discover');
  await waitFor('!!document.querySelector(\'[data-chat-id="d1"]\')');
  assert.deepEqual(await last("code_chat_discover"),{id:"medium"});
  assert.equal(await evaluate('document.querySelector("#chat-import").disabled'),true);
  await click('[data-chat-id="d2"]');
  await click('#chat-cancel');
  assert.equal(await last("code_chat_import"),undefined);
  await click('#chat-discover');
  await waitFor('!!document.querySelector(\'[data-chat-id="d2"]\')');
  await click('[data-chat-id="d1"]');
  await click('#chat-import');
  await waitFor('!document.querySelector("#chat-import")');
  assert.deepEqual(await last("code_chat_import"),{id:"medium",chat:"d1"});
  assert.deepEqual(await evaluate('fixture.codeData.map(row=>row.id)'),["d1"]);

  await click('#chat-discover');
  await waitFor('!!document.querySelector("#chat-import")');
  await evaluate('fixture.conflict="d2"');
  await click('#chat-select-shown');
  await click('#chat-import');
  await waitFor('document.querySelector("#chat-library [role=alert]")?.textContent.includes("Destination has changed")');
  assert.deepEqual(await evaluate('[...document.querySelectorAll("[data-chat-id]:checked")].map(row=>row.dataset.chatId)'),["d2"]);
  assert.match(await evaluate('document.querySelector("#chat-library [role=status]").textContent'),/1/);
  assert.deepEqual(await evaluate('fixture.device.map(row=>row.id)'),["d1","d2"]);
  assert.equal(await last("chat_list"),undefined);
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("device history is searchable offline with import available after connecting the selected Code account", async t => {
  const {evaluate,waitFor,click,last} = await openChats(t);
  await evaluate('fixture.records[2].code_paired=false; fixture.poll()');
  await click('[data-select="low"]');
  await waitFor('!!document.querySelector("#chat-library [data-ws-action=login]")');
  assert.equal(await last("code_chat_discover"),undefined);
  assert.deepEqual(await last("code_chat_list"),{id:"medium",archived:false});
  await click('#chat-discover');
  await waitFor('!!document.querySelector(\'[data-chat-id="d2"]\')');
  await evaluate('document.querySelector("#chat-filter").value="Earlier";document.querySelector("#chat-filter").dispatchEvent(new Event("input",{bubbles:true}))');
  assert.equal(await evaluate('document.querySelector(\'[data-chat-id="d1"]\')'),null);
  await click('[data-chat-id="d2"]');
  assert.equal(await evaluate('document.querySelector("#chat-import").disabled'),true);
  await click('#chat-cancel');
  await waitFor('!!document.querySelector("#chat-discover")');
  assert.equal(await last("code_chat_import"),undefined);
  await click('#chat-discover');
  await waitFor('!!document.querySelector(\'[data-chat-id="d2"]\')');
  await click('[data-chat-id="d2"]');
  await click('#chat-library [data-ws-action=login]');
  assert.deepEqual(await last("workspace_login"),{id:"low"});
  await evaluate('fixture.records[2].code_paired=true; fixture.poll()');
  await waitFor('!document.querySelector("#chat-import").disabled');
  assert.equal(await evaluate('document.querySelector(\'[data-chat-id="d2"]\').checked'),true);
  await click('#chat-import');
  await waitFor('!document.querySelector("#chat-import")');
  assert.deepEqual(await last("code_chat_import"),{id:"low",chat:"d2"});
  assert.deepEqual(await last("code_chat_list"),{id:"low",archived:false});
  assert.equal(await last("chat_list"),undefined);
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("Desktop Code discovery verifies the chosen account before sharing the selected conversation", async t => {
  const {send,evaluate,waitFor,click,destination,last,changeLanguageAndReturn} = await openChats(t);
  assert.equal(await last("code_chat_desktop_discover"),undefined);
  await evaluate('fixture.records[2].code_paired=false;fixture.poll()');
  await click('#chat-desktop');
  await waitFor('!!document.querySelector("[data-chat-id=desktop-one]")');
  assert.deepEqual(await last("code_chat_desktop_discover"),{id:"medium"});
  assert.equal(await evaluate('document.querySelector("#chat-target").value'),"");
  assert.equal(await evaluate('document.querySelector("#chat-select-shown")'),null);
  assert.equal(await evaluate('document.querySelector("[data-chat-id=desktop-incomplete]").disabled'),true);
  assert.match(await evaluate('document.querySelector("[data-chat-id=desktop-incomplete]").parentElement.innerText'),/conversation file is missing/);
  assert.match(await evaluate('document.querySelector("[data-chat-id=desktop-one]").parentElement.innerText'),/Default Desktop profile/);
  assert.match(await evaluate('document.querySelector("[data-chat-id=desktop-two]").parentElement.innerText'),/source@example.test/);
  await click('[data-chat-id=desktop-one]');
  await click('[data-chat-id=desktop-two]');
  assert.deepEqual(await evaluate('[...document.querySelectorAll("[data-chat-id]:checked")].map(e=>e.dataset.chatId)'),["desktop-two"]);
  assert.equal(await evaluate('document.querySelector("#chat-continue").disabled'),true);
  await destination("low");
  await evaluate('const filter=document.querySelector("#chat-filter");filter.value="HARBOR";filter.dispatchEvent(new Event("input",{bubbles:true}))');
  assert.equal(await evaluate('document.querySelector("#chat-continue").disabled'),true);
  assert.equal(await evaluate('document.querySelector("[data-chat-id=desktop-two]")'),null);
  await click('[data-chat-id=desktop-one]');
  await evaluate('fixture.desktopResult={opened:true,mode:"verify",receipt:"wrong",email:"other@example.test"}');
  await click('#chat-continue');
  await waitFor('!!document.querySelector("#chat-library [role=alert]")');
  assert.equal(await evaluate('document.querySelector("#chat-continue").hasAttribute("aria-describedby")'),false);
  await evaluate('fixture.desktopResult=null');
  await click('#chat-continue');
  await waitFor('document.querySelector("#chat-continue").textContent.includes("I checked target@example.test")');
  assert.match(await evaluate('document.querySelector("#chat-status").innerText'),/check the account email.+target@example.test.+Confirm/s);
  assert.deepEqual(await last("code_chat_desktop_continue"),{id:"medium",target:"low",chat:"desktop-one"});
  assert.equal(await evaluate('fixture.calls.filter(c=>c.action==="code_chat_desktop_continue" && c.params.receipt).length'),0);
  await destination("medium");
  await destination("low");
  assert.equal(await evaluate('document.querySelector("#chat-status").textContent'),"");
  await click('#chat-continue');
  assert.deepEqual(await last("code_chat_desktop_continue"),{id:"medium",target:"low",chat:"desktop-one"});
  await click('#chat-continue');
  await waitFor('document.querySelector("#chat-status").textContent.includes("Asked Desktop")');
  assert.match(await evaluate('document.querySelector("#chat-status").textContent'),/Shared title.+target@example.test/);
  assert.deepEqual(await last("code_chat_desktop_continue"),{id:"medium",target:"low",chat:"desktop-one",receipt:"fixture-receipt"});
  assert.equal(await last("code_chat_continue"),undefined);
  assert.equal(await last("workspace_open_web"),undefined);
  await evaluate('fixture.desktopError = "Transcript changed"');
  await click('#chat-continue');
  await waitFor('document.querySelector("#chat-library [role=alert]")?.innerText.includes("Transcript changed")');
  await click('#chat-refresh');
  await waitFor('!!document.querySelector("[data-chat-id=desktop-two]")');
  assert.equal(await evaluate('document.querySelector("[data-chat-id]:checked")'),null);
  assert.equal(await evaluate('document.querySelector("#chat-continue").disabled'),true);
  await click('[data-chat-id=desktop-two]');
  await evaluate('fixture.desktopError=""');
  await click('#chat-continue');
  await waitFor('document.querySelector("#chat-continue").hasAttribute("aria-describedby")');
  await send("Emulation.setDeviceMetricsOverride",{width:320,height:800,deviceScaleFactor:1,mobile:false});
  for (const language of ["uk","es","pt","it","de","fr","en"]) {
    await changeLanguageAndReturn(language);
    assert.deepEqual(await evaluate(`(() => {
      const ui=document.querySelector("#chat-library");
      return {
        raw:/chatDesktop[A-Z]/.test(ui.innerText),
        overflow:document.documentElement.scrollWidth > innerWidth+1,
        selected:ui.querySelector("[data-chat-id]:checked")?.dataset.chatId,
        account:ui.querySelector("select").value,
        verify:ui.querySelector("#chat-continue").textContent.includes("target@example.test") && ui.querySelector("#chat-status").textContent.includes("target@example.test")
      };
    })()`),{raw:false,overflow:false,selected:"desktop-two",account:"low",verify:true},language);
  }
  await evaluate('fixture.desktopResult={opened:true,mode:"signin",session_id:"fixture-id"}');
  await click('#chat-continue');
  await waitFor('document.querySelector("#chat-status").textContent.includes("Sign in as target@example.test")');
  assert.deepEqual(await last("code_chat_desktop_continue"),{id:"medium",target:"low",chat:"desktop-two",receipt:"fixture-receipt"});
  await evaluate("fixture.desktopResult=null");
  await click('#chat-continue');
  await waitFor('document.querySelector("#chat-continue").hasAttribute("aria-describedby")');
  assert.deepEqual(await last("code_chat_desktop_continue"),{id:"medium",target:"low",chat:"desktop-two"});
  await click('[data-chat-id=desktop-one]');
  await click('[data-chat-id=desktop-two]');
  assert.equal(await evaluate('document.querySelector("#chat-continue").hasAttribute("aria-describedby")'),false);
  await click('#chat-continue');
  await waitFor('document.querySelector("#chat-continue").hasAttribute("aria-describedby")');
  await click('#chat-refresh');
  await waitFor('!document.querySelector("#chat-refresh").disabled');
  await click('[data-chat-id=desktop-two]');
  assert.equal(await evaluate('document.querySelector("#chat-continue").hasAttribute("aria-describedby")'),false);
  await evaluate('fixture.records.splice(fixture.records.findIndex(a=>a.id==="low"),1);fixture.poll()');
  await waitFor('document.querySelector("#chat-target").value === ""');
  assert.equal(await evaluate('document.querySelector("#chat-continue").disabled'),true);
  await click('#chat-cancel');
  await waitFor('!!document.querySelector("#chat-desktop")');
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("Desktop source discovery stays scoped through account changes and reports empty history", async t => {
  const {evaluate,waitFor,click,last} = await openChats(t);
  await evaluate("fixture.holdDesktop=true");
  await click('#chat-desktop');
  await waitFor('typeof fixture.finishDesktop === "function"');
  await click('[data-select="low"]');
  await waitFor('!!document.querySelector("#chat-desktop") && !document.querySelector("#chat-desktop").disabled');
  await evaluate('fixture.finishDesktop()');
  assert.equal(await evaluate('document.querySelector("[data-chat-id=desktop-one]")'),null);
  await evaluate("fixture.holdDesktop=false;fixture.desktop=[]");
  await click('#chat-desktop');
  await waitFor('document.querySelector("#chat-rows")?.textContent.includes("No local Code sessions")');
  assert.equal(await evaluate('document.querySelector("#chat-continue")'),null);
  assert.equal(await evaluate('document.querySelector("#chat-target")'),null);
  assert.deepEqual(await last("code_chat_desktop_discover"),{id:"low"});
  assert.equal(await last("code_chat_desktop_continue"),undefined);
  await evaluate('fixture.desktopReadOnly=true;fixture.desktop=[{id:"read-only",title:"A local session",project:"/fixture/demo",source:"default"}]');
  await click('#chat-refresh');
  await waitFor('document.querySelector("#chat-library").innerText.includes("available on macOS")');
  assert.equal(await evaluate('document.querySelector("#chat-filter").disabled'),false);
  await click('[data-chat-id=read-only]');
  assert.equal(await evaluate('document.querySelector("#chat-continue").disabled'),true);
  assert.equal(await evaluate('document.querySelector("#chat-target")'),null);
  assert.equal(await last("code_chat_desktop_continue"),undefined);
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("Desktop launcher commands use the chosen shared profile and explicit confirmations", {timeout:45000}, async t => {
  const {evaluate,waitFor,send,openTool,changeLanguageAndReturn} = await openDashboard(t, false, true);
  const click = selector => evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
  const op = (cmd, name) => `[data-launcher-action="${cmd}"]${name ? `[data-name="${name}"]` : ''}`;
  const last = operation => evaluate(`fixture.calls.filter(c => c.action === "desktop_launchers_action" && c.params.operation === ${JSON.stringify(operation)}).at(-1)?.params || null`);
  const rowNames = () => evaluate('fixture.launchers.map(r => r.name)');
  const submit = async () => {
    await click('#launcher-submit');
    await waitFor('!document.querySelector("#launcher-dialog").open && !CusageLaunchers.busy');
  };
  await evaluate(`fixture.launchers = [{name:"Work",running:true,is_default:false,broken:false},
    {name:"Main",running:false,is_default:true,broken:false},{name:"Old",running:false,is_default:false,broken:true}]`);
  await openTool('#open-launchers');
  await waitFor('document.querySelectorAll(".launcher-row").length === 3');
  assert.equal(await evaluate('document.querySelector("#content").hidden && !document.querySelector("#accounts [aria-current]")'),true);
  assert.equal(await evaluate(`document.querySelector('${op('open','Old')}').disabled`),true);
  await click(op('add'));
  await evaluate(`document.querySelector('#launcher-name').value = 'Test Work'; document.querySelector('#launcher-default').checked = true;
    document.querySelector('#launcher-style').value = 'image'; document.querySelector('#launcher-style').dispatchEvent(new Event('change',{bubbles:true}));`);
  await click('#launcher-picture');
  await waitFor("document.querySelector('#launcher-file').textContent === 'river & sea.png'");
  await evaluate("fixture.poll()");
  assert.equal(await evaluate("document.querySelector('#launcher-name').value"),"Test Work");
  await submit();
  assert.deepEqual(await last('add'),{operation:'add',name:'Test Work',default:true,icon:'/fixture/river & sea.png'});
  await click(op('rename','Test Work'));
  await evaluate("document.querySelector('#launcher-name').value = 'Personal'");
  await submit();
  assert.ok((await rowNames()).includes("Personal"));
  await click(op('icon','Personal'));
  await evaluate("document.querySelector('#launcher-style').value = 'claude'; document.querySelector('#launcher-custom-color').click(); document.querySelector('#launcher-color').value = '#112233'");
  await submit();
  assert.deepEqual(await last('icon'),{operation:'icon',name:'Personal',icon:'claude',color:'112233'});
  await click(op('open','Personal'));
  await waitFor("fixture.launchers.find(r=>r.name === 'Personal').running && !CusageLaunchers.busy");
  await click(op('quit','Personal'));
  await click('#launcher-cancel');
  assert.equal(await last('quit'),null);
  await click(op('quit','Personal'));
  await submit();
  assert.deepEqual(await last('quit'),{operation:'quit',name:'Personal'});
  await click(op('peers'));
  await waitFor("document.querySelector('#launcher-peers td')?.textContent === '<example task>'");
  await click('#launcher-maintenance summary');
  await click(op('doctor'));
  await waitFor("document.querySelector('#launcher-doctor').textContent === '<report from doctor>'");
  await click(op('repair'));
  await submit();
  assert.equal(await evaluate('fixture.launchers.some(r=>r.broken)'),false);
  await click(op('quit_all'));
  await click('#launcher-cancel');
  assert.equal(await last('quit_all'),null);
  await click(op('quit_all'));
  await submit();
  assert.equal(await evaluate('fixture.launchers.some(r=>r.running)'),false);
  await click(op('remove','Personal'));
  await waitFor("document.querySelector('#launcher-dialog-help').textContent.includes('Personal')");
  await click('#launcher-cancel');
  assert.ok((await rowNames()).includes("Personal"));
  await click(op('remove','Personal'));
  await submit();
  assert.deepEqual(await last('remove'),{operation:'remove',name:'Personal'});
  assert.equal((await rowNames()).includes("Personal"),false);
  await send('Emulation.setDeviceMetricsOverride',{width:320,height:840,deviceScaleFactor:1,mobile:false});
  for (const language of ['en','es','pt','it','de','uk','fr']) {
    await changeLanguageAndReturn(language);
    assert.equal(await evaluate("document.documentElement.scrollWidth <= innerWidth"),true, language);
    assert.equal(await evaluate("document.querySelector('#launcher-title').textContent === CusageI18n.t('launcherTitle')"),true);
  }
  await openTool('#open-cli-help');
  await waitFor(`document.querySelector('#cli-help').checkVisibility() && !![...document.querySelectorAll('#cli-help code')].find(n => n.textContent==='cusage desktop peers')`);
  await click('[data-select="medium"]');
  await waitFor('!document.querySelector("#content").hidden');
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("editing a launcher's color preserves its artwork and existing pictures survive save", async t => {
  const {evaluate,waitFor,openTool} = await openDashboard(t,false,true);
  await evaluate(`fixture.launchers = [
    {name:"Work",icon_style:"claude",icon_color:"118833",running:false,is_default:false,broken:false},
    {name:"Photo",icon_style:"image",icon_color:"118833",running:false,is_default:false,broken:false}
  ]`);
  await openTool('#open-launchers');
  await waitFor('document.querySelectorAll(".launcher-row").length === 2');
  const edit = name => evaluate(`document.querySelector('[data-launcher-action="icon"][data-name="${name}"]').click()`);
  const submit = async () => {
    await evaluate('document.querySelector("#launcher-submit").click()');
    await waitFor('!document.querySelector("#launcher-dialog").open && !CusageLaunchers.busy');
  };
  const changes = () => evaluate('fixture.calls.filter(c => c.action === "desktop_launchers_action" && c.params.operation === "icon").map(c => c.params)');
  await edit('Work');
  assert.equal(await evaluate('document.querySelector("#launcher-style").value'), 'claude');
  assert.equal(await evaluate('document.querySelector("#launcher-color").value'), '#118833');
  await evaluate('document.querySelector("#launcher-custom-color").click(); document.querySelector("#launcher-color").value = "#998877"');
  await submit();
  assert.deepEqual(await changes(),[{operation:'icon',name:'Work',color:'998877'}]);
  await edit('Photo');
  assert.equal(await evaluate('document.querySelector("#launcher-style").value'), 'image');
  assert.equal(await evaluate('document.querySelector("#launcher-color-row").hidden'), true);
  await submit();
  assert.equal((await changes()).length, 1);
  await edit('Photo');
  await evaluate('document.querySelector("#launcher-picture").click()');
  await waitFor('document.querySelector("#launcher-file").textContent.includes("river")');
  await submit();
  assert.deepEqual((await changes())[1], {operation:'icon',name:'Photo',icon:'/fixture/river & sea.png'});
});

test("Desktop launcher navigation is hidden on unsupported platforms", async t => {
  const {evaluate,openMenu} = await openDashboard(t);
  await openMenu();
  assert.equal(await evaluate('document.querySelector("#open-launchers").checkVisibility()'), false);
  assert.equal(await evaluate('fixture.calls.some(c=>c.action==="desktop_launchers_list")'),false);
});

test("changing the Desktop launcher source clears previous chat selections and scopes refresh", async t => {
  const {evaluate,waitFor,click,last} = await openChats(t);
  await evaluate('fixture.launcherSessions = {Studio:[{id:"studio-chat",title:"Studio conversation",project:"/fixture",source:"launcher",launcher:"Studio"}]}');
  await click('#chat-desktop');
  await waitFor('!!document.querySelector("#chat-launcher-source")');
  await click('[data-chat-id="desktop-one"]');
  await evaluate('const source = document.querySelector("#chat-launcher-source"); source.value="Studio"; source.dispatchEvent(new Event("change",{bubbles:true}))');
  await waitFor('!!document.querySelector("[data-chat-id=studio-chat]")');
  assert.deepEqual(await last("code_chat_desktop_discover"), {id:"medium",launcher:"Studio"});
  assert.equal(await evaluate('!!document.querySelector("[data-chat-id=desktop-one], [data-chat-id]:checked")'),false);
  assert.match(await evaluate('document.querySelector("#chat-rows").textContent'),/Studio/);
  await click('#chat-refresh');
  await waitFor('!document.querySelector("#chat-refresh").disabled');
  assert.deepEqual(await last("code_chat_desktop_discover"), {id:"medium",launcher:"Studio"});
});

test("the offline illustrated guide displays every topic in seven languages and supports keyboard zoom", {timeout:45000}, async t => {
  const {send,evaluate,waitFor,openTool,openMenu} = await openDashboard(t,true,true);
  async function select(selector,value) {
    await evaluate(`(() => {
      const control = document.querySelector(${JSON.stringify(selector)});
      control.value = ${JSON.stringify(value)};
      control.dispatchEvent(new Event('change', {bubbles:true}));
    })()`);
  }
  async function press(key,code) {
    await send('Input.dispatchKeyEvent',{type:'keyDown',key,code:key,windowsVirtualKeyCode:code,
      text:key === 'Enter' ? '\r' : ''});
    await send('Input.dispatchKeyEvent',{type:'keyUp',key,code:key,windowsVirtualKeyCode:code});
  }
  const images = `[...document.querySelectorAll('#user-guide img')].filter(img => img.checkVisibility())`;
  const modal = `document.querySelector('#guide-image-dialog')`;
  const illustrations = {
    account:['signin.webp'], desktopChats:['chats.webp','verify.webp'],
    launchers:['launcher-setup.webp','launchers.webp'], quota:['quota.webp'],
    sync:['sync-catalog.webp','sync-desktop.webp','sync-history.webp','sync-preview.webp','sync-results.webp'], workspace:['workspace.webp']
  };
  const topics = Object.keys(illustrations);

  await waitFor('!document.querySelector("#open-launchers").hidden');
  await openTool('#open-user-guide');
  await waitFor('document.querySelector("#user-guide").checkVisibility()');
  assert.deepEqual(await evaluate('[...document.querySelector("#guide-topic").options].map(o=>o.value).sort()'),topics);
  assert.equal(await evaluate('document.querySelector("#open-user-guide").getAttribute("aria-current")'),'page');
  await send('Emulation.setDeviceMetricsOverride',{width:320,height:820,deviceScaleFactor:1,mobile:false});
  const translations = new Map(topics.map(topic => [topic,new Set()]));
  for (const [index,language] of ['en','es','pt','it','de','uk','fr'].entries()) {
    const theme = index % 2 ? 'dark' : 'light';
    await openMenu();
    await select('#theme-choice',theme);
    await select('#language-choice',language);
    await waitFor(`document.documentElement.lang === ${JSON.stringify(language)}
      && document.documentElement.dataset.theme === ${JSON.stringify(theme)} && !document.querySelector('#language-choice').disabled`);
    await openTool('#open-user-guide');
    for (const topic of topics) {
      await select('#guide-topic',topic);
      await waitFor(`${images}.length > 0 && ${images}.every(img => img.complete && img.naturalWidth > 0)`);
      const article = await evaluate(`(() => {
        const panel = document.querySelector('#user-guide');
        const images = ${images};
        return {alts:images.map(i=>i.alt.trim()), files:images.map(i=>new URL(i.currentSrc).pathname.split('/').pop()),
          bundled:images.every(i=>i.currentSrc.startsWith(new URL('./guide-images/'+document.documentElement.lang+'/',document.baseURI).href)),
          dimensions:images.every(i=>Number(i.getAttribute('width'))>0
            && Number(i.getAttribute('width'))*i.naturalHeight === Number(i.getAttribute('height'))*i.naturalWidth),
          fits:document.documentElement.scrollWidth <= innerWidth + 1
            && images.every(i=>i.getBoundingClientRect().width <= panel.clientWidth+1)};
      })()`);
      assert.ok(article.bundled && article.fits,language+' '+topic+' should display a bundled image within the panel');
      assert.ok(article.dimensions,language+' '+topic+' should reserve the image dimensions before decoding');
      assert.ok(article.alts.every(Boolean),language+' '+topic+' should have descriptive image alternatives');
      assert.deepEqual(article.files.sort(),illustrations[topic]);
      translations.get(topic).add(article.alts.join(' '));
    }
  }
  for (const [topic,values] of translations)
    assert.equal(values.size,7,topic+' provides translated image descriptions');

  await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'reduce'}]});
  await waitFor('!document.querySelector("#guide-article").getAnimations().length');
  await select('#guide-topic','desktopChats');
  assert.equal(await evaluate('document.querySelector("#guide-article").getAnimations().length'),0);
  await evaluate('[...document.querySelectorAll("#user-guide [data-guide-zoom]")].at(-1).focus()');
  await press('Enter',13);
  await waitFor(`${modal}.matches(':modal') && ${modal}.contains(document.activeElement)
    && ${modal}.querySelector('img').currentSrc.endsWith('/fr/verify.webp')`);
  assert.ok(await evaluate(`${modal}.getAnimations().length === 0
    && document.querySelector('#guide-image-scroll').scrollWidth > document.querySelector('#guide-image-scroll').clientWidth
    && ${modal}.getBoundingClientRect().width <= innerWidth`),'enlarged image can be read by panning within the narrow dialog');
  const oldAlt = await evaluate(`${modal}.querySelector('img').alt`);
  // Simulate an external language change while the modal owns keyboard input.
  await select('#language-choice','uk');
  await waitFor(`${modal}.matches(':modal') && ${modal}.querySelector('img').alt !== ${JSON.stringify(oldAlt)}
    && ${modal}.querySelector('img').currentSrc.endsWith('/uk/verify.webp')`);
  await press('Escape',27);
  await waitFor(`!${modal}.open && document.activeElement === [...document.querySelectorAll('#user-guide [data-guide-zoom]')].at(-1)`);
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("contextual guide returns to the selected Code conversation or the launcher list", async t => {
  const {evaluate,waitFor,click,destination,last,openTool} = await openChats(t,true);
  await click('#chat-desktop');
  await waitFor('!!document.querySelector("[data-chat-id=desktop-one]")');
  await click('[data-chat-id=desktop-one]');
  await destination('low');
  const link = '#chat-library [data-open-guide="desktopChats"]';
  await click(link);
  await waitFor('document.querySelector("#user-guide").checkVisibility() && document.querySelector("#guide-topic").value === "desktopChats"');
  await evaluate('fixture.lastPoll=fixture.polls;fixture.poll()');
  await waitFor('fixture.polls > fixture.lastPoll');
  await click('#guide-back');
  await waitFor('document.activeElement.matches(\'#chat-library [data-open-guide="desktopChats"]\')');
  assert.deepEqual(await evaluate('[document.querySelector("[data-chat-id]:checked")?.dataset.chatId,document.querySelector("#chat-target")?.value]'),['desktop-one','low']);
  await click(link);
  await evaluate('fixture.records.splice(fixture.records.findIndex(r=>r.id==="low"),1);fixture.poll()');
  await waitFor('!document.querySelector("[data-select=low]")');
  await click('#guide-back');
  await waitFor('document.querySelector("#chat-target")?.value === "" && document.querySelector("#chat-continue").disabled');
  assert.equal(await last('code_chat_desktop_continue'),undefined);
  await openTool('#open-launchers');
  await click('#launchers [data-open-guide=launchers]');
  await waitFor('document.querySelector("#user-guide").checkVisibility() && document.querySelector("#guide-topic").value === "launchers"');
  await click('#guide-back');
  await waitFor('document.activeElement.matches("#launchers [data-open-guide=launchers]")');
  assert.equal(await evaluate('document.querySelector("#open-launchers").getAttribute("aria-current")'),'page');
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("the guide is available without an account on platforms without Desktop launchers", async t => {
  const {evaluate,waitFor,openTool} = await openDashboard(t,true);
  await openTool("#open-user-guide");
  await waitFor('document.querySelector("#user-guide").checkVisibility()');
  assert.deepEqual(await evaluate('[...document.querySelector("#guide-topic").options].map(o=>o.value).sort()'),['account','quota','sync','workspace']);
  await evaluate('const topic = document.querySelector("#guide-topic");topic.value="workspace";topic.dispatchEvent(new Event("change"))');
  await evaluate('document.querySelector("#guide-go").click()');
  await waitFor('document.activeElement.matches(\'[data-auth="start"]\')');
  assert.equal(await evaluate('fixture.calls.some(c=>c.action==="auth_start")'),false);
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("the guide takes a connected account to quota, workspace or local chats without opening Claude", async t => {
  const {evaluate,waitFor,click,last,openTool} = await openChats(t,true);
  for (const [topic,target] of [['quota','#content h1'],['workspace','#workspace-directory'],['desktopChats','#chat-desktop'],['sync','#sync-heading']]) {
    await openTool('#open-user-guide');
    await evaluate(`{ const select = document.querySelector("#guide-topic");select.value=${JSON.stringify(topic)};select.dispatchEvent(new Event("change")); }`);
    await click('#guide-go');
    await waitFor(`document.activeElement.matches(${JSON.stringify(target)}) && document.activeElement.checkVisibility()`);
  }
  assert.equal(await evaluate('document.querySelector("#open-sync").getAttribute("aria-current")'), 'page');
  assert.equal(await last('code_chat_desktop_continue'),undefined);
  assert.equal(await last('workspace_open_default'),undefined);
  assert.deepEqual(await evaluate('fixtureErrors'),[]);
});

test("session lookup keeps keyboard focus and replaces stale recipients while loading, on failure and when empty", async t => {
  const {evaluate,waitFor,openTool,send} = await openDashboard(t,false,true);
  const peers = '[data-launcher-action="peers"]';
  await openTool("#open-launchers");
  await waitFor("!CusageLaunchers.busy");
  const lookup = async () => {
    await evaluate(`document.querySelector('${peers}').focus()`);
    await send("Input.dispatchKeyEvent",{type:"keyDown",key:"Enter",code:"Enter",windowsVirtualKeyCode:13,text:"\r"});
    await send("Input.dispatchKeyEvent",{type:"keyUp",key:"Enter",code:"Enter",windowsVirtualKeyCode:13});
  };
  await lookup();
  await waitFor("!!document.querySelector('#launcher-peers td')");
  assert.equal(await evaluate("document.activeElement.dataset.launcherAction"),"peers");

  await evaluate(`const originalLookup = window.__TAURI__.core.invoke;
    window.__TAURI__.core.invoke = (command,args) => args?.params?.operation === 'peers'
      ? new Promise((resolve,reject) => { fixture.finishLookup=resolve; fixture.failLookup=reject; }) : originalLookup(command,args)`);
  await lookup();
  await waitFor("!!fixture.failLookup && CusageLaunchers.busy");
  assert.equal(await evaluate("document.activeElement.dataset.launcherAction"),"peers");
  assert.ok(await evaluate("!document.querySelector('#launcher-peers table') && document.querySelector('#launcher-peers [role=status]').checkVisibility()"));
  await evaluate("fixture.failLookup(new Error('Local session list unavailable'))");
  await waitFor("!CusageLaunchers.busy");
  assert.ok(await evaluate("document.querySelector('#launcher-peers [role=alert]')?.textContent.includes('Local session list unavailable')"));
  await lookup();
  await evaluate("fixture.finishLookup({ok:true, rows:[], output:''})");
  await waitFor("!CusageLaunchers.busy");
  assert.equal(await evaluate("document.querySelector('#launcher-peers').textContent"),await evaluate("CusageI18n.t('launcherNoPeers')"));
  assert.ok(await evaluate("!document.querySelector('#launcher-peers [role=alert]')"));
  await evaluate("fixture.finishLookup=null; document.querySelector('[data-launcher-action=list]').click()");
  await waitFor("typeof fixture.finishLookup === 'function'");
  await evaluate("fixture.finishLookup({ok:true,rows:[{session:'Review',account:'?',status:'idle'}]})");
  await waitFor("!CusageLaunchers.busy");
  assert.deepEqual(await evaluate("[...document.querySelectorAll('#launcher-peers td')].map(n=>n.textContent)"),
    ["Review",await evaluate("CusageI18n.t('launcherUnknown')"),await evaluate("CusageI18n.t('launcherIdle')")]);
});

test("a downloaded update waits for changes to the sync group to be saved or reverted", async t => {
  const {evaluate,waitFor,openTool,clickVisible} = await openDashboard(t);
  await evaluate(`fixture.confirm('medium'); fixture.confirm('low');
    fixture.update={mode:'self',stage:'ready',current:'1.0.0',version:'1.1.0'}; fixture.poll()`);
  await clickVisible("#open-sync");
  await waitFor("!!document.querySelector('#sync-select-all:not(:disabled)')");
  await clickVisible("#sync-settings summary");
  await clickVisible("#sync-select-all");
  await waitFor("!!document.querySelector('#sync-save:not(:disabled)')");
  await openTool("#open-updates");
  await waitFor("document.querySelector('#updates-primary').dataset.action === 'install'");
  assert.equal(await evaluate("document.querySelector('#updates-primary').getAttribute('aria-disabled')"),"true");
  assert.ok(await evaluate("document.querySelector('#updates-guard').checkVisibility()"));
  await clickVisible("#updates-close");
  await clickVisible("#app-menu-back");
  await clickVisible("#sync-select-all");
  await waitFor("!document.querySelector('#sync-save')");
  await openTool("#open-updates");
  await waitFor("document.querySelector('#updates-primary').getAttribute('aria-disabled') === 'false'");
  assert.ok(await evaluate("document.querySelector('#updates-guard').hidden"));
});

test("Updates reports an unreadable initial status and retries detection before offering an install method", async t => {
  const {evaluate,waitFor,send,openTool,clickVisible} = await openDashboard(t);
  await send("Page.addScriptToEvaluateOnNewDocument",{source:`window.fixture.updaterActions=[];
    const baseUpdater = window.__TAURI__.core.invoke;
    window.__TAURI__.core.invoke = async (cmd,args) => {
      if(cmd!=='updater_action') return baseUpdater(cmd,args);
      fixture.updaterActions.push(args.action);
      if(!fixture.updaterRecovered) throw new Error('Update service unavailable');
      return {stage:'idle',mode:'homebrew',current:'1.0.0'};
    }`});
  await send("Page.reload");
  await waitFor("fixture.updaterActions?.includes('status')");
  await openTool("#open-updates");
  await waitFor("document.querySelector('#updates-primary').checkVisibility()");
  assert.ok(await evaluate("document.querySelector('#updates-state').textContent && document.querySelector('#updates-details pre').textContent.includes('Update service unavailable')"));
  await evaluate("fixture.updaterRecovered=true");
  await clickVisible("#updates-primary");
  await waitFor("document.querySelector('#updates-panel').dataset.mode === 'homebrew'");
  assert.ok(await evaluate("document.querySelector('#updates-package-command').textContent.includes('brew upgrade') && document.querySelector('#updates-primary').hidden"));
  assert.ok(await evaluate("fixture.updaterActions.every(a=>a==='status')"));
});

test("a quota without an observation time displays its reset and adds a checked time when received", async t => {
  const {evaluate,waitFor} = await openDashboard(t);
  await evaluate("document.querySelector('[data-select=medium]').click()");
  const stamps = "document.querySelectorAll('.meter .timestamp')";
  await waitFor("!!document.querySelector('.meter progress')");
  const windows = await evaluate("fixture.records.find(a=>a.id==='medium').windows.length");
  assert.equal(await evaluate(stamps+".length"),windows);
  await evaluate("fixture.records.find(a=>a.id==='medium').windows.forEach(w=>w.observed_at=Math.floor(Date.now()/1000)); fixture.poll()");
  await waitFor(stamps+".length === "+windows*2);
});

test("catalog paging keeps keyboard focus and selects all available source matches across pages", async t => {
  const {evaluate,clickVisible,waitFor,choose,last} = await reviewFixture(t);
  await evaluate(`fixture.catalog=Array.from({length:105},(_,i)=>({
    id:'chat'+i,title:'Session '+i,sources:i<98?['@launcher:Atlas']:['@finder'],
    modified_at:1700000000-i,unavailable:i===1?'active':null
  }));
  fixture.catalogErrors=[1,2,3].map(n=>({source:'@finder',detail:'Source issue '+n}));`);
  await choose();
  assert.equal(await evaluate('document.querySelectorAll("[data-preview-id]").length'),40);
  const count = () => evaluate('document.querySelector("#sync-preview-count").textContent');
  assert.equal(await count(),"Total 105 · Available 104 · Selected 0");
  assert.ok(await evaluate(`document.querySelector(".catalog-diagnostics > p").textContent.includes("Source issue 1") &&
    !document.querySelector("#catalog-issues").open && document.querySelector("#catalog-issues summary").textContent.includes("(2)")`));
  await clickVisible("#catalog-issues summary");
  assert.ok(await evaluate('document.querySelector("#catalog-issues li:last-child").checkVisibility()'));
  await clickVisible("#catalog-issues summary");
  await clickVisible("#sync-preview-more");
  assert.equal(await evaluate("document.activeElement.dataset.previewId"),"chat40");
  await clickVisible("#sync-preview-more");
  assert.equal(await evaluate("document.activeElement.dataset.previewId"),"chat80");
  await evaluate(`{const search=document.querySelector("#sync-preview-filter");search.value="atlas";
    search.dispatchEvent(new Event("input",{bubbles:true}));}`);
  await clickVisible("#sync-preview-all");
  assert.equal(await count(),"Matches 98 of 105 · Available in results 97 · Selected overall 97");
  await clickVisible(recipient("low"));
  await clickVisible("#sync-preview");
  await waitFor('document.querySelector("#sync-apply")?.disabled === false');
  const plan = await last("code_chat_catalog_preview");
  assert.equal(plan.ids.length,97);
  assert.deepEqual(plan.targets,["low"]);
  assert.ok(!plan.ids.includes("chat1") && !plan.ids.includes("chat98"));
  assert.equal(await last("code_chat_catalog_apply"),undefined);
  await clickVisible("#sync-preview-back");
  await waitFor('document.querySelector("#sync-preview-filter")?.checkVisibility()');
  assert.equal(await count(),"Matches 98 of 105 · Available in results 97 · Selected overall 97");
  assert.ok(await evaluate('document.querySelector("[data-preview-target=low]").checked'));
  assert.deepEqual(await evaluate("fixtureErrors"),[]);
});

test("catalog reads can be retried and a failed preview cannot authorize a transfer", async t => {
  const {evaluate,clickVisible,waitFor,last} = await reviewFixture(t);
  await evaluate('fixture.catalogError="Test catalog offline"');
  await clickVisible("#open-sync");
  await waitFor('document.querySelector("#sync-pick")?.disabled === false');
  await clickVisible("#sync-pick");
  await waitFor('document.querySelector("#sync-preview-panel [role=alert]")?.textContent.includes("Test catalog offline")');
  assert.equal(await last("code_chat_catalog_apply"),undefined);
  await evaluate('fixture.catalogError=null');
  await clickVisible("#sync-preview-refresh");
  await waitFor(`document.querySelector('${chatChoice(reviewFirst)}')?.disabled === false`);
  await clickVisible(chatChoice(reviewFirst));
  await clickVisible(recipient("low"));
  await evaluate('fixture.previewError="Test preview unavailable"');
  await clickVisible("#sync-preview");
  await waitFor('document.querySelector("#sync-preview-panel [role=alert]")?.textContent.includes("Test preview unavailable")');
  assert.ok(await evaluate('!document.querySelector("#sync-apply:not(:disabled)")'));
  await evaluate('fixture.previewError=null');
  await clickVisible("#sync-preview-refresh");
  await waitFor('document.querySelector("#sync-apply")?.disabled === false');
  assert.deepEqual(await last("code_chat_catalog_preview"),{ids:[reviewFirst],targets:["low"]});
  assert.equal(await last("code_chat_catalog_apply"),undefined);
  assert.equal(await last("code_chat_sync_configure"),undefined);
});
