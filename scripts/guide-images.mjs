// Regenerate offline guide screenshots with: node scripts/guide-images.mjs [figure-name]
// The Chromium fixture starts with an empty browser profile and all account data is synthetic.
import {mkdir, writeFile} from 'node:fs/promises';
import {openPage} from '../tests/chromium.mjs';

const titles = {
  en: 'Release notes', uk: 'Нотатки до випуску', de: 'Versionshinweise',
  es: 'Notas de la versión', pt: 'Notas da versão', it: 'Note di rilascio', fr: 'Notes de version'
};

function installFixture(titles) {
  const lang = new URL(location.href).searchParams.get('lang');
  const time = Math.floor(Date.UTC(2026, 0, 8, 11) / 1000);
  Date.now = () => time * 1000;
  localStorage.setItem('cusage-theme', 'dark');
  localStorage.setItem('cusage-language', lang);
  const directory = '/Projects/Atlas';
  const windowInfo = (key, used_percent, seconds) => ({
    key, used_percent, reset_at:time + seconds, observed_at:time, source:'code'
  });
  const profiles = ['Work', 'Personal'].map(name => ({
    id:name.toLowerCase(), name, verified_email:name.toLowerCase() + '@example.test',
    code_paired:true, authenticated:true, sources:{code:time}, workspace_dir:directory,
    windows:[windowInfo('five_hour', 24, 5400), windowInfo('seven_day', 68, 172800)]
  }));
  const launchers = [{name:'Personal', running:false, is_default:true, broken:false}];
  const sync = {accounts:[],automatic:false,include_device:false,finder:{available:true,enabled:false,email:null},pending_restarts:[],interval_seconds:300,
    background:'off',last_run:null,items:[],errors:[]};
  window.__TAURI__ = {core:{invoke:async (cmd, {action, params} = {}) => {
    if (cmd !== 'dispatch') return {mode:'portable', stage:'idle'};
    switch (action) {
      case 'get_language': return lang;
      case 'auth_status': return {state:'idle'};
      case 'list': return profiles;
      case 'desktop_launchers_available': return true;
      case 'desktop_launchers_list': return launchers;
      case 'desktop_launchers_action': {
        if (params.operation === 'add') {
          launchers.unshift({name:params.name, running:false, is_default:params.default, broken:false});
        }
        if (params.operation === 'open') launchers.find(row => row.name === params.name).running = true;
        return {ok:true, output:''};
      }
      case 'code_chat_list': return [];
      case 'code_chat_sync_status': return sync;
      case 'code_chat_sync_catalog': return {chats:[
        {id:'atlas-notes',title:titles[lang],sources:['work','@finder'],modified_at:time,unavailable:null},
        {id:'atlas-readme',title:'Atlas README',sources:['@device'],modified_at:time-60,unavailable:null}
      ],errors:[]};
      case 'code_chat_catalog_preview': {
        const items = [
          {id:'atlas-notes',title:titles[lang],source:'work',target:'personal',state:'copied'},
          {id:'atlas-readme',title:'Atlas README',source:'@device',target:'personal',state:'updated'}
        ];
        return {receipt:'example',items:items.filter(row => params.ids.includes(row.id) && params.targets.includes(row.target)),errors:[]};
      }
      case 'code_chat_sync_history': return {runs:sync.last_run ? [
        {id:2,started_at:time,finished_at:time,automatic:false,event_count:2,counts:{copied:1,deleted:1}},
        {id:1,started_at:time-300,finished_at:time-300,automatic:true,event_count:0,counts:{}}
      ] : [],next_before:null};
      case 'code_chat_sync_events': return {events:params.run_id === 2 ? [
        {seq:2,at:time,id:'atlas-notes',title:titles[lang],source:'work',target:'personal',state:'copied',detail:null},
        {seq:1,at:time,id:'atlas-readme',title:'Atlas README',source:'work',target:'work',state:'deleted',detail:null}
      ] : [],next_before:null};
      case 'workspace_open_default': return {
        target:'desktop',mode:'restart_required',pending_count:1,receipt:'example'
      };
      case 'code_chat_sync_configure':
        if (params.include_finder !== undefined) {
          Object.assign(sync.finder,{enabled:params.include_finder,email:params.include_finder ? 'home@example.test' : null});
        }
        return Object.assign(sync,params,{background:params.automatic ? 'installed' : 'off'});
      case 'code_chat_sync_run':
        sync.last_run = time;
        sync.items = ['personal','work'].map(target => ({id:'atlas-notes',title:titles[lang],
          source:'work',target,state:target === 'work' ? 'current' : 'copied',at:time}));
        return sync;
      case 'code_chat_desktop_discover': return {
        launchers:['Work'], can_continue:true,
        items:[{id:'atlas-notes', title:titles[lang], project:directory, source:'launcher', launcher:'Work'}]
      };
      case 'code_chat_desktop_continue': return {
        opened:true, mode:'verify', email:profiles.find(row => row.id === params.target).verified_email, receipt:'example'
      };
      case 'usage_refresh': return profiles.find(row => row.id === params.id);
    }
  }}};
}

const cleanup = [];
const browser = await openPage({after:callback => cleanup.push(callback), diagnostic:console.log});
const {evaluate, send} = browser;
const $ = selector => 'document.querySelector(' + JSON.stringify(selector) + ')';
const click = selector => evaluate($(selector) + '.click()');
async function until(expression) {
  for (let i = 0; i < 120; i++) {
    if (await evaluate(expression)) return;
    await new Promise(resolve => setTimeout(resolve, 25));
  }
  throw new Error('Screenshot fixture did not reach ' + expression);
}
const select = (selector, value) => evaluate(`{
  const control = ${$(selector)}; control.value = ${JSON.stringify(value)};
  control.dispatchEvent(new Event('change', {bubbles:true}));
}`);

const shots = [];
async function capture(lang, name, column, first, last, padding = 0) {
  if (process.argv[2] && process.argv[2] !== name) return;
  const clip = await evaluate(`(() => {
    document.activeElement?.blur();
    const column = ${$(column)}.getBoundingClientRect();
    const top = Math.floor(${$(first)}.getBoundingClientRect().top) - ${padding};
    // A padded crop already includes the last fractional pixel; keep it inside the margin.
    const bottomEdge = ${$(last)}.getBoundingClientRect().bottom + ${padding};
    const bottom = ${padding} ? Math.floor(bottomEdge) : Math.ceil(bottomEdge);
    const left = Math.floor(column.left) - ${padding};
    const right = Math.ceil(column.right) + ${padding};
    if (left < 0 || top < 0 || right > innerWidth || bottom > innerHeight) throw Error('Crop outside viewport');
    return {x:left, y:top, width:right-left, height:bottom-top, scale:1};
  })()`);
  const {data} = await send('Page.captureScreenshot', {format:'png', clip});
  shots.push({lang,name,clip,data});
}

try {
  await send('Page.enable');
  await send('Emulation.setTimezoneOverride', {timezoneId:'UTC'});
  await send('Emulation.setDeviceMetricsOverride', {width:768, height:1750, deviceScaleFactor:2, mobile:false});
  await send('Page.addScriptToEvaluateOnNewDocument', {source:`(${installFixture})(${JSON.stringify(titles)})`});
  for (const lang of Object.keys(titles)) {
    const url = new URL('../ui/index.html', import.meta.url);
    url.searchParams.set('lang', lang);
    await send('Page.navigate', {url:url.href});
    await until(`document.documentElement?.lang === '${lang}' && ${$('[data-select="work"]')}`);
    await click('[data-select="work"]');
    await until(`${$('.windows .meter progress')}?.value === 76`);
    await capture(lang, 'quota', '.windows', '.windows', '.windows', 0);
    await click('#add');
    await until($('[data-auth="start"]'));
    await capture(lang, 'signin', '.auth-view', '#auth-title', '.auth-view .actions', 0);
    await click('#open-app-menu');
    await click('#open-launchers');
    await until(`document.querySelectorAll('.launcher-row').length === 1 && !CusageLaunchers.busy`);
    await click('[data-launcher-action="add"]');
    await until(`${$('#launcher-dialog')}.open && !${$('#launcher-default')}.checked &&
      !${$('.launcher-icon-options')}.open && !${$('#launcher-profile-hint')}.textContent.includes('guideLauncherNew')`);
    await evaluate(`${$('#launcher-name')}.value = 'Work'`);
    await capture(lang, 'launcher-setup', '#launcher-form', '#launcher-dialog-title', '#launcher-form .actions', 0);
    await click('#launcher-submit');
    await until(`document.querySelectorAll('.launcher-row').length === 2 && !CusageLaunchers.busy`);
    await click('[data-launcher-action="open"][data-name="Work"]');
    await until(`!!document.querySelector('.launcher-dot[data-state="on"]') && !CusageLaunchers.busy`);
    await capture(lang, 'launchers', '#launcher-list', '#launchers .launcher-tools', '#launcher-list');
    await click('[data-select="work"]');
    await click('[data-page="settings"]');
    await capture(lang, 'workspace', '.ws-directory', 'label[for="workspace-directory"]', '.ws-directory .actions', 8);
    await click('[data-page="chats"]');
    await until(`${$('#chat-desktop')} && !${$('#chat-desktop')}.disabled`);
    await click('#chat-desktop');
    await until(`${$('#chat-launcher-source')} && !${$('#chat-launcher-source')}.disabled`);
    await select('#chat-launcher-source', 'Work');
    await until(`${$('#chat-launcher-source')}.value === 'Work' && !${$('#chat-launcher-source')}.disabled`);
    await click('[data-chat-id="atlas-notes"]');
    await capture(lang, 'chats', '#chat-library', 'label[for="chat-launcher-source"]', '#chat-rows', 0);
    await select('#chat-target', 'personal');
    await click('#chat-continue');
    await until(`${$('#chat-continue')}?.hasAttribute('aria-describedby')`);
    await capture(lang, 'verify', '#chat-library', 'label[for="chat-target"]', '#chat-status', 0);
    await click('#chat-cancel');
    await click('#open-sync');
    await until($('#sync-member-work'));
    if (!await evaluate(`${$('#sync-settings')}.open`)) await click('#sync-settings summary');
    await click('#sync-select-all'); await click('#sync-finder'); await click('#sync-auto');
    await capture(lang, 'sync-setup', '#sync-configuration', '#sync-configuration', '#sync-configuration');
    await click('#sync-run');
    if (!process.argv[2] || ['sync-preview','sync-catalog'].includes(process.argv[2])) {
      await until(`${$('#sync-pick')} && !${$('#sync-pick')}.disabled`);
      await click('#sync-pick');
      await until(`${$('#sync-preview-all')} && !${$('#sync-preview-all')}.disabled`);
      if (!await evaluate(`${$('#sync-preview-all')}.checked`)) await click('#sync-preview-all');
      await click('[data-preview-target="personal"]');
      await evaluate(`${$('#sync-preview-panel')}.scrollIntoView({block:'center'})`);
      await capture(lang, 'sync-catalog', '#sync-preview-panel', '#sync-preview-panel', '#sync-preview-panel');
      await click('#sync-preview');
      await until(`${$('#sync-apply')} && !${$('#sync-apply')}.disabled`);
      await evaluate(`${$('#sync-preview-panel')}.scrollIntoView({block:'center'})`);
      await capture(lang, 'sync-preview', '#sync-preview-panel', '#sync-preview-panel', '#sync-preview-panel');
      await click('#sync-preview-close');
    }
    const run = '#sync-history-runs [data-sync-run]';
    await until($(run));
    if (await evaluate(`${$(run)}.getAttribute('aria-expanded') !== 'true'`)) await click(run);
    await until(`${$('#sync-history-runs')}.textContent.includes(${JSON.stringify(titles[lang])})`);
    await evaluate(`${$('#sync-history-runs')}.scrollIntoView({block:'center'})`);
    await capture(lang, 'sync-history', '#sync-history-view', '#sync-history-tab', '#sync-history-runs');
    await click('#sync-results-tab');
    await until('document.querySelectorAll(".sync-results li").length === 2');
    await evaluate(`${$('.sync-results')}.scrollIntoView({block:'center'})`);
    await capture(lang, 'sync-results', '#sync-results-view', '#sync-history-tab', '.sync-results');
    await click('#sync-desktop summary');
    await select('#sync-desktop-account','personal');
    await click('#sync-desktop [data-ws-action="open"]');
    await until(`${$('#desktop-restart')}.open && ${$('#desktop-restart-detail')}.textContent.includes('personal@example.test')`);
    await capture(lang, 'sync-desktop', '#desktop-restart', '#desktop-restart', '#desktop-restart');
  }
  // Give every translation the same frame for a given figure. Preserve the original pixels
  // and add a margin around the crop so buttons and labels are readable even on a narrow page.
  for (const shot of shots) {
    const translated = shots.filter(other => other.name === shot.name);
    const width = (Math.max(...translated.map(other => other.clip.width)) + 32) * 2;
    const height = (Math.max(...translated.map(other => other.clip.height)) + 32) * 2;
    const data = await evaluate(`(async () => {
      const image = new Image(); image.src = 'data:image/png;base64,' + ${JSON.stringify(shot.data)};
      await image.decode();
      const canvas = document.createElement('canvas'); canvas.width=${width}; canvas.height=${height};
      const ctx = canvas.getContext('2d');
      ctx.fillStyle = getComputedStyle(document.documentElement).getPropertyValue(${JSON.stringify(['workspace', 'launcher-setup'].includes(shot.name) ? '--surface' : '--canvas')});
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.drawImage(image, (canvas.width-image.width)/2, (canvas.height-image.height)/2);
      return canvas.toDataURL('image/webp', .95).split(',')[1];
    })()`);
    const dir = new URL('../ui/guide-images/' + shot.lang + '/', import.meta.url);
    await mkdir(dir, {recursive:true});
    await writeFile(new URL(shot.name + '.webp', dir), Buffer.from(data,'base64'));
    if (shot.lang === 'en') console.log(shot.name, width, height);
  }
} finally {
  for (const callback of cleanup) await callback();
}
