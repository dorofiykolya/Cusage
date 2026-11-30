// Real DOM/layout tests. The isolated browser fulfills fake Claude URLs from these fixtures.
import {test} from "node:test";
import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {existsSync} from "node:fs";
import {mkdtemp,readFile,rm} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";

test("rendered settings extraction, privacy and account switches", {timeout:45000}, async t => {
  const browser = [
    process.env.CUSAGE_TEST_BROWSER,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/usr/bin/chromium", "/usr/bin/chromium-browser","/usr/bin/google-chrome",
    process.env.PROGRAMFILES && join(process.env.PROGRAMFILES,"Google/Chrome/Application/chrome.exe"),
    process.env["PROGRAMFILES(X86)"] && join(process.env["PROGRAMFILES(X86)"],"Microsoft/Edge/Application/msedge.exe")
  ].find(p => p && existsSync(p));
  assert.ok(browser, "Set CUSAGE_TEST_BROWSER to a Chrome/Chromium/Edge executable");
  const dir = await mkdtemp(join(tmpdir(),"cusage-test-"));
  const proc = spawn(browser,["--headless=new","--disable-gpu","--disable-background-networking",
    "--no-first-run","--remote-debugging-pipe","--user-data-dir=" + dir],{stdio:["ignore","ignore","ignore","pipe","pipe"]});
  t.after(async () => {
    if (proc.exitCode === null && proc.signalCode === null) {
      const closed = new Promise(r => proc.once("exit",r));
      proc.kill();
      await closed;
    }
    await rm(dir,{recursive:true,force:true,maxRetries:3,retryDelay:100});
  });
  let id = 0, buf = Buffer.alloc(0), session;
  const pending = new Map();
  const files = {};
  for (const page of ["usage","billing"]) files[page] = await readFile(new URL(page + ".html",import.meta.url),"utf8");
  const parser = await readFile(new URL("../parser.js",import.meta.url),"utf8");
  function send(method, params={}, sessionId=session) {
    const seq = ++id;
    const queued = new Promise((resolve,reject) => pending.set(seq,{resolve,reject}));
    proc.stdio[3].write(JSON.stringify({id:seq,method,params,sessionId}) + "\0");
    return queued;
  }
  proc.stdio[4].on("data", chunk => {
    buf = Buffer.concat([buf,chunk]);
    let end;
    while ((end = buf.indexOf(0)) >= 0) {
      const message = JSON.parse(buf.subarray(0,end));
      buf = buf.subarray(end+1);
      if (message.id) {
        const p = pending.get(message.id);
        pending.delete(message.id);
        if (message.error) p.reject(new Error(message.error.message)); else p.resolve(message.result);
      } else if (message.method === "Fetch.requestPaused") {
        const {request,requestId} = message.params;
        const matched = request.url.match(/^https:\/\/claude\.ai\/settings\/(usage|billing)$/);
        const body = matched ? files[matched[1]] : "";
        void send("Fetch.fulfillRequest",{requestId,responseCode:matched ? 200 : 404,
          responseHeaders:[{name:"Content-Type",value:"text/html; charset=utf-8"}],body:Buffer.from(body).toString("base64")},message.sessionId);
      }
    }
  });
  const {targetId} = await send("Target.createTarget",{url:"about:blank"});
  ({sessionId:session} = await send("Target.attachToTarget",{targetId,flatten:true}));
  await send("Fetch.enable",{patterns:[{urlPattern:"*"}]});
  async function evaluate(expression) {
    const r = await send("Runtime.evaluate",{expression,awaitPromise:true,returnByValue:true});
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result.value;
  }
  async function visit(page) {
    await send("Page.navigate",{url:"https://claude.ai/settings/" + page});
    for (let i=0; i<50; i++) {
      if (await evaluate('document.readyState === "complete" && !!document.querySelector("main")')) break;
      await new Promise(r => setTimeout(r,60));
    }
    await evaluate(parser);
  }
  await visit("usage");
  const readUsage = () => evaluate('claudeUseReadSettings("usage")');
  const a = await readUsage();
  assert.equal(a.email,"alex@example.test");
  assert.deepEqual(a.data.windows.map(w => [w.key,w.used_percent]),[["five_hour",38],["seven_day",21],["seven_day_fable",16]]);
  assert.equal(a.data.windows[1].reset_at,Date.parse("2026-12-04T08:00:00Z")/1000);
  assert.ok(Math.abs(a.data.windows[0].reset_at - Date.now()/1000 - 8100) < 5);
  assert.equal(a.data.bonus.available,true);
  assert.equal(a.data.bonus.expires_at,Date.parse("2026-12-05T09:30:00Z")/1000);
  assert.equal(await evaluate('document.body.dataset.redeemed'),undefined);
  await evaluate('document.querySelector("section p").textContent="Resets 7:00 PM"');
  let clockRead = await readUsage();
  const clock = new Date(clockRead.data.windows[0].reset_at * 1000);
  assert.equal(clock.getHours(),19);
  assert.ok(+clock >= Date.now() && +clock - Date.now() <= 25 * 3600_000);
  await evaluate('document.querySelector("section p").textContent="Resets in 3h 25m"');
  assert.ok(Math.abs((await readUsage()).data.windows[0].reset_at - Date.now()/1000 - 12300) < 5);
  await evaluate('document.querySelector("section p").textContent="Resets 7:00 PM ArbitraryZone"');
  assert.equal((await readUsage()).data.windows[0].reset_at,undefined);
  await evaluate('document.querySelector("strong").textContent="Weekly limit (all models)"; document.querySelector("time").outerHTML="Fri 8:00 PM"');
  clockRead = await readUsage();
  const weekClock = new Date(clockRead.data.windows.find(w => w.key === "seven_day").reset_at * 1000);
  assert.equal(weekClock.getDay(),5);
  assert.equal(weekClock.getHours(),20);
  await evaluate('document.querySelector("#offer").innerHTML="<h2>Limit resets</h2><p>No resets available</p>"');
  assert.equal((await readUsage()).data.bonus.available,false);
  await evaluate('document.querySelector("#offer").remove()');
  assert.equal((await readUsage()).data.bonus,undefined);
  await evaluate('document.querySelector("#myaccount div").textContent="other@example.test"');
  assert.equal((await readUsage()).email,"other@example.test");
  await evaluate('document.querySelector("#myaccount").append(" second@example.test")');
  assert.deepEqual(await readUsage(),{problem:"identity"});
  await evaluate(`document.querySelector("#myaccount").innerHTML='<button role="menuitem">Switch to other@example.test</button>'`);
  assert.deepEqual(await readUsage(),{problem:"identity"});
  await evaluate(`document.querySelector("#myaccount").innerHTML='<div>alex@example.test</div><div role="menuitemradio" aria-checked="false">Personal</div><div role="menuitemradio" aria-checked="true">Team example</div>'`);
  assert.deepEqual(await readUsage(),{problem:"workspace"});
  await evaluate(`const opts=document.querySelectorAll('[role="menuitemradio"]');opts[0].setAttribute("aria-checked","true");opts[1].setAttribute("aria-checked","false")`);
  assert.equal((await readUsage()).email,"alex@example.test");
  await evaluate('document.querySelector("nav").remove();document.querySelector("main").append("unknown@example.test")');
  assert.deepEqual(await readUsage(),{problem:"identity"});
  await visit("billing");
  const b = await evaluate('claudeUseReadSettings("billing")');
  assert.equal(b.email,"alex@example.test");
  assert.equal(b.data.billing.plan,"Claude Max 5x");
  assert.equal(b.data.billing.price,"£100 / month");
  assert.equal(b.data.billing.renewal_at,Date.parse("2026-12-08T00:00:00Z")/1000);
  assert.equal(JSON.stringify(b.data).includes("1097"),false);
  await evaluate(`document.querySelector("section").innerHTML='<h2>Claude Pro</h2><p>£18.00</p><p>Billed monthly</p><p>Renews on December 8, 2026</p><button>Manage subscription</button>'`);
  const alt = await evaluate('claudeUseReadSettings("billing")');
  assert.equal(alt.data.billing.price,"£18.00 · Billed monthly");
  assert.equal(alt.data.billing.renewal_text,"Renews on December 8, 2026");
  assert.equal(alt.data.billing.renewal_at,undefined);
  await evaluate('document.querySelector("section").remove()');
  assert.equal((await evaluate('claudeUseReadSettings("billing")')).problem,"layout");
});
