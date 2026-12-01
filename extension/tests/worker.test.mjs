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
  let count=0, nextEmail="alex@example.test", alarm;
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
        if (msg.op === "bind") return {ok:true,result:msg.id ? {id:msg.id,name:"Work"} : {id:"new-user",name:msg.email}};
        return {ok:true,result:msg.op==="list" ? {accounts:[{id:"work",name:"Work"}]} : {}};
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
  assert.equal((await request("identify")).result.email,nextEmail);
  const auto = await request("connect",{email:nextEmail,billing:false});
  assert.equal(auto.result.binding.id,"new-user");
  assert.equal(auto.result.binding.name,nextEmail);
});
