'use strict';

const $ = (selector) => document.querySelector(selector);
const { t } = window.CusageI18n;
const lang = () => window.CusageI18n.language;
const dateFormats = new Map();
function dateFormat() {
  if (!dateFormats.has(lang())) dateFormats.set(lang(), new Intl.DateTimeFormat(lang(), {day:'numeric', month:'short', hour:'2-digit', minute:'2-digit', year:'numeric'}));
  return dateFormats.get(lang());
}
function unit(value, name, display = 'short') {
  return new Intl.NumberFormat(lang(), {style:'unit', unit:name, unitDisplay:display}).format(value);
}
function percent(value) {
  return new Intl.NumberFormat(lang(), {style:'percent', maximumFractionDigits:1}).format(value / 100);
}
const now = () => Math.floor(Date.now() / 1000);
const validTime = (value) => Number.isFinite(value) && value > 0;
const stamp = (value) => validTime(value) ? dateFormat().format(new Date(value * 1000)) : t('unknownTime');
const html = (value) => String(value ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const sourceLabel = (value) => ({ code: 'Claude Code', browser: t('browser') }[value] ?? t('source'));
const getAccount = () => accounts.find((a) => a.id === selectedId);

let accounts = [];
let selectedId = '';
let page = 'overview';
let loaded = false;
let refreshRunning = null;
let toastTimer;
let panelSignature = '';
let nativeError = false;
const codeResults = new Map();
let browserResult = '';

function relative(seconds) {
  const minutes = Math.max(1, Math.ceil(seconds / 60));
  if (minutes < 60) return unit(minutes,'minute');
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return [unit(hours,'hour'), minutes % 60 ? unit(minutes % 60,'minute') : ''].filter(Boolean).join(' ');
  return [unit(Math.floor(hours/24),'day'), hours % 24 ? unit(hours % 24,'hour') : ''].filter(Boolean).join(' ');
}

function age(at) {
  if (!validTime(at)) return t('waiting');
  const elapsed = Math.max(0,now()-at);
  if (elapsed < 60) return t('justNow');
  const [size, name] = elapsed >= 86400 ? [86400,'day'] : elapsed >= 3600 ? [3600,'hour'] : [60,'minute'];
  return new Intl.RelativeTimeFormat(lang(),{numeric:'always'}).format(-Math.floor(elapsed/size),name);
}

function lastSeen(a) {
  return Math.max(0, ...[...Object.values(a.sources || {}), a.billing?.observed_at, a.bonus?.observed_at].filter(validTime));
}

function visibleWindows(a) {
  const rank = { five_hour: 0, seven_day: 1 };
  return [...(a.windows || [])].sort((x, y) => (rank[x.key] ?? 2) - (rank[y.key] ?? 2));
}

function usable(w) {
  return Number.isFinite(w?.used_percent) && !(validTime(w.reset_at) && w.reset_at <= now());
}

function remaining(w) {
  return percent(Math.max(0, Math.min(100, 100 - w.used_percent)));
}

function accountSnippet(account) {
  const windows = visibleWindows(account);
  const five = windows.find((w) => w.key === 'five_hour' && usable(w));
  const week = windows.find((w) => w.key === 'seven_day' && usable(w));
  const values = [five && `${unit(5,'hour','narrow')} ${remaining(five)}`, week && `${unit(7,'day','narrow')} ${remaining(week)}`].filter(Boolean);
  if (values.length) return t('sidebarRemaining',{values:values.join(' / ')});
  return lastSeen(account) ? t('checked',{time:age(lastSeen(account))}) : t('waiting');
}

function updateHtml(element, markup) {
  // Comparing the original template avoids replacing a focused control when only a poll ran.
  if (element._markup !== markup) {
    element.innerHTML = markup;
    element._markup = markup;
  }
}

function renderAccounts() {
  const term = $('#search').value.trim().toLocaleLowerCase(lang());
  const rows = accounts.filter((a) => a.name.toLocaleLowerCase(lang()).includes(term));
  const markup = rows.map((a) => {
    const selected = page !== 'add' && a.id === selectedId;
    const initial = [...a.name.trim()][0]?.toLocaleUpperCase(lang()) || '•';
    return `<button type="button" class="account" data-select="${html(a.id)}" title="${html(a.name)} · ${html(accountSnippet(a))}" ${selected ? 'aria-current="page"' : ''}><span aria-hidden="true" class="avatar">${html(initial)}</span><span class="account-text"><strong>${html(a.name)}</strong><small>${html(accountSnippet(a))}</small></span></button>`;
  }).join('');
  updateHtml($('#accounts'), markup || `<p class="rail-note">${term ? t('noMatch') : t('emptyList')}</p>`);
}

function button(action, label, primary = false) {
  return `<button class="btn${primary ? ' primary' : ''}" type="button" data-action="${action}">${label}</button>`;
}

function form(kind, value, label, buttonLabel) {
  return `<form class="form" data-form="${kind}"><label for="account-name">${label}</label><div class="field-row"><input name="name" id="account-name" type="text" required maxlength="80" placeholder="${html(t('placeholder'))}" value="${html(value)}" autocomplete="off"><button class="btn primary" type="submit">${buttonLabel}</button></div></form>`;
}

function addScreen() {
  return `<div class="first"><h1>${accounts.length ? t('add') : t('first')}</h1><p class="lead">${t('intro')}</p>${form('add', '', t('accountName'), t('add'))}${accounts.length ? `<div class="actions">${button('cancel-add', t('cancel'))}</div>` : ''}<aside class="onboarding"><span class="link-mark" aria-hidden="true">↻</span><div><h3>${t('desktopTitle')}</h3><p class="muted">${t('desktopIntro')}</p></div></aside></div>`;
}

function accountHeader(a) {
  const seen = lastSeen(a);
  return `<header>
    <h1>${html(a.name)}</h1>
    <p id="last-seen" class="last-seen" title="${seen ? html(stamp(seen)) : ''}">${seen ? t('lastData',{time:age(seen)}) : t('noData')}</p>
    <nav class="tabbar" aria-label="${t('tabs')}">
      <button type="button" data-page="overview" aria-pressed="${page === 'overview'}">${t('overview')}</button>
      <button type="button" data-page="settings" aria-pressed="${page === 'settings'}">${t('settings')}</button>
    </nav>
  </header>`;
}

function meter(w) {
  const title = ({ five_hour: t('five'), seven_day: t('week') }[w.key]) || (/^seven_day_(fable|opus|sonnet|haiku)$/.test(w.key) ? t('modelWeek',{model:w.key.slice(10,11).toUpperCase()+w.key.slice(11)}) : (w.label || w.key));
  const current = usable(w);
  const expired = validTime(w.reset_at) && w.reset_at <= now();
  const left = current ? Math.max(0, Math.min(100, 100 - w.used_percent)) : 0;
  const counter = current ? `<p class="percent">${remaining(w)}<small>${t('left')}</small></p><progress max="100" value="${left}" aria-label="${html(t('meterLabel',{title}))}">${remaining(w)}</progress>` : `<p class="empty-meter">${expired ? t('ended') : t('waiting')}</p>`;
  let reset = t('unknownReset');
  if (expired) reset = t('nextData');
  else if (validTime(w.reset_at)) reset = t('resetIn',{time:relative(w.reset_at - now())});
  else if (w.reset_text) reset = t('atCheck',{value:w.reset_text});
  return `<article class="meter ${w.key.startsWith('seven_day') ? 'weekly' : ''} ${current && left <= 10 ? 'low' : ''}"><div class="meter-head"><h3>${html(title)}</h3><span class="source">${html(sourceLabel(w.source))}</span></div>${counter}<p class="meter-foot">${html(reset)}</p>${validTime(w.reset_at) ? `<p class="timestamp">${html(stamp(w.reset_at))}</p>` : ''}<p class="timestamp">${html(t('checked',{time:age(w.observed_at)}))}</p></article>`;
}

function observed(x) {
  return validTime(x?.observed_at) ? `<p class="timestamp">${html(sourceLabel(x.source))}, ${html(stamp(x.observed_at))}</p>` : '';
}

function overview(a) {
  const windows = visibleWindows(a);
  const bonus = a.bonus;
  const expired = bonus && validTime(bonus.expires_at) && bonus.expires_at <= now();
  let bonusText = t('bonusUnknown');
  if (bonus?.available === true) bonusText = expired ? t('expired') : t('available');
  if (bonus?.available === false) bonusText = t('unavailable');
  const hasSource = Boolean(lastSeen(a) || a.billing);
  const blank = `<div class="soft-box">
    <h3>${hasSource ? t('awaitLimits') : t('connectSource')}</h3>
    <p class="muted">${hasSource ? t('awaitIntro') : t('connectIntro')}</p>
    <div class="actions">${button('settings', hasSource ? t('sources') : t('setupSource'), true)}</div>
  </div>`;
  const billing = a.billing;
  let billingRows = '';
  if (billing) {
    const lines = [
      [t('plan'), billing.plan],
      [t('price'), billing.price],
      [t('payment'), validTime(billing.renewal_at) ? stamp(billing.renewal_at) : billing.renewal_text],
    ].filter(([, value]) => value);
    billingRows = lines.map(([label, value], i) => `<div class="detail-row"><h3>${label}</h3><div><p class="value">${html(value)}</p>${i === lines.length - 1 ? observed(billing) : ''}</div></div>`).join('');
  }
  if (!billingRows) {
    billingRows = `<div class="detail-row"><h3>${t('billing')}</h3><div><p class="value">${html(billing?.detail || t('noBilling'))}</p>${observed(billing)}</div></div>`;
  }
  return `<section class="section">
    <h2 class="section-title">${t('limits')}</h2>
    ${windows.length ? `<div class="windows">${windows.map(meter).join('')}</div>` : blank}
  </section>
  ${CusageWorkspaces.overview(a)}
  <section class="section">
    <h2 class="section-title">${t('resets')}</h2>
    <div class="detail-list">
      <div class="detail-row"><h3>${t('bonus')}</h3><div>
        <p class="value ${bonus?.available && !expired ? 'strong' : ''}">${html(bonusText)}</p>
        ${bonus?.detail ? `<p class="muted">${html(bonus.detail)}</p>` : ''}
        ${validTime(bonus?.expires_at) ? `<p class="muted">${html(t('until',{time:stamp(bonus.expires_at)}))}</p>` : ''}
        ${observed(bonus)}
      </div></div>
      ${billingRows}
    </div>
  </section>`;
}

function settings(a) {
  const codeResult = codeResults.get(a.id);
  return `<div class="settings">
    <section class="section">
      <h2 class="section-title">${t('profile')}</h2>
      ${form('rename', a.name, t('accountName'), t('save'))}
      <p class="timestamp">${t('inCli')} <code class="path">cusage show ${html(a.id)}</code></p>
    </section>
    ${CusageWorkspaces.settings(a)}
    <section class="section">
      <h2 class="section-title">${t('sources')}</h2>
      <div class="box">
        <h3>${t('browserTitle')}</h3>
        <p class="muted">${t('browserIntro')}</p>
        <ol class="steps">
          <li>${t('browserStep1')}</li>
          <li>${t('browserStep2',{chrome:'<code>chrome://extensions</code>',edge:'<code>edge://extensions</code>'})}</li>
          <li>${t('browserStep3')}</li>
          <li>${t('browserStep4',{name:html(a.name)})}</li>
        </ol>
        <div class="actions">${button('setup_browser', t('enableBrowser'), true)}${button('open_extension', t('folder'))}</div>
        <div id="browser-result" class="result" ${browserResult ? '' : 'hidden'}>${html(browserResultText())}</div>
        <p class="timestamp" data-source-stamp="browser">${sourceStatus(a, 'browser')}</p>
      </div>
      <div class="box">
        <h3>${t('terminalTitle')}</h3>
        <p class="muted">${t('terminalIntro')}</p>
        <div class="actions">${button('setup_code', t('configureCode'))}</div>
        <div id="code-result" class="result" ${codeResult ? '' : 'hidden'}>${codeResult ? codeResultHtml(codeResult) : ''}</div>
        <p class="timestamp" data-source-stamp="code">${sourceStatus(a, 'code')}</p>
      </div>
    </section>
  </div>`;
}

function browserResultText() {
  return browserResult ? [t('browserReady'), typeof browserResult === 'string' ? browserResult : ''].filter(Boolean).join('\n') : '';
}

function sourceStatus(a, source) {
  const at = a.sources?.[source];
  return t(validTime(at) ? 'latestSource' : 'waitingSource', {source:sourceLabel(source),time:stamp(at)});
}

function codeResultHtml(result) {
  const pieces = [result.path && `${t('profile')} <code class="path">${html(result.path)}</code>`, result.command && `${t('runTerminal')}<pre>${html(result.command)}</pre>`].filter(Boolean);
  return pieces.length ? pieces.join('<br>') : t('codeReady');
}

function render(force = false) {
  renderAccounts();
  const a = getAccount();
  if (page !== 'add' && !a) page = accounts.length ? 'overview' : 'add';
  const isAdd = page === 'add';
  $('#trail').innerHTML = `${t('accounts')} <span>/</span> ${isAdd ? t('adding') : html(a?.name)}`;
  // Polls must leave a partially edited name and the user's keyboard focus in place.
  const signature = isAdd ? `add:${accounts.length > 0}` : page === 'settings' ? `settings:${a.id}:${a.name}:${a.workspace_dir || ''}` : `overview:${JSON.stringify(a)}:${Math.floor(now()/60)}:${visibleWindows(a).map(usable)}`;
  if (!force && signature === panelSignature) {
    if (a && !isAdd) {
      const time = $('#last-seen');
      const seen = lastSeen(a);
      if (time && seen) {
        time.textContent = t('lastData',{time:age(seen)});
        time.title = stamp(seen);
      }
      $('#content').querySelectorAll('[data-source-stamp]').forEach((line) => {
        line.textContent = sourceStatus(a, line.dataset.sourceStamp);
      });
    }
    return;
  }
  const previous = document.activeElement?.closest('[data-page], [data-action]');
  const focusKey = previous && (previous.dataset.page ? ['page', previous.dataset.page] : ['action', previous.dataset.action]);
  panelSignature = signature;
  $('#content').innerHTML = isAdd ? addScreen() : accountHeader(a) + (page === 'settings' ? settings(a) : overview(a));
  if (focusKey) $('#content').querySelector(`[data-${focusKey[0]}="${focusKey[1]}"]`)?.focus({ preventScroll: true });
}

function remember(id) {
  selectedId = id;
  try { localStorage.setItem('cusage-account', id); } catch { /* The account remains selected for this session. */ }
}

function clearError() {
  $('#error').hidden = true;
  $('#error').textContent = '';
}

function showError(error) {
  $('#error').textContent = t('failed',{error:error?.message || error});
  $('#error').hidden = false;
}

function toast(message) {
  clearTimeout(toastTimer);
  $('#toast').textContent = message;
  $('#toast').hidden = false;
  toastTimer = setTimeout(() => { $('#toast').hidden = true; }, 3500);
}

async function dispatch(action, params = {}) {
  const invoke = window.__TAURI__?.core?.invoke;
  if (!invoke) throw new Error(t('openApp'));
  return await invoke('dispatch', { action, params });
}

async function refresh() {
  if (refreshRunning) return refreshRunning;
  refreshRunning = (async () => {
    try {
      const data = await dispatch('list');
      if (!Array.isArray(data)) throw new Error(t('badResponse'));
      accounts = data;
      if (!loaded) {
        try { selectedId = localStorage.getItem('cusage-account') || ''; } catch { /* Optional UI preference. */ }
      }
      if (!getAccount() && accounts.length) remember(accounts[0].id);
      if (!loaded) page = accounts.length ? 'overview' : 'add';
      if (nativeError) clearError();
      nativeError = false;
      loaded = true;
      render();
    } catch (err) {
      nativeError = true;
      showError(err);
      if (!loaded) $('#content').innerHTML = `<h1>${t('accounts')}</h1><p class="lead">${t('connecting')}</p>`;
    } finally { refreshRunning = null; }
  })();
  return refreshRunning;
}

function showPage(next, focusInput = false) {
  clearError();
  page = next;
  render(true);
  if (focusInput) $('#account-name')?.focus();
}

$('#add').addEventListener('click', () => { if (loaded) showPage('add', true); });
$('#search').addEventListener('input', renderAccounts);
$('#accounts').addEventListener('click', (event) => {
  const item = event.target.closest('[data-select]');
  if (item) { remember(item.dataset.select); showPage('overview'); }
});

$('#content').addEventListener('submit', async (event) => {
  event.preventDefault();
  const form = event.target;
  const input = form.elements.name;
  const name = input.value.trim();
  if (!name) { input.setCustomValidity(t('enterName')); input.reportValidity(); return; }
  const submit = form.querySelector('[type="submit"]');
  if (submit.disabled) return;
  submit.disabled = true;
  clearError();
  try {
    if (form.dataset.form === 'add') {
      const previousIds = new Set(accounts.map((a) => a.id));
      const result = await dispatch('add', { name });
      if (refreshRunning) await refreshRunning;
      await refresh();
      const added = accounts.find((a) => a.id === result?.id) || accounts.find((a) => !previousIds.has(a.id) && a.name === name);
      if (!added) throw new Error(t('checkList'));
      remember(added.id);
      $('#search').value = '';
      showPage('settings');
      toast(t('added'));
    } else {
      const id = selectedId;
      await dispatch('rename', { id, name });
      if (refreshRunning) await refreshRunning;
      await refresh();
      toast(t('renamed'));
    }
  } catch (err) { showError(err); }
  finally { submit.disabled = false; }
});

$('#content').addEventListener('input', (event) => {
  if (event.target.matches('input[name="name"]')) event.target.setCustomValidity('');
});

$('#content').addEventListener('click', async (event) => {
  const control = event.target.closest('[data-action], [data-page]');
  if (!control || control.disabled) return;
  if (control.dataset.page) { showPage(control.dataset.page); return; }
  const action = control.dataset.action;
  if (action === 'settings' || action === 'cancel-add') { showPage(action === 'settings' ? 'settings' : 'overview'); return; }
  const id = selectedId;
  control.disabled = true;
  clearError();
  try {
    const result = await dispatch(action, action === 'setup_code' ? { id } : {});
    if (action === 'setup_browser') {
      browserResult = result?.path || true;
      if ($('#browser-result')) { $('#browser-result').textContent = browserResultText(); $('#browser-result').hidden = false; }
    } else if (action === 'setup_code') {
      codeResults.set(id, result || {});
      if (selectedId === id && $('#code-result')) { $('#code-result').innerHTML = codeResultHtml(result || {}); $('#code-result').hidden = false; }
    }
  } catch (err) { showError(err); }
  finally { control.disabled = false; }
});

window.addEventListener('cusage-languagechange', () => {
  const draft = $('#account-name')?.value;
  const directory = $('#workspace-directory')?.value;
  clearError();
  $('#toast').hidden = true;
  if (loaded) {
    render(true);
    if (draft !== undefined && $('#account-name')) $('#account-name').value = draft;
    if (directory !== undefined && $('#workspace-directory')) $('#workspace-directory').value = directory;
  }
});
refresh();
setInterval(() => { if (!document.hidden) refresh(); }, 4000);
document.addEventListener('visibilitychange', () => { if (!document.hidden) refresh(); });
