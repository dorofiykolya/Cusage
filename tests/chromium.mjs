// A real Chromium page driven over its private debugging pipes. Tests supply all data.
import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {existsSync} from "node:fs";
import {mkdtemp,rm} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";

export async function openPage(t, fulfill) {
  const browser = [
    process.env.CUSAGE_TEST_BROWSER,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser",
    process.env.PROGRAMFILES && join(process.env.PROGRAMFILES,"Google/Chrome/Application/chrome.exe"),
    process.env["PROGRAMFILES(X86)"] && join(process.env["PROGRAMFILES(X86)"],"Microsoft/Edge/Application/msedge.exe")
  ].find(p => p && existsSync(p));
  assert.ok(browser, "Set CUSAGE_TEST_BROWSER to a Chrome/Chromium/Edge executable");
  const dir = await mkdtemp(join(tmpdir(),"cusage-test-"));
  const flags = ["--headless=new","--disable-gpu","--disable-background-networking",
    "--host-resolver-rules=MAP * ~NOTFOUND","--no-first-run","--remote-debugging-pipe"];
  if (process.platform === "linux") {
    flags.push("--disable-dev-shm-usage");
    // Only the disposable CI fixture browser opts in. Its pages are fulfilled locally.
    if (process.env.CUSAGE_TEST_BROWSER_NO_SANDBOX === "1") flags.push("--no-sandbox");
  }
  t.diagnostic(`Browser: ${browser} ${flags.join(" ")}`);
  const proc = spawn(browser,[...flags,"--user-data-dir=" + dir],{stdio:["ignore","ignore","pipe","pipe","pipe"]});
  let closing = false, failure, stderr = "";
  const pending = new Map();
  const closed = new Promise(resolve => proc.once("close",resolve));
  proc.stderr.setEncoding("utf8");
  proc.stderr.on("data",chunk => { stderr = (stderr + chunk).slice(-8192); });
  function fail(reason) {
    if (closing || failure) return;
    failure = new Error(`${browser}: ${reason}\n${stderr.trim() || "(no browser stderr)"}`);
    for (const request of pending.values()) request.reject(failure);
    pending.clear();
  }
  proc.on("error",error => fail(error.message));
  proc.once("close",(code,signal) => fail(`browser exited (code=${code}, signal=${signal})`));
  for (const pipe of [proc.stdio[3],proc.stdio[4]]) {
    pipe.on("error",error => fail(`debugging pipe: ${error.message}`));
  }
  t.after(async () => {
    closing = true;
    if (proc.exitCode === null && proc.signalCode === null) proc.kill();
    await closed;
    if (failure && stderr) t.diagnostic(stderr.trim());
    await rm(dir,{recursive:true,force:true,maxRetries:3,retryDelay:100});
  });
  let id = 0, buf = Buffer.alloc(0), session;
  function send(method, params={}, sessionId=session) {
    if (failure) return Promise.reject(failure);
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
        if (!p) continue;
        pending.delete(message.id);
        if (message.error) p.reject(new Error(message.error.message)); else p.resolve(message.result);
      } else if (message.method === "Fetch.requestPaused" && fulfill) {
        const {request, requestId} = message.params;
        const reply = fulfill(request.url);
        void send("Fetch.fulfillRequest", {requestId, ...reply}, message.sessionId)
          .catch(error => fail(error.message));
      }
    }
  });
  const {targetId} = await send("Target.createTarget",{url:"about:blank"});
  ({sessionId:session} = await send("Target.attachToTarget",{targetId,flatten:true}));
  if (fulfill) await send("Fetch.enable",{patterns:[{urlPattern:"*"}]});
  async function evaluate(expression) {
    const r = await send("Runtime.evaluate",{expression,awaitPromise:true,returnByValue:true});
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result.value;
  }
  return {send, evaluate};
}
