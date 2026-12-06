'use strict';

const $ = (selector) => document.querySelector(selector);
const { t } = window.CusageI18n;
const lang = () => window.CusageI18n.language;
const dateFormats = new Map();
const unitFormats = new Map();
function dateFormat() {
  if (!dateFormats.has(lang())) dateFormats.set(lang(), new Intl.DateTimeFormat(lang(), {day:'numeric', month:'short', hour:'2-digit', minute:'2-digit', year:'numeric'}));
  return dateFormats.get(lang());
}
function unit(value, name, display = 'short') {
  const language = lang();
  const key = `${language}/${name}/${display}`;
  if (!unitFormats.has(key)) unitFormats.set(key, new Intl.NumberFormat(language, {style:'unit', unit:name, unitDisplay:display}));
  return unitFormats.get(key).format(value);
}
function percent(value) {
  return new Intl.NumberFormat(lang(), {style:'percent', maximumFractionDigits:1}).format(value / 100);
}
const now = () => Math.floor(Date.now() / 1000);
const validTime = (value) => Number.isFinite(value) && value > 0 && value <= 8_640_000_000_000;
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
let panelKey = '';
let accountScroll = 0;
let nativeError = false;
const codeResults = new Map();
const usageChecks = new Map();
const usageInterval = 15 * 60;
let browserResult = '';
let browserSetupId = '';
const removalDialog = $('#remove-account-dialog');
let removing = false;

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

function usable(w, current = now()) {
  return Number.isFinite(w?.used_percent) && !(validTime(w.reset_at) && w.reset_at <= current);
}

function remaining(w) {
  return percent(Math.max(0, Math.min(100, 100 - w.used_percent)));
}

function quotaLevel(left) {
  return left <= 15 ? 'low' : left <= 45 ? 'medium' : 'high';
}

function quotaReading(window, current = now()) {
  if (usable(window, current)) {
    const left = Math.max(0, Math.min(100, 100 - window.used_percent));
    return {left, status:percent(left)};
  }
  const expired = validTime(window?.reset_at) && window.reset_at <= current;
  return {left:null, status:t(expired ? 'ended' : 'waiting')};
}

function resetDescription(limit, current = now()) {
  if (validTime(limit?.reset_at)) {
    return limit.reset_at > current ? t('resetIn',{time:relative(limit.reset_at - current)}) : t('nextData');
  }
  return limit?.reset_text ? t('atCheck',{value:limit.reset_text}) : t('unknownReset');
}

function sidebarName(name) {
  const address = /^([^@\s]+)(@[^@\s]+)$/.exec(name);
  const text = address
    ? `<span class="account-local">${html(address[1])}</span><span class="account-domain">${html(address[2])}</span>`
    : html(name);
  return `<strong class="account-name" title="${html(name)}" dir="auto">${text}</strong>`;
}

function sidebarAccount(account, selected) {
  const windows = account.windows || [];
  const width = lang() === 'uk' ? 'short' : 'narrow';
  const periods = [
    { key: 'five_hour', short: unit(5, 'hour', width), title: t('five') },
    { key: 'seven_day', short: unit(7, 'day', width), title: t('week') },
  ].map(period => {
    const window = windows.find(w => w.key === period.key);
    return { ...period, ...quotaReading(window) };
  });
  const readings = periods.map(({short, left, status}) => {
    const level = left === null ? 'unknown' : quotaLevel(left);
    const fill = left > 0 ? `<i style="width:${left}%"></i>` : '';
    return `<span class="quota-reading" data-level="${level}"><span>${html(short)}</span><b>${left === null ? '—' : html(status)}</b><span class="quota-track" aria-hidden="true">${fill}</span></span>`;
  }).join('');
  const text = t('sidebarRemaining', {values: periods.map(p => `${p.title} ${p.status}`).join(', ')});
  const description = html(`${account.name}. ${text}`);
  const id = html(account.id);
  return `<li class="account-row" id="account-row-${id}" data-ws-section="${id}">
    <button type="button" class="account" data-select="${id}" aria-label="${description}" title="${description}" ${selected ? 'aria-current="page"' : ''}>
      ${sidebarName(account.name)}<span class="quota-readings" aria-hidden="true">${readings}</span>
    </button>
    ${CusageWorkspaces.sidebarButton(account)}
  </li>`;
}

function renderAccounts() {
  CusageBulkUsage.render();
  const list = $('#accounts');
  const term = $('#search').value.trim().toLocaleLowerCase(lang());
  const rows = accounts.filter(a => a.name.toLocaleLowerCase(lang()).includes(term));
  const count = $('#account-count');
  const total = accounts.length.toLocaleString(lang());
  const visibleCount = term ? `${rows.length.toLocaleString(lang())} / ${total}` : total;
  if (loaded && count.textContent !== visibleCount) count.textContent = visibleCount;
  const showSelection = !$('#content').hidden && page !== 'add';
  const markup = rows.length
    ? `<ul class="account-group" role="list">${rows.map(account => sidebarAccount(account, showSelection && account.id === selectedId)).join('')}</ul>`
    : `<p class="rail-note">${term ? t('noMatch') : t('emptyList')}</p>`;
  if (list._markup === markup) return;
  const focused = document.activeElement;
  const focusedRow = focused?.closest('.account-row');
  const position = list.scrollTop;
  list.innerHTML = markup;
  list._markup = markup;
  if (focusedRow) {
    const control = focused.hasAttribute('data-select') ? '[data-select]' : '.account-launch';
    document.getElementById(focusedRow.id)?.querySelector(control)?.focus({preventScroll:true});
  }
  list.scrollTop = position;
}

function button(action, label, primary = false) {
  return `<button class="btn${primary ? ' primary' : ''}" type="button" data-action="${action}">${label}</button>`;
}

function guideLink(topic) {
  const title = t('guide' + topic[0].toUpperCase() + topic.slice(1) + 'Title');
  const article = `<button type="button" class="guide-link" data-open-guide="${topic}" aria-controls="user-guide" aria-label="${html(t('guideOpen') + ' · ' + title)}">${html(t('guideOpen'))}</button>`;
  const lesson = {account:'connect', sync:'continue'}[topic];
  if (!lesson) return article;
  return `<div class="guide-links">${article}<button type="button" class="lesson-link" data-lesson="${lesson}" aria-haspopup="dialog" aria-controls="lesson-dialog">${html(t(CusageLearning.titleKey(lesson)))}</button></div>`;
}

function removeAccountButton(a) {
  return `<button class="btn remove-account" type="button" data-action="request-remove" data-account-id="${html(a.id)}" aria-haspopup="dialog" aria-controls="remove-account-dialog">${t('removeAccount')}</button>`;
}

function form(kind, value, label, buttonLabel) {
  return `<form class="form" data-form="${kind}"><label for="account-name">${label}</label><div class="field-row"><input name="name" id="account-name" type="text" required maxlength="80" placeholder="${html(t('placeholder'))}" value="${html(value)}" autocomplete="off"><button class="btn primary" type="submit">${buttonLabel}</button></div></form>`;
}

function accountHeader(a) {
  const seen = lastSeen(a);
  return `<header class="account-header">
    <h1 tabindex="-1">${html(a.name)}</h1>
    <p id="last-seen" class="last-seen" title="${seen ? html(stamp(seen)) : ''}">${seen ? t('lastData',{time:age(seen)}) : t(signIn.confirmed(a) ? 'authConnected' : 'noData')}</p>
    <nav class="tabbar" aria-label="${t('tabs')}">
      <button type="button" data-page="overview" aria-pressed="${page === 'overview'}">${t('overview')}</button>
      <button type="button" data-page="chats" aria-pressed="${page === 'chats'}">${t('chats')}</button>
      <button type="button" data-page="settings" aria-pressed="${page === 'settings'}">${t('settings')}</button>
    </nav>
  </header>`;
}

function limitTitle(w) {
  return ({ five_hour: t('five'), seven_day: t('week') }[w.key]) || (/^seven_day_(fable|opus|sonnet|haiku)$/.test(w.key) ? t('modelWeek',{model:w.key.slice(10,11).toUpperCase()+w.key.slice(11)}) : (w.label || w.key));
}

function meter(w) {
  const title = limitTitle(w);
  const current = usable(w);
  const expired = validTime(w.reset_at) && w.reset_at <= now();
  const left = current ? Math.max(0, Math.min(100, 100 - w.used_percent)) : 0;
  const checked = validTime(w.observed_at) ? `<p class="timestamp">${html(t('checked',{time:age(w.observed_at)}))}</p>` : '';
  const counter = current ? `<p class="percent">${remaining(w)}<small>${t('left')}</small></p><progress data-level="${quotaLevel(left)}" max="100" value="${left}" aria-label="${html(t('meterLabel',{title}))}">${remaining(w)}</progress>` : `<p class="empty-meter">${expired ? t('ended') : t('waiting')}</p>`;
  const reset = resetDescription(w);
  const alert = current && ['warning','critical'].includes(w.severity)
    ? `<p class="limit-alert">${html(t('severity'))} · ${html(severityLabel(w.severity))}</p>` : '';
  const resetStamp = validTime(w.reset_at) ? `<p class="timestamp">${html(stamp(w.reset_at))}</p>` : '';
  return `<article class="meter ${w.key.startsWith('seven_day') ? 'weekly' : ''} ${current && left <= 10 ? 'low' : ''}">
    <div class="meter-reading">
      <div class="meter-head"><h3>${html(title)}</h3><span class="source">${html(sourceLabel(w.source))}</span></div>
      ${counter}<p class="meter-foot">${html(reset)}</p>
      ${resetStamp || checked ? `<div class="meter-times">${resetStamp}${checked}</div>` : ''}${alert}
    </div>${windowDetails(w)}</article>`;
}

function observed(x) {
  return validTime(x?.observed_at) ? `<p class="timestamp">${html(sourceLabel(x.source))}, ${html(stamp(x.observed_at))}</p>` : '';
}

function readUsage(id) {
  const existing = usageChecks.get(id);
  if (existing?.pending) return existing.task;
  const check = {started:now(), pending:true};
  usageChecks.set(id, check);
  check.task = refreshAccountUsage(id, check);
  return check.task;
}

async function refreshAccountUsage(id, check) {
  try {
    const account = await dispatch('usage_refresh', {id});
    if (account?.id !== id || !Array.isArray(account.windows)) throw new Error(t('badResponse'));
  } catch (err) {
    check.error = err?.message || String(err);
  }
  // A successful identity check can update the profile even if the quota request fails.
  if (refreshRunning) await refreshRunning;
  await refresh();
  check.pending = false;
  if (getAccount()?.id === id && page === 'overview') render();
  return !check.error;
}

function checkUsageIfDue(a) {
  if (document.hidden || !a.code_paired || CusageBulkUsage.pending(a.id)) return;
  const check = usageChecks.get(a.id);
  const since = now() - usageInterval;
  if (check?.pending || check?.started > since) return;
  if (validTime(a.details?.observed_at) && (a.windows || []).some(w => usable(w) && w.observed_at > since)) return;
  void readUsage(a.id);
}

function usageButton(check, primary = false) {
  const busy = !!check?.pending || CusageBulkUsage.pending(selectedId);
  return `<button type="button" class="btn${primary ? ' primary' : ''}" data-action="read-usage" aria-busy="${busy}" aria-disabled="${busy}">${t(busy ? 'checkingUsage' : 'refreshUsage')}</button>`;
}

function browserSteps(a) {
  return `<li>${t('browserStep2',{chrome:'<code>chrome://extensions</code>',edge:'<code>edge://extensions</code>'})}</li>
    <li>${t('browserStep3')}</li><li>${t('browserStep4',{name:html(a.name)})}</li>`;
}

function firstUsage(a, check) {
  const settingUp = browserSetupId === a.id && !a.browser_paired;
  const title = settingUp ? 'authInstallExtension' : check?.error ? 'usageFailed'
    : check && !check.pending ? 'usageEmpty' : 'awaitLimits';
  const explanation = check?.pending ? 'readingProfile' : a.browser_paired ? 'authBrowserQuota'
    : a.code_paired ? 'browserAlternative' : 'authQuota';
  return `<div class="soft-box">
    <h3 id="first-usage-title" tabindex="-1">${t(title)}</h3>
    ${settingUp ? `<p class="muted">${t('browserIntro')}</p><ol class="steps">${browserSteps(a)}</ol><code class="path source-path">${html(browserResult)}</code>
      <div class="actions">${button('open_extension', t('folder'), true)}${button('open_usage', t('usagePage'))}${button('close-browser-setup', t('backToLimits'))}</div>` :
      `<p class="muted">${t(explanation)}</p>
      ${check?.error ? `<p class="muted usage-error" role="status">${html(check.error)}</p>` : ''}
      <div class="actions" data-ws-section="${html(a.id)}">
        ${a.code_paired ? usageButton(check, true) : ''}
        ${a.browser_paired ? button('open_usage', t('usagePage'), !a.code_paired) : button('connect-browser', t('connectBrowser'), !a.code_paired)}
        ${!a.code_paired && !a.browser_paired ? CusageWorkspaces.openCodeButton() : ''}
      </div>`}
  </div>`;
}

function overview(a) {
  const windows = visibleWindows(a);
  const check = usageChecks.get(a.id);
  const bonus = a.bonus;
  const expired = bonus && validTime(bonus.expires_at) && bonus.expires_at <= now();
  let bonusText = t('bonusUnknown');
  if (bonus?.available === true) bonusText = expired ? t('expired') : t('available');
  if (bonus?.available === false) bonusText = t('unavailable');
  const hasSource = Boolean(lastSeen(a) || a.billing);
  const billing = a.billing;
  let billingRows = '';
  if (billing) {
    const duplicatePlan = billing.plan && profilePlan(a.details?.subscription_type).toLocaleLowerCase() === billing.plan.trim().toLocaleLowerCase();
    const lines = [
      [t('plan'), duplicatePlan ? '' : billing.plan],
      [t('price'), billing.price],
      [t('payment'), validTime(billing.renewal_at) ? stamp(billing.renewal_at) : billing.renewal_text],
    ].filter(([, value]) => value);
    billingRows = lines.map(([label, value], i) => `<div class="detail-row"><h3>${label}</h3><div><p class="value">${html(value)}</p>${i === lines.length - 1 ? observed(billing) : ''}</div></div>`).join('');
    if (!billingRows && !duplicatePlan && billing.detail) {
      billingRows = `<div class="detail-row"><h3>${t('billing')}</h3><div><p class="value">${html(billing.detail)}</p>${observed(billing)}</div></div>`;
    }
  }
  return `<section class="section account-limits">
    <div class="profile-heading"><h2 class="section-title">${t('limits')}</h2>${windows.length && a.code_paired ? usageButton(check) : ''}</div>
    ${windows.length ? `<div class="windows">${windows.map(meter).join('')}</div>
      ${check?.error ? `<p class="muted usage-error" role="status">${t('usageFailed')}. ${html(check.error)}</p>` : ''}` : firstUsage(a, check)}
    ${guideLink('quota')}
  </section>
  ${profileInfo(a)}
  ${windows.length || hasSource || a.code_paired || a.browser_paired ? CusageWorkspaces.overview(a) : ''}
  ${billingRows || bonus ? `<section class="section">
    <h2 class="section-title">${t('resets')}</h2>
    <div class="detail-list">
      ${bonus ? `<div class="detail-row"><h3>${t('bonus')}</h3><div>
        <p class="value ${bonus?.available && !expired ? 'strong' : ''}">${html(bonusText)}</p>
        ${bonus?.detail ? `<p class="muted">${html(bonus.detail)}</p>` : ''}
        ${validTime(bonus?.expires_at) ? `<p class="muted">${html(t('until',{time:stamp(bonus.expires_at)}))}</p>` : ''}
        ${observed(bonus)}
      </div></div>` : ''}
      ${billingRows}
    </div>
  </section>` : ''}`;
}

function settings(a) {
  const codeResult = codeResults.get(a.id);
  return `<div class="settings">
    <section class="section">
      <div class="profile-heading"><h2 class="section-title">${t('profile')}</h2>${removeAccountButton(a)}</div>
      ${form('rename', a.name, t('accountName'), t('save'))}
      <p class="timestamp">${t('inCli')} <code class="path">cusage show ${html(a.id)}</code></p>
    </section>
    ${CusageWorkspaces.settings(a)}
    <section class="section">
      <h2 class="section-title">${t('sources')}</h2>
      <div class="box">
        <h3 id="browser-settings" tabindex="-1">${t('browserTitle')}</h3>
        <p class="muted">${t('browserIntro')}</p>
        <ol class="steps">
          <li>${t('browserStep1')}</li>
          ${browserSteps(a)}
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
  if (!$('#dashboard').hidden) {
    $('#trail').textContent = 'Cusage';
    CusageDashboard.render(accounts);
    return;
  }
  if (!$('#app-menu').hidden) {
    $('#trail').innerHTML = `Cusage <span aria-hidden="true">/</span> ${html(t('appMenu'))}`;
    return;
  }
  if (!$('#sync-center').hidden) {
    $('#trail').innerHTML = `Cusage <span aria-hidden="true">/</span> ${html(t('syncMenu'))}`;
    CusageChatSync.mount(accounts,force);
    return;
  }
  if (!$('#user-guide').hidden) { window.CusageGuide?.updateAction(); return; }
  if (!$('#launchers').hidden) {
    CusageChats.leave();
    return;
  }
  if (!$('#cli-help').hidden) {
    CusageChats.leave();
    window.CusageCliGuide?.refresh();
    return;
  }
  const a = getAccount();
  if (page !== 'add' && !a) page = accounts.length ? 'overview' : 'add';
  const isAdd = page === 'add';
  const needsSignIn = isAdd || !signIn.confirmed(a);
  if (needsSignIn || page !== 'chats') CusageChats.leave();
  if (!needsSignIn && page === 'overview') checkUsageIfDue(a);
  $('#trail').innerHTML = `${t('accounts')} <span>/</span> ${isAdd ? t('adding') : html(a?.name)}`;
  // Polls must leave a partially edited name and the user's keyboard focus in place.
  const signature = needsSignIn ? `auth:${isAdd ? '' : a.id}:${isAdd ? '' : a.name}:${accounts.length > 0}:${signIn.signature}` : page === 'chats' ? CusageChats.signature(a, accounts) : page === 'settings' ? `settings:${a.id}:${a.name}:${a.workspace_dir || ''}` : `overview:${JSON.stringify(a)}:${Math.floor(now()/60)}:${visibleWindows(a).map(w => usable(w))}:${JSON.stringify(usageChecks.get(a.id))}:${CusageBulkUsage.pending(a.id)}:${browserSetupId === a.id}`;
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
  const key = `${page}/${isAdd ? '' : a.id}`;
  const samePanel = key === panelKey;
  const content = $('#content');
  const workspace = $('#workspace');
  const active = document.activeElement;
  const scroll = workspace.scrollTop;
  const drafts = samePanel ? [...content.querySelectorAll('input[id]')].filter(input => input.value !== input.defaultValue).map(input => ({id:input.id, value:input.value})) : [];
  let focusSelector, caret;
  if (content.contains(active)) {
    if (active.id) focusSelector = `#${CSS.escape(active.id)}`;
    else {
      const attribute = ['data-page', 'data-action', 'data-auth', 'data-ws-action', 'data-chat-id', 'data-lesson', 'data-open-guide', 'type'].find(name => active.hasAttribute(name));
      if (attribute) focusSelector = `[${attribute}="${CSS.escape(active.getAttribute(attribute))}"]`;
    }
    if (active instanceof HTMLInputElement && active.selectionStart !== null) caret = [active.selectionStart, active.selectionEnd];
  }
  panelKey = key;
  panelSignature = signature;
  const openDetails = samePanel ? [...content.querySelectorAll('details[data-keep-open][open]')].map(el => el.id) : [];
  content.innerHTML = needsSignIn ? signIn.markup(isAdd ? null : a) : accountHeader(a) +
    (page === 'chats' ? '<section id="chat-library" class="section"></section>' : page === 'settings' ? settings(a) : overview(a));
  if (page === 'chats' && !needsSignIn) CusageChats.mount(a, accounts);
  for (const id of openDetails) {
    const detail = document.getElementById(id);
    if (detail) detail.open = true;
  }
  for (const draft of drafts) {
    const input = document.getElementById(draft.id);
    if (input) input.value = draft.value;
  }
  if (focusSelector && (samePanel || active.hasAttribute('data-page'))) {
    const next = content.querySelector(focusSelector);
    next?.focus({preventScroll:true});
    if (caret && next instanceof HTMLInputElement) next.setSelectionRange(...caret);
  }
  workspace.scrollTop = samePanel ? scroll : 0;
}

function remember(id) {
  selectedId = id;
  try { localStorage.setItem('cusage-account', id); } catch { /* The account remains selected for this session. */ }
}

function setAccounts(data) {
  const oldIndex = accounts.findIndex(a => a.id === selectedId);
  accounts = data;
  for (const id of usageChecks.keys()) {
    if (!accounts.some(a => a.id === id)) usageChecks.delete(id);
  }
  if (browserSetupId && !accounts.some(a => a.id === browserSetupId && !a.browser_paired)) browserSetupId = '';
  if (oldIndex >= 0 && !getAccount()) {
    codeResults.delete(selectedId);
    remember(accounts[Math.min(oldIndex, accounts.length - 1)]?.id || '');
    $('#search').value = '';
    if (page !== 'add') page = accounts.length ? 'overview' : 'add';
  } else if (!getAccount() && accounts.length) remember(accounts[0].id);
}

function updateRemovalDialog() {
  if (!removalDialog.open) return;
  const a = accounts.find(item => item.id === removalDialog.dataset.accountId);
  if (a) $('#remove-title').textContent = t('removeTitle', {name:a.name});
  else if (!removing) removalDialog.close();
}

function requestRemoval(control) {
  const a = accounts.find(item => item.id === control.dataset.accountId);
  if (!a || removing || removalDialog.open || signIn.activeTarget === a.id) return;
  removalDialog.dataset.accountId = a.id;
  $('#remove-title').textContent = t('removeTitle', {name:a.name});
  $('#remove-error').hidden = true;
  control.focus({preventScroll:true});
  removalDialog.showModal();
  $('#remove-cancel').focus({preventScroll:true});
}

$('#remove-cancel').addEventListener('click', () => { if (!removing) removalDialog.close(); });
removalDialog.addEventListener('cancel', event => { if (removing) event.preventDefault(); });
removalDialog.addEventListener('close', () => {
  if (removalDialog.open) return;
  const trigger = $('#content [data-action="request-remove"]');
  const next = trigger?.dataset.accountId === removalDialog.dataset.accountId ? trigger : $('#content h1');
  if (!$('#content').hidden) next?.focus({preventScroll:true});
  delete removalDialog.dataset.accountId;
});
$('#remove-confirm').addEventListener('click', async () => {
  if (removing || !removalDialog.open) return;
  const id = removalDialog.dataset.accountId;
  removing = true;
  removalDialog.setAttribute('closedby', 'none');
  $('#remove-confirm').disabled = $('#remove-cancel').disabled = true;
  $('#remove-error').hidden = true;
  try {
    const result = await dispatch('remove', {id});
    if (refreshRunning) await refreshRunning;
    setAccounts(accounts.filter(a => a.id !== id));
    codeResults.delete(id);
    render();
    removalDialog.close();
    toast(t('removed'));
    await refresh();
    if (result?.cleanup_warning) {
      $('#error').textContent = result.cleanup_warning;
      $('#error').hidden = false;
    }
  } catch (err) {
    $('#remove-error').textContent = t('failed', {error:err?.message || err});
    $('#remove-error').hidden = false;
  } finally {
    removing = false;
    removalDialog.removeAttribute('closedby');
    $('#remove-confirm').disabled = $('#remove-cancel').disabled = false;
    updateRemovalDialog();
    if (removalDialog.open) $('#remove-cancel').focus({preventScroll:true});
  }
});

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
      await CusageBulkUsage.pollBrowser();
      const data = await dispatch('list');
      if (!Array.isArray(data)) throw new Error(t('badResponse'));
      const followLogin = !loaded || page === 'add' || !signIn.confirmed(getAccount());
      if (!loaded) {
        try { selectedId = localStorage.getItem('cusage-account') || ''; } catch { /* Optional UI preference. */ }
      }
      setAccounts(data);
      if (!loaded) page = accounts.length ? 'overview' : 'add';
      if (nativeError) clearError();
      nativeError = false;
      const firstLoad = !loaded;
      const connected = await signIn.observe(data, firstLoad);
      const focusAfterLogin = connected && $('#content .auth-view')?.contains(document.activeElement);
      loaded = true;
      if (connected) {
        if (followLogin) {
          remember(connected);
          $('#search').value = '';
          page = 'overview';
        }
        toast(t('authConnected'));
      }
      if (firstLoad && accounts.length && !connected && signIn.activeTarget === undefined && !document.querySelector('#workspace > section:not([hidden])')) {
        openUtility('dashboard');
        menuBase = 'dashboard';
      }
      render();
      updateRemovalDialog();
      if (firstLoad) void CusageWelcome.start();
      if (focusAfterLogin && !$('#content').hidden) $('#content h1')?.focus({preventScroll:true});
    } catch (err) {
      nativeError = true;
      showError(err);
      if (!loaded) $('#content').innerHTML = `<h1>${t('accounts')}</h1><p class="lead">${t('connecting')}</p>`;
    } finally { refreshRunning = null; }
  })();
  return refreshRunning;
}

function workspaceScroller() {
  return matchMedia('(max-width:640px)').matches ? document.scrollingElement : $('#workspace');
}

function pageStart(scroller) {
  return scroller === $('#workspace') ? 0 : scroller.scrollTop + $('#workspace').getBoundingClientRect().top;
}

const utilityScroll = new Map();
let menuBase = 'content';
let menuOrigin = 'content';
function utilityButton(panelId) {
  return document.querySelector(`:is(.rail, #app-menu) button[aria-controls="${panelId}"]`);
}
function openUtility(panelId) {
  const panel = $(`#${panelId}`);
  if (!panel.hidden) return false;
  const scroller = workspaceScroller();
  if ($('#content').hidden) closeUtility(panelId);
  else accountScroll = scroller.scrollTop;
  if (panelId !== 'user-guide' && panelId !== 'app-menu') CusageChats.leave();
  $('#content').hidden = true;
  $('#workspace').classList.add('showing-help');
  panel.hidden = false;
  utilityButton(panelId).setAttribute('aria-current', 'page');
  $('#open-app-menu').classList.toggle('has-active-tool', ['launchers','cli-help','user-guide'].includes(panelId));
  renderAccounts();
  scroller.scrollTop = utilityScroll.get(panelId) ?? pageStart(scroller);
  return true;
}

function closeUtility(next = '') {
  const panel = document.querySelector('#workspace > section:not([hidden])');
  if (!panel) return false;
  utilityScroll.set(panel.id, workspaceScroller().scrollTop);
  if (!next) CusageChatSync.leave();
  panel.hidden = true;
  utilityButton(panel.id).removeAttribute('aria-current');
  $('#open-app-menu').classList.remove('has-active-tool');
  $('#content').hidden = false;
  $('#workspace').classList.remove('showing-help');
  return true;
}

function openDashboard() {
  menuBase = 'dashboard';
  openUtility('dashboard');
  render();
  const heading = $('#dashboard-heading');
  heading.focus({preventScroll:true});
  if (workspaceScroller() !== $('#workspace')) heading.scrollIntoView({block:'start'});
}

$('#open-dashboard').addEventListener('click', openDashboard);
$('#dashboard-body').addEventListener('click', event => {
  const row = event.target.closest('[data-dashboard-account]');
  if (row && accounts.some(a => a.id === row.dataset.dashboardAccount)) {
    remember(row.dataset.dashboardAccount);
    showPage('overview');
    $('#content h1')?.focus({preventScroll:true});
  } else if (event.target.closest('[data-dashboard-add]')) {
    showPage('add', true);
  }
});

function openSyncCenter() {
  menuBase = 'sync-center';
  openUtility('sync-center');
  render(true);
  $('#sync-heading').focus({preventScroll:true});
}

$('#open-sync').addEventListener('click', openSyncCenter);

const loadMenuBarPreference = (() => {
  const setting = $('#menu-bar-setting');
  const control = $('#menu-bar-enabled');
  const feedback = setting.querySelector('.menu-bar-feedback');
  const error = $('#menu-bar-error');
  const retry = $('#menu-bar-retry');
  let enabled = null;
  let available;
  let pending;
  let retryValue;

  async function update(value) {
    if (!window.__TAURI__?.core?.invoke) return false;
    const saving = typeof value === 'boolean';
    control.setAttribute('aria-busy', 'true');
    retry.setAttribute('aria-disabled', 'true');
    try {
      const state = saving
        ? await dispatch('menu_bar_set', {enabled:value})
        : await dispatch('menu_bar_status');
      if (typeof state?.available !== 'boolean' || typeof state.enabled !== 'boolean') throw new Error();
      available = state.available;
      enabled = available ? state.enabled : null;
      setting.hidden = !available;
      control.disabled = !available;
      if (document.activeElement === retry && available) control.focus({preventScroll:true});
      feedback.hidden = true;
      retryValue = undefined;
    } catch {
      // A failed first read can only show a retry when the webview itself identifies macOS.
      if (!setting.hidden || navigator.platform.includes('Mac')) {
        if (!saving) enabled = null;
        retryValue = value;
        setting.hidden = false;
        feedback.hidden = false;
        error.dataset.i18n = saving ? 'menuBarSaveError' : 'menuBarReadError';
        error.textContent = t(error.dataset.i18n);
      }
    } finally {
      control.checked = enabled === true;
      control.indeterminate = enabled === null;
      control.disabled = enabled === null;
      control.removeAttribute('aria-busy');
      retry.removeAttribute('aria-disabled');
    }
    return available === true;
  }
  function request(value) {
    return pending ??= update(value).finally(() => { pending = undefined; });
  }
  control.addEventListener('click', event => { if (pending) event.preventDefault(); });
  control.addEventListener('change', () => request(control.checked));
  retry.addEventListener('click', () => request(retryValue));
  return () => pending ?? (available === undefined ? request() : Promise.resolve(available));
})();

function openAppMenu(focus = $('#app-menu-heading')) {
  if (openUtility('app-menu')) loadMenuBarPreference();
  render();
  focus.focus({preventScroll:true});
}
$('#open-app-menu').addEventListener('click', () => {
  if ($('#app-menu').hidden) {
    menuOrigin = document.querySelector('#workspace > section:not([hidden])')?.id || 'content';
    if (menuOrigin === 'content' || menuOrigin === 'sync-center' || menuOrigin === 'dashboard') menuBase = menuOrigin;
  }
  openAppMenu();
});
$('#app-menu-back').addEventListener('click', () => {
  const origin = menuOrigin;
  menuOrigin = menuBase;
  if (origin === 'dashboard') openDashboard();
  else if (origin === 'sync-center') openSyncCenter();
  else if (origin === 'cli-help') openCliGuide();
  else if (origin === 'launchers') {
    openUtility('launchers');
    CusageLaunchers.refreshView();
  } else if (origin === 'user-guide') {
    openUtility('user-guide');
    CusageGuide.translate();
  } else showPage(page);
  $('#open-app-menu').focus({preventScroll:true});
});
function backToAppMenu(control) {
  menuOrigin = menuBase;
  openAppMenu(control);
}
document.querySelectorAll('[data-back-to-menu]').forEach(button => {
  button.addEventListener('click', () => backToAppMenu(utilityButton(button.dataset.backToMenu)));
});
document.addEventListener('keydown', event => {
  if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing || document.querySelector('dialog[open]')) return;
  const back = document.querySelector('#workspace > section:not([hidden]) :is(#app-menu-back, #guide-back, [data-back-to-menu])');
  if (back) {
    event.preventDefault();
    back.click();
  }
});

function openCliGuide() {
  if (openUtility('cli-help')) window.CusageCliGuide.open();
}

function showPage(next, focusInput = false) {
  menuBase = 'content';
  clearError();
  const fromHelp = closeUtility();
  const scroller = workspaceScroller();
  const returning = fromHelp && next === page && panelKey === `${page}/${page === 'add' ? '' : selectedId}`;
  // A second unconnected row must never look like the owner of a pending browser login.
  const activeTarget = signIn.activeTarget;
  if (activeTarget !== undefined && (next === 'add' || !signIn.confirmed(getAccount()))) {
    if (activeTarget) remember(activeTarget);
    next = activeTarget ? 'overview' : 'add';
  }
  page = next;
  render(true);
  if (focusInput) ($('#content [data-auth="start"]') || $('#auth-title'))?.focus({preventScroll:fromHelp});
  else if (fromHelp) $('#workspace').focus({preventScroll:true});
  if (fromHelp) scroller.scrollTop = returning ? accountScroll : pageStart(scroller);
}


$('#add').addEventListener('click', () => { if (loaded) showPage('add', true); });
$('#search').addEventListener('input', renderAccounts);
$('#accounts').addEventListener('click', (event) => {
  const item = event.target.closest('[data-select]');
  if (!item) return;
  const resumeSettings = $('#content').hidden && item.dataset.select === selectedId && page === 'settings';
  const resumeChats = page === 'chats' && signIn.confirmed(accounts.find(a => a.id === item.dataset.select));
  remember(item.dataset.select);
  showPage(resumeSettings ? 'settings' : resumeChats ? 'chats' : 'overview');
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
    const id = selectedId;
    await dispatch('rename', { id, name });
    if (input.value.trim() === name) input.defaultValue = input.value;
    if (refreshRunning) await refreshRunning;
    await refresh();
    toast(t('renamed'));
  } catch (err) { showError(err); }
  finally { submit.disabled = false; }
});

$('#content').addEventListener('input', (event) => {
  if (event.target.matches('input[name="name"]')) event.target.setCustomValidity('');
});

$('#content').addEventListener('click', async (event) => {
  const control = event.target.closest('[data-action], [data-page]');
  if (!control || control.disabled || control.getAttribute('aria-disabled') === 'true') return;
  if (control.dataset.page) { showPage(control.dataset.page); return; }
  const action = control.dataset.action;
  if (action === 'request-remove') { requestRemoval(control); return; }
  if (action === 'close-browser-setup') {
    browserSetupId = '';
    render();
    $('#content [data-action="connect-browser"]')?.focus({preventScroll:true});
    return;
  }
  if (action === 'settings' || action === 'cancel-add') { showPage(action === 'settings' ? 'settings' : 'overview'); return; }
  const id = selectedId;
  if (action === 'read-usage') {
    if (getAccount()?.code_paired) {
      void readUsage(id);
      render();
    }
    return;
  }
  control.disabled = true;
  clearError();
  try {
    const result = await dispatch(action === 'connect-browser' ? 'setup_browser' : action, action === 'setup_code' ? { id } : {});
    if (action === 'connect-browser') {
      browserResult = result?.path || '';
      browserSetupId = id;
      if (selectedId === id && page === 'overview') {
        render(true);
        $('#first-usage-title')?.focus({preventScroll:true});
      }
    }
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
  clearError();
  $('#toast').hidden = true;
  if (loaded) render(true);
  updateRemovalDialog();
});
refresh();
setInterval(() => { if (!document.hidden) refresh(); }, 4000);
window.addEventListener('focus', () => { if (loaded) refresh(); });
document.addEventListener('visibilitychange', () => { if (!document.hidden) refresh(); });
