'use strict';

(() => {
  const invoke = window.__TAURI__?.core?.invoke;
  const button = $('#open-updates');
  const dialog = $('#updates-panel');
  const automatic = $('#updates-auto');
  const primary = $('#updates-primary');
  const key = 'cusage-updates-automatic';
  const idleDelay = 2 * 60_000;
  let state = null;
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
    return [...inputs].some((input) => input.value !== input.defaultValue)
      || !!document.querySelector('[data-ws-busy], [data-workspace-busy], #workspace form [type=submit]:disabled, #workspace [data-action]:disabled');
  }

  function render() {
    const t = messages();
    $('#updates-link-label').textContent = t.title;
    $('#updates-title').textContent = t.title;
    $('#updates-close').textContent = t.close;
    $('#updates-auto-label').textContent = t.auto;
    $('#updates-policy').textContent = t.policy;
    $('#updates-releases').textContent = t.release;
    if (!state) return;
    const {stage, mode, failed, detail, version} = state;
    const managed = mode !== 'self';
    const action = (stage === 'error' ? failed : actions[stage]) || '';
    const guard = action === 'install' && dirty();
    const offered = !managed && ['available','ready'].includes(stage);
    button.querySelector('.update-dot').hidden = !offered;
    button.setAttribute('aria-label', offered ? t.title + '. ' + t[stage].replace('{v}', version) : t.title);
    $('#updates-version').textContent = state.current ? t.version + ' · ' + state.current : '';
    $('#updates-intro').textContent = managed ? (t[mode] || t.manager) : t.intro;
    const command = ({chocolatey:'choco upgrade cusage --source="$PWD"', homebrew:'brew upgrade --cask cusage'})[mode];
    $('#updates-package-command').hidden = !command;
    $('#updates-package-command').textContent = command || '';
    $('#updates-preference').hidden = managed;
    automatic.checked = automaticEnabled;
    $('#updates-live').hidden = managed;
    const status = stage === 'error' ? t[failureKeys[failed]] || t.error : t[stage] || t.idle;
    $('#updates-state').textContent = status.replace('{v}', version || '');
    $('#updates-checked').textContent = state.checked ? t.checked + ' · ' + new Date(state.checked * 1000).toLocaleString(document.documentElement.lang) : '';
    const progress = $('#updates-progress');
    progress.hidden = stage !== 'downloading';
    if (!progress.hidden) {
      progress.setAttribute('aria-label', t.downloading.replace('{v}', version));
      if (state.total > 0) { progress.max = state.total; progress.value = state.bytes; }
      else progress.removeAttribute('value');
    }
    $('#updates-guard').hidden = !guard;
    $('#updates-guard').textContent = t.dirty;
    const details = $('#updates-details');
    details.hidden = !detail;
    details.querySelector('summary').textContent = t.details;
    details.querySelector('pre').textContent = detail || '';
    primary.hidden = managed || !action;
    primary.textContent = stage === 'error' ? t.retry : t[action] || '';
    primary.dataset.action = action;
    primary.disabled = guard || !!running || !invoke;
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
    } catch { /* The native process may be restarting. */ }
  }

  async function run(action) {
    if (!invoke || running || !action || action === 'install' && dirty()) return;
    running = action;
    render();
    if (action === 'check' || action === 'download' || action === 'install') {
      progressTimer = setInterval(status, 450);
    }
    try {
      accept(await invoke('updater_action', {action}));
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
  ['pointerdown','keydown','input','wheel','focusin'].forEach((event) =>
    document.addEventListener(event, markActivity, {passive:true, capture:true}));
  window.addEventListener('focus', markActivity);
  document.addEventListener('submit', () => { markActivity(); setTimeout(render, 0); });
  window.addEventListener('cusage-languagechange', render);

  button.addEventListener('click', () => {
    dialog.showModal();
    render();
    status();
  });
  primary.addEventListener('click', () => run(primary.dataset.action));
  $('#updates-releases').addEventListener('click', () => run('releases'));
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
