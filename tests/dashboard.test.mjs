// Exercise the packaged HTML, JavaScript and CSS with a synthetic Tauri backend.
import assert from "node:assert/strict";
import {test} from "node:test";
import {openPage} from "./chromium.mjs";

function installFixture() {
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
  const fixture = window.fixture = {records, language:"en", polls:0};
  window.__TAURI__ = {core:{invoke:async (command, {action,params} = {}) => {
    if (command !== "dispatch") return {mode:"portable", stage:"idle", current:"test"};
    if (action === "list") { fixture.polls++; return structuredClone(records); }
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
    const ring = row.querySelector(".quota-ring");
    const name = row.querySelector("strong");
    const box = row.getBoundingClientRect();
    for (const element of [name, ring, ...row.querySelectorAll(".quota-reading")]) {
      const range = document.createRange();
      range.selectNodeContents(element);
      for (const rect of range.getClientRects()) {
        if (rect.left < box.left - 1 || rect.right > box.right + 1 ||
            rect.top < box.top - 1 || rect.bottom > box.bottom + 1)
          errors.push([row.dataset.select, element.className || element.tagName]);
      }
      if (element.clientWidth && element.scrollWidth > element.clientWidth + 1)
        errors.push([row.dataset.select,"horizontal clipping",element.textContent]);
    }
    rows[row.dataset.select] = {
      level:ring.dataset.level, angle:parseFloat(ring.style.getPropertyValue("--quota-angle")) || 0,
      label:row.getAttribute("aria-label"), name:name.textContent,
      values:[...row.querySelectorAll(".quota-reading b")].map(n => n.textContent)
    };
  }
  return {rows, errors, full:format.format(1), decimal:format.format(0.805), zero:format.format(0),
    waiting:CusageI18n.t("waiting"), ended:CusageI18n.t("ended"),
    overflow:document.documentElement.scrollWidth - window.innerWidth};
}

test("sidebar rings, narrow translated layouts, and keyboard state across polls", {timeout:45000}, async t => {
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
  await send("Page.addScriptToEvaluateOnNewDocument",{source:`(${installFixture})()`});
  await send("Page.navigate",{url:new URL("../ui/index.html",import.meta.url).href});
  await send("Page.bringToFront");
  await waitFor('document.querySelectorAll("#accounts [data-select]").length === 6');
  for (const width of [320,590,800]) {
    await send("Emulation.setDeviceMetricsOverride",{width,height:760,deviceScaleFactor:1,mobile:false});
    for (const language of ["en","es","pt","it","de","uk","fr"]) {
      await evaluate(`(() => { const input = document.querySelector("#language-choice");
        input.value = "${language}"; input.dispatchEvent(new Event("change")); })()`);
      await waitFor(`document.documentElement.lang === "${language}" && !document.querySelector("#language-choice").disabled`);
      const snapshot = await evaluate(`(${readSidebar})()`);
      const {rows,errors,full,decimal,zero,waiting,ended,overflow} = snapshot;
      const layout = language + " at " + width + "px";
      assert.deepEqual(errors,[],layout);
      assert.ok(overflow <= 1,layout + " page overflow " + overflow);
      assert.deepEqual(rows.long.values,[decimal,full]);
      assert.ok(rows.long.label.startsWith(rows.long.name));
      assert.deepEqual(rows.low.values[0],zero);
      assert.ok(rows.expired.label.includes(ended));
      assert.ok(rows.missing.label.includes(waiting));
      assert.deepEqual(rows.expired.values,["—","—"]);
      assert.deepEqual(rows.missing.values,["—","—"]);
      assert.equal(rows.partial.values[0],"—");
      for (const [id,level,remaining] of [["long","high",80.5],["medium","medium",30],["low","low",0],
        ["partial","medium",45],["expired","unknown",0],["missing","unknown",0]]) {
        assert.equal(rows[id].level,level,layout + " " + id);
        assert.ok(Math.abs(rows[id].angle - remaining*3.6) < 0.01,layout + " " + id);
      }
    }
  }
  await evaluate(`document.querySelector('[data-select="medium"]').focus();
    fixture.records[1].windows[1].used_percent = 95; fixture.poll()`);
  await waitFor(`document.querySelector('[data-select="medium"] .quota-ring').dataset.level === "low"`);
  assert.equal(await evaluate("document.activeElement.dataset.select"),"medium");
  await evaluate(`document.querySelector('[data-page="settings"]').click();
    const input = document.querySelector("#account-name");
    input.focus(); input.value="Unsaved rename"; input.setSelectionRange(2,7);
    fixture.records[0].name="Server rename"; fixture.poll()`);
  await waitFor(`document.querySelector("#account-name").defaultValue === "Server rename"`);
  assert.deepEqual(await evaluate(`[document.activeElement.id, document.activeElement.value,
    document.activeElement.selectionStart, document.activeElement.selectionEnd]`),
    ["account-name","Unsaved rename",2,7]);

  await evaluate(`document.querySelector('#open-updates').click()`);
  assert.deepEqual(await evaluate(`[getComputedStyle(document.querySelector('.shell')).filter,
    getComputedStyle(document.querySelector('#updates-panel')).filter]`), ["blur(2px)", "none"]);
  await evaluate(`document.querySelector('#updates-close').click()`);
  await waitFor(`!document.body.classList.contains('updates-open')`);
  assert.equal(await evaluate(`getComputedStyle(document.querySelector('.shell')).filter`), "none");
});
