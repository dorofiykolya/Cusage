import {test} from "node:test";
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {runInNewContext} from "node:vm";
import {createHash} from "node:crypto";

function storage() {
  const data = {};
  return {
    async get(key) { return {[key]:structuredClone(data[key])}; },
    async set(values) { Object.assign(data,structuredClone(values)); },
    async remove(keys) { for (const k of [keys].flat()) delete data[k]; }
  };
}

test("a browser profile binds an email, recovers closed tabs, and pauses on an account switch", async () => {
  const ext = JSON.parse(await readFile(new URL("../manifest.json",import.meta.url),"utf8"));
  const id = [...createHash("sha256").update(Buffer.from(ext.key,"base64")).digest("hex").slice(0,32)].map(c => String.fromCharCode(97+parseInt(c,16))).join("");
  const core = await readFile(new URL("../../crates/core/src/browser.rs",import.meta.url),"utf8");
  const origin = "chrome-extension://" + id + "/";
  assert.ok(core.includes(origin));
  const tabs = new Map(), calls = [], events = {};
  const accounts = new Map([["work",{id:"work",name:"Work"}]]);
  let count=0, nextEmail="alex@example.test", alarm, removedDuringWrite=false, removalSequence=0;
  const listen = key => ({addListener: fn => {events[key]=fn;}});
  const chrome = {
    storage:{local:storage(),session:storage()},
    tabs:{
      query:async () => [...tabs.values()],get:async id => {
        if (!tabs.has(id)) throw new Error("tab closed");
        return tabs.get(id);
      },
      update:async (id,attrs) => Object.assign(tabs.get(id),attrs),reload:async () => {},
      create:async ({url}) => {
        const tab={url,id:++count,status:"complete"}; tabs.set(tab.id,tab); return tab;
      }
    },
    runtime:{
      id,getURL:path=>origin+path,onMessage:listen("message"),onInstalled:listen("installed"),onStartup:listen("startup"),
      sendNativeMessage:async (_, msg) => {
        calls.push(msg);
        if (msg.op === "language") return {ok:true,result:{language:"de"}};
        if (msg.op === "list") return {ok:true,result:{accounts:[...accounts.values()],removal_sequence:removalSequence}};
        if (msg.op === "bind") {
          if (!msg.id && msg.removal_sequence !== undefined && msg.removal_sequence !== removalSequence) {
            return {ok:true,result:{verify_again:true}};
          }
          if (!msg.id) accounts.set("new-user",{id:"new-user",name:msg.email});
          const account = accounts.get(msg.id || "new-user");
          return account ? {ok:true,result:account} : {ok:false,error:"missing"};
        }
        if (msg.op === "ingest" && removedDuringWrite) {
          accounts.delete(msg.id);
          return {ok:false,error:"missing"};
        }
        return {ok:true,result:{}};
      }
    },
    alarms:{get:async ()=>alarm,create:(_,v)=>{alarm=v;},clear:async ()=>{alarm=null;},onAlarm:listen("alarm")},
    scripting:{executeScript:async ({target,files}) => {
      if (files) return [];
      const page = tabs.get(target.tabId).url.includes("billing") ? "billing" : "usage";
      return [{result:{email:nextEmail,data:page==="billing"
        ? {windows:[],billing:{detail:"Monthly plan"}} : {windows:[{key:"five_hour",label:"Current session",used_percent:50}]}}}];
    }}
  };
  runInNewContext(await readFile(new URL("../worker.js",import.meta.url),"utf8"),{chrome,setTimeout:f=>f(),Date});
  const popup = {id,url:origin+"popup.html"};
  const request = (op,fields) => new Promise(resolve=>events.message({op,...fields},popup,resolve));
  assert.equal(events.message({op:"disconnect"},{id,url:"https://claude.ai/settings/usage",tab:{id:1}},()=>{}),false);
  assert.equal((await request("language")).result.language,"de");
  assert.equal((await request("state")).result.accounts[0].id,"work");
  await request("open",{page:"usage"});
  assert.equal((await request("identify")).result.email,nextEmail);
  assert.equal((await request("connect",{id:"work",email:"wrong@example.test"})).ok,false);
  assert.equal(calls.filter(m=>m.op==="bind").length,0);
  assert.equal((await request("connect",{id:"work",email:nextEmail,billing:true})).ok,true);
  assert.deepEqual(calls.filter(m=>m.op==="ingest").map(m=>m.email),[nextEmail,nextEmail]);
  assert.equal(alarm.periodInMinutes,5);
  tabs.clear();
  await request("refresh");
  assert.equal(tabs.size,2);
  assert.equal(calls.filter(m=>m.op==="bind").length,2);
  nextEmail="changed@example.test";
  const writesBefore = calls.filter(m=>m.op==="ingest").length;
  const switched = (await request("refresh")).result.binding;
  assert.equal(switched.paused,true);
  assert.equal(switched.status.key,"switched");
  assert.equal(alarm,null);
  assert.equal(calls.filter(m=>m.op==="ingest").length,writesBefore);
  assert.equal(calls.filter(m=>m.op==="bind").length,2);
  assert.equal((await request("refresh")).ok,false);
  assert.equal((await request("disconnect")).ok,true);
  assert.equal((await chrome.storage.local.get("binding")).binding,undefined);
  tabs.clear();
  const verified = (await request("identify")).result;
  assert.equal(verified.email,nextEmail);
  assert.equal(verified.removal_sequence,0);
  removalSequence++;
  assert.equal((await request("connect",verified)).issue.key,"verify_again");
  assert.equal((await chrome.storage.local.get("binding")).binding,undefined);
  const fresh = (await request("identify")).result;
  const auto = await request("connect",{...fresh,billing:false});
  assert.equal(auto.result.binding.id,"new-user");
  assert.equal(auto.result.binding.name,nextEmail);
  // Refresh must never issue a follow-up bind after a concurrent removal.
  const bindsBefore = calls.filter(m => m.op === "bind").length;
  removedDuringWrite = true;
  assert.equal((await request("refresh")).ok,true);
  assert.equal((await request("state")).result.removed,true);
  assert.equal(calls.filter(m => m.op === "bind").length,bindsBefore);
});

test("removal forgets an offline profile's binding and stops sync before reading Claude", async () => {
  const events = {}, messages = [];
  const listen = key => ({addListener:fn => {events[key]=fn;}});
  const local = storage(), session = storage();
  await local.set({binding:{id:"retired-id", email:"me@example.test", name:"Work", paused:false}});
  await session.set({managed_usage:1, managed_billing:2});
  let available=false, scheduled=false, tabReads=0;
  const popup = {id:"extension", url:"chrome-extension://extension/popup.html"};
  const chrome = {
    storage:{local,session},
    tabs:{get:async id => {tabReads++; return {id};}, query:async () => {tabReads++; return [];}},
    runtime:{id:popup.id,getURL:() => popup.url,onMessage:listen("message"),
      onStartup:listen("startup"),onInstalled:listen("installed"),sendNativeMessage:async (_,msg) => {
        messages.push(msg.op);
        if (!available) throw new Error("offline");
        // A replacement can even have the same display name while having a distinct id.
        return {ok:true,result:{accounts:[{id:"new-id",name:"Work"}]}};
      }},
    alarms:{get:async () => scheduled, create:() => {scheduled=true;},
      clear:async () => {scheduled=false;},onAlarm:listen("alarm")}
  };
  runInNewContext(await readFile(new URL("../worker.js",import.meta.url),"utf8"),{chrome});
  const request = op => new Promise(resolve => events.message({op},popup,resolve));
  await events.startup();
  assert.equal(scheduled,true);
  assert.equal((await request("state")).result.binding.status.key,"native_offline");
  assert.equal((await local.get("binding")).binding.id,"retired-id");
  available=true;
  events.alarm({name:"read-settings"});
  await new Promise(resolve => setImmediate(resolve));
  assert.equal((await local.get("binding")).binding,null);
  assert.equal(scheduled,false);
  const view = (await request("state")).result;
  assert.equal(view.removed,true);
  assert.equal(view.binding,undefined);
  assert.equal(view.accounts[0].id,"new-id");
  assert.equal((await session.get("managed_usage")).managed_usage,undefined);
  assert.equal((await session.get("managed_billing")).managed_billing,undefined);
  assert.equal(tabReads,0);
  assert.equal((await request("refresh")).ok,false);
  assert.ok(messages.every(op => op === "list"));
});

test("reads the first snapshot after navigation and recovers a repurposed tab on manual refresh", async () => {
  const local = storage(), session = storage(), events = {};
  const listen = event => ({addListener:fn => {events[event] = fn;}});
  const url = "https://claude.ai/settings/usage";
  const email = "work@example.test";
  await local.set({binding:{id:"work", email, paused:false}});
  const tabs = new Map([[1, {id:1, url, status:"complete"}]]); // The user's ordinary settings tab.
  const reads = [], reloads = [];
  let allocated = 1, pendingReads = 0, writes = 0;
  const popup = {id:"extension", url:"chrome-extension://extension/popup.html"};
  const chrome = {
    storage:{local,session}, alarms:{get:async () => ({periodInMinutes:5}), onAlarm:listen("alarm")},
    tabs:{
      query:async () => [...tabs.values()],
      create:async ({url:pendingUrl}) => {
        const tab = {id:++allocated, url:"about:blank", pendingUrl, status:"loading"};
        tabs.set(tab.id,tab);
        return tab;
      },
      get:async id => {
        const tab = tabs.get(id);
        if (tab.pendingUrl && ++pendingReads % 3 === 0) {
          // The sign-in return stripped the marker and added a trailing slash.
          Object.assign(tab,{url:url + "/", status:"complete"});
          delete tab.pendingUrl;
        }
        return tab;
      },
      reload:async id => { reloads.push(id); }
    },
    scripting:{executeScript:async ({target,files}) => {
      if (files) return [];
      reads.push(target.tabId);
      return [{result:{email,data:{windows:[{key:"five_hour",label:"Current session",used_percent:2}]}}}];
    }},
    runtime:{id:popup.id,getURL:() => popup.url,onMessage:listen("message"),onStartup:listen("startup"),
      onInstalled:listen("installed"),sendNativeMessage:async (_,msg) => {
        if (msg.op === "list") return {ok:true,result:{accounts:[{id:"work"}]}};
        if (msg.op === "ingest") writes++;
        return {ok:true,result:{}};
      }}
  };
  runInNewContext(await readFile(new URL("../worker.js",import.meta.url),"utf8"),{chrome,setTimeout:f=>f(),Date});
  const refresh = () => new Promise(resolve => events.message({op:"refresh"},popup,resolve));
  assert.equal((await refresh()).result.binding.status.reports.usage.key,"updated");
  assert.deepEqual(reads,[2]);
  assert.deepEqual(reloads,[]);
  assert.equal(writes,1);
  assert.equal((await refresh()).result.binding.status.reports.usage.key,"updated");
  assert.deepEqual(reloads,[2]); // Reuse our tab after its redirect.

  // Background sync leaves a repurposed tab alone, including when its URL
  // resembles the allowed host. Explicit refresh opens a new managed tab.
  tabs.get(2).url = "https://claude.ai.example.test/settings/usage";
  await events.startup();
  assert.equal((await local.get("binding")).binding.status.reports.usage.key,"wrong_page");
  assert.equal(allocated,2);
  assert.equal(writes,2);
  assert.equal((await refresh()).result.binding.status.reports.usage.key,"updated");
  assert.deepEqual(reloads,[2]);
  assert.deepEqual(reads,[2,2,3]);
  assert.equal(writes,3);
  assert.equal((await session.get("managed_usage")).managed_usage,3);
});

test("dashboard requests refresh only the active bound profile and acknowledge the exact usage ticket", async () => {
  const local = storage(), session = storage(), events = {}, alarms = new Map(), messages = [];
  const listen = key => ({addListener:fn => {events[key] = fn;}});
  const email = "lab@example.test";
  const binding = {id:"lab",email,paused:false,billing:false};
  await local.set({binding});
  const popup = {id:"ext",url:"chrome-extension://ext/popup.html"};
  const url = "https://claude.ai/settings/usage#claudeuse-monitor";
  let ticket = null, visibleEmail = email, reads = 0, reloads = 0;
  const tabs = new Map([[1,{id:1,url:"https://example.test/other",status:"complete"}]]);
  await session.set({managed_usage:1});
  const chrome = {
    storage:{local,session}, alarms:{onAlarm:listen("alarm"),get:async name => alarms.get(name),
      create:async (name, options) => alarms.set(name,options),clear:async name => alarms.delete(name)},
    runtime:{id:popup.id,getURL:()=>popup.url,onMessage:listen("message"),onStartup:listen("startup"),
      onInstalled:listen("installed"),sendNativeMessage:async (_,message) => {
        messages.push({...message});
        if (message.op === "claim_refresh") {
          assert.equal(message.id,binding.id);
          assert.equal(message.email,email);
          const request_id=ticket;
          ticket=null;
          return {ok:true,result:{request_id}};
        }
        if (message.op === "list") return {ok:true,result:{accounts:[binding]}};
        return {ok:true,result:{}};
      }},
    tabs:{get:async id=>tabs.get(id),query:async()=>[...tabs.values()],
      create:async options=>{
        assert.equal(options.url,url);
        assert.equal(options.active,false);
        const tab={id:2,url,status:"complete"};
        tabs.set(2,tab);
        return tab;
      },
      reload:async id=>{assert.equal(id,2);reloads++;}},
    scripting:{executeScript:async ({files,target})=>{
      assert.equal(target.tabId,2);
      if (files) return [];
      reads++;
      return [{result:{email:visibleEmail,data:{windows:[{key:"five_hour",label:"Session",used_percent:5}]}}}];
    }}
  };
  runInNewContext(await readFile(new URL("../worker.js",import.meta.url),"utf8"),{chrome,Date,setTimeout:fn=>fn()});
  const poll=()=>events.alarm({name:"check-refresh-request"});
  await events.installed();
  assert.equal(alarms.get("read-settings").periodInMinutes,5);
  assert.equal(alarms.get("check-refresh-request").periodInMinutes,1);
  await poll();
  assert.equal(reads,0);
  assert.equal(tabs.size,1);
  ticket="first";
  await Promise.all([poll(),poll(),events.alarm({name:"read-settings"})]);
  assert.equal(reads,1);
  assert.equal(reloads,1);
  assert.equal(tabs.get(1).url,"https://example.test/other");
  assert.deepEqual(messages.filter(m=>m.op==="ingest").map(m=>m.request_id),["first"]);
  assert.equal(messages.filter(m=>m.op==="bind").length,0);

  visibleEmail="someone-else@example.test";
  ticket="second";
  await poll();
  assert.equal((await local.get("binding")).binding.paused,true);
  assert.equal(alarms.size,0);
  const failure = messages.filter(m=>m.op==="fail_refresh");
  assert.equal(failure.length,1);
  assert.equal(failure[0].request_id,"second");
  assert.equal(messages.filter(m=>m.op==="ingest").length,1);
  const count=messages.length;
  await poll();
  await events.alarm({name:"read-settings"});
  assert.equal(messages.length,count);
  assert.equal(reads,2);
});
