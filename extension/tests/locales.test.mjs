import test from "node:test";
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {runInNewContext} from "node:vm";

const base = new URL("../", import.meta.url);
const popup = await readFile(new URL("popup.js", base), "utf8");
const page = await readFile(new URL("popup.html", base), "utf8");
const keys = [...page.matchAll(/data-i18n="([^"]+)"/g)].map(match => match[1]);
const codes = ["en", "es", "pt", "it", "de", "uk", "fr"];
const catalog = Object.fromEntries(await Promise.all(codes.map(async code => [
  code, JSON.parse(await readFile(new URL(`_locales/${code}/messages.json`, base), "utf8"))
])));

test("popup applies the GUI language and translates previously recorded sync results", async () => {
  const canonicalKeys = Object.keys(catalog.en).sort();
  for (const [preference, browser, expected] of [
    ...codes.map(code => [code, "en-US", code]),
    [undefined, "pt-BR", "pt"], [undefined, "ja-JP", "en"]
  ]) {
    const dictionary = catalog[expected], elements = new Map();
    assert.deepEqual(Object.keys(dictionary).sort(), canonicalKeys);
    const get = id => {
      if (!elements.has(id)) elements.set(id, {addEventListener(){}, textContent:""});
      return elements.get(id);
    };
    const nodes = keys.map(key => ({dataset:{i18n:key}}));
    const document = {documentElement:{}, getElementById:get, querySelectorAll:() => nodes};
    const replies = {
      state:{binding:{
        id:"work", name:"Work", email:"x@example.test", paused:false,
        status:{reports:{usage:{key:"updated", at:Date.now()}, billing:{key:"layout"}}}
      }},
      language:{language:preference}
    };
    const chrome = {
      i18n:{getUILanguage:() => browser, getMessage:key=> catalog.en[key]?.message || ""},
      runtime:{getURL:path => path, sendMessage: async ({op})=>({ok:true,result:replies[op]})}
    };
    const fetch=async path=>{
      assert.equal(path,`_locales/${expected}/messages.json`);
      return {ok:true,json: async()=>dictionary};
    };
    runInNewContext(popup, {document,chrome,fetch,Intl});
    await new Promise(resolve=>setImmediate(resolve));
    assert.equal(document.documentElement.lang,expected);
    for (const node of nodes) assert.equal(node.textContent,dictionary[node.dataset.i18n].message);
    assert.equal(get("toggle").textContent,dictionary.pause.message);
    assert.ok(get("notice").textContent.includes(dictionary.updated.message));
    assert.ok(get("notice").textContent.includes(dictionary.layout.message));
  }
});
