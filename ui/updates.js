'use strict';

(() => {
  const invoke = window.__TAURI__?.core?.invoke;
  const button = $('#open-updates');
  const menuButton = $('#open-app-menu');
  const dialog = $('#updates-panel');
  const automatic = $('#updates-auto');
  const primary = $('#updates-primary');
  const progress = $('#updates-progress');
  const live = $('#updates-live');
  const details = $('#updates-details');
  const scroller = dialog.querySelector('.cli-scroll');
  const toolbar = dialog.querySelector('.actions');
  // Keep the toolbar above voluntary error details and keep the progress track's slot stable.
  live.removeAttribute('aria-live');
  $('#updates-state').setAttribute('role', 'status');
  live.append(progress);
  toolbar.after(details);
  details.after($('#updates-guard'));
  const key = 'cusage-updates-automatic';
  const idleDelay = 2 * 60_000;
  let state = null;
  let statusError = '';
  let running = '';
  let lastInteraction = Date.now();
  let readySince = Date.now();
  let progressTimer;
  let automaticEnabled = false;
  try { automaticEnabled = localStorage.getItem(key) === '1'; } catch { /* Explicit opt-in only. */ }

  const messages = () => CusageUpdateLocales[document.documentElement.lang.split('-')[0]] || CusageUpdateLocales.uk;
  const actions = {idle: 'check', current: 'check', available: 'download', ready: 'install'};
  const failureKeys = {check:'failedCheck', download:'failedDownload', install:'failedInstall'};

  function dirty() {
    const inputs = document.querySelectorAll('#workspace form input:not([type=search]), [data-ws-directory]');
    return window.CusageLaunchers?.busy || CusageChats.busy || CusageChatSync.hasUnsavedSettings || [...inputs].some((input) => input.value !== input.defaultValue)
      || !!document.querySelector('#remove-account-dialog[open], #chat-confirm[open], #launcher-dialog[open], [data-auth-busy], [data-ws-busy], [data-workspace-busy], #workspace form [type=submit]:disabled, #workspace [data-action]:disabled');
  }

  function text(element, value) {
    if (element.textContent !== value) element.textContent = value;
  }

  function render() {
    const t = messages();
    text($('#updates-link-label'), t.title);
    text($('#updates-title'), t.title);
    text($('#updates-close'), t.close);
    text($('#updates-auto-label'), t.auto);
    text($('#updates-policy'), t.policy);
    text($('#updates-releases'), t.release);
    if (!state) {
      text($('#updates-state'), statusError && !running ? t.failedCheck : CusageI18n.t('chatWorking'));
      details.hidden = !statusError;
      text(details.querySelector('summary'), t.details);
      text(details.querySelector('pre'), statusError);
      primary.hidden = !statusError;
      primary.dataset.action = 'status';
      primary.setAttribute('aria-disabled',String(!!running));
      text(primary,t.retry);
      return;
    }
    const {stage, mode, failed, detail, version} = state;
    const managed = mode !== 'self';
    const busyAction = ({checking:'check', downloading:'download', installing:'install'})[stage];
    const action = (stage === 'error' ? failed : busyAction || actions[stage]) || '';
    dialog.dataset.mode = mode;
    const guard = action === 'install' && dirty();
    const offered = !managed && ['available','ready'].includes(stage);
    button.querySelector('.update-dot').hidden = !offered;
    menuButton.querySelector('.update-dot').hidden = !offered;
    const notice = offered ? '. ' + t[stage].replace('{v}', version) : '';
    button.setAttribute('aria-label', t.title + notice);
    menuButton.title = CusageI18n.t('appMenu') + notice;
    menuButton.setAttribute('aria-label', CusageI18n.t('menuLabel') + notice);
    text($('#updates-version'), state.current ? t.version + ' · ' + state.current : '');
    text($('#updates-intro'), managed ? (t[mode] || t.manager) : t.intro);
    const command = ({chocolatey:'choco upgrade cusage --source="$PWD"', homebrew:'brew upgrade --cask cusage'})[mode];
    $('#updates-package-command').hidden = !command;
    text($('#updates-package-command'), command || '');
    $('#updates-preference').hidden = managed;
    automatic.checked = automaticEnabled;
    $('#updates-live').hidden = managed;
    const status = stage === 'error' ? t[failureKeys[failed]] || t.error : t[stage] || t.idle;
    text($('#updates-state'), status.replace('{v}', version || ''));
    text($('#updates-checked'), state.checked ? t.checked + ' · ' + new Date(state.checked * 1000).toLocaleString(document.documentElement.lang) : '');
    progress.hidden = stage !== 'downloading';
    if (!progress.hidden) {
      progress.setAttribute('aria-label', t.downloading.replace('{v}', version));
      if (state.total > 0) { progress.max = state.total; progress.value = state.bytes; }
      else progress.removeAttribute('value');
    }
    $('#updates-guard').hidden = !guard;
    text($('#updates-guard'), t.dirty);
    details.hidden = !detail;
    text(details.querySelector('summary'), t.details);
    text(details.querySelector('pre'), detail || '');
    primary.hidden = managed || !action;
    text(primary, stage === 'error' ? t.retry : t[action] || '');
    primary.dataset.action = action;
    // Retain keyboard focus while the clicked action is pending.
    primary.setAttribute('aria-disabled', String(guard || !!running || !!busyAction || !invoke));
  }

  function accept(next) {
    if (!next || typeof next.stage !== 'string') return;
    if (next.stage === 'ready' && state?.stage !== 'ready') readySince = Date.now();
    state = next;
    render();
  }

  async function status() {
    if (!invoke) return;
    const atRequest = running;
    try {
      const next = await invoke('updater_action', {action:'status'});
      if (running === atRequest) accept(next);
    } catch (error) {
      if (!state) {
        statusError = String(error?.message || error);
        render();
      }
    }
  }

  async function run(action) {
    if (!invoke || running || !action || action === 'install' && dirty()) return;
    running = action;
    render();
    if (action === 'check' || action === 'download' || action === 'install') {
      progressTimer = setInterval(status, 450);
    }
    try {
      if (action === 'status') await status();
      else accept(await invoke('updater_action', {action}));
    } catch (error) {
      accept({...state, stage:'error', failed:action, detail:String(error)});
    } finally {
      clearInterval(progressTimer);
      running = '';
      render();
    }
    if (action === 'check' && state?.stage === 'available' && automaticEnabled) await run('download');
  }

  function markActivity() { lastInteraction = Date.now(); }
  // Restoring keyboard focus after a data refresh is not user activity.
  ['pointerdown','keydown','input','wheel'].forEach((event) =>
    document.addEventListener(event, markActivity, {passive:true, capture:true}));
  window.addEventListener('focus', markActivity);
  document.addEventListener('submit', () => { markActivity(); setTimeout(render, 0); });
  window.addEventListener('cusage-languagechange', () => {
    const focus = document.activeElement;
    const anchor = dialog.open && scroller.scrollTop > 0 && scroller.contains(focus) && focus;
    const before = anchor && anchor.getBoundingClientRect().top;
    render();
    if (anchor) scroller.scrollTop += anchor.getBoundingClientRect().top - before;
  });

  dialog.addEventListener('close', () => document.body.classList.remove('updates-open'));
  button.addEventListener('click', () => {
    button.focus({preventScroll:true});
    dialog.showModal();
    document.body.classList.add('updates-open');
    scroller.scrollTop = 0;
    render();
    status();
  });
  primary.addEventListener('click', () => {
    if (primary.getAttribute('aria-disabled') === 'true') return;
    primary.focus({preventScroll:true});
    run(primary.dataset.action);
  });
  $('#updates-releases').addEventListener('click', async () => {
    if (!invoke) return;
    try { await invoke('updater_action', {action:'releases'}); }
    catch (error) {
      details.hidden = false;
      text(details.querySelector('pre'), String(error));
      details.open = true;
    }
  });
  automatic.addEventListener('change', () => {
    automaticEnabled = automatic.checked;
    try { localStorage.setItem(key, automaticEnabled ? '1' : '0'); } catch { /* Applies for this session. */ }
    if (automaticEnabled && state?.stage === 'available') run('download');
    render();
  });
  window.addEventListener('storage', (event) => {
    if (event.key === key) { automaticEnabled = event.newValue === '1'; render(); }
  });

  async function checkIfSupported() {
    await status();
    if (dialog.open && details.open) return;
    if (state?.mode === 'self' && !['ready','installing','downloading'].includes(state.stage)) await run('check');
  }

  render();
  if (!invoke) {
    state = {stage:'idle', mode:'portable'};
    render();
    $('#updates-releases').disabled = true;
    return;
  }
  checkIfSupported();
  setInterval(checkIfSupported, 6 * 60 * 60_000);
  setInterval(() => {
    if (!running && state?.stage === 'ready' && automaticEnabled && !document.querySelector('dialog[open]')
        && Date.now() - Math.max(lastInteraction, readySince) >= idleDelay && !dirty()) run('install');
  }, 5000);
})();
