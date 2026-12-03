// Real DOM/layout tests. The isolated browser fulfills fake Claude URLs from these fixtures.
import {test} from "node:test";
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {openPage} from "../../tests/chromium.mjs";

// The first headless Chrome launch on hosted Windows runners can take more than 45 seconds.
test("rendered settings extraction, privacy and account switches", {timeout:process.platform === "win32" ? 120000 : 45000}, async t => {
  const files = {};
  for (const page of ["usage","billing"]) files[page] = await readFile(new URL(page + ".html",import.meta.url),"utf8");
  const parser = await readFile(new URL("../parser.js",import.meta.url),"utf8");
  const {send, evaluate} = await openPage(t, url => {
    const matched = url.match(/^https:\/\/claude\.ai\/settings\/(usage|billing)$/);
    const body = matched ? files[matched[1]] : "";
    return {responseCode:matched ? 200 : 404,
      responseHeaders:[{name:"Content-Type",value:"text/html; charset=utf-8"}],
      body:Buffer.from(body).toString("base64")};
  });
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
