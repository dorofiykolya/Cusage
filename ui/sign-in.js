// The native client owns the login attempt. Opening the browser alone never confirms an account.
const signIn = (() => {
  let state = 'idle';
  let target = null;
  let detail = '';
  let folder = '';
  let sequence = null;
  let connectedId = '';
  let revision = 0;
  let missingClient = false;

  function change(next) {
    state = next;
    document.body.toggleAttribute('data-auth-busy', ['starting','pending','extension','finishing'].includes(state));
  }
  function reset() {
    revision++;
    target = null;
    detail = folder = connectedId = '';
    sequence = null;
    missingClient = false;
    change('idle');
  }
  function confirmed(account) {
    return !!account && (account.authenticated || account.browser_paired || !!lastSeen(account) || !!account.windows?.length || !!account.billing || !!account.bonus);
  }
  function apply(reply) {
    switch (reply?.state) {
      case 'pending':
        target = reply.id || target;
        change('pending');
        break;
      case 'connected':
        if (!reply.id) throw new Error(t('badResponse'));
        connectedId = reply.id;
        change('finishing');
        break;
      case 'failed':
        detail = reply.error || '';
        change('failed');
        break;
      case 'idle': reset(); break;
      default: throw new Error(t('badResponse'));
    }
  }
  function action(name, label, primary = false) {
    return `<button type="button" class="btn${primary ? ' primary' : ''}" data-auth="${name}">${html(t(label))}</button>`;
  }
  function secondary(name, label) {
    return `<button type="button" class="auth-link" data-auth="${name}">${html(t(label))}</button>`;
  }
  function markup(account) {
    const failedHere = state === 'failed' && (account?.id || null) === target;
    const title = account?.name || t(accounts.length ? 'add' : 'first');
    const heading = `<h1 id="auth-title" tabindex="-1">${html(title)}</h1>`;
    let body;
    if (['pending','starting','finishing'].includes(state)) {
      body = `<p class="lead" role="status">${t('authPending')}</p><div class="actions">
        <button type="button" class="btn" data-auth="cancel" ${state === 'pending' ? '' : 'disabled'}>${t('cancel')}</button></div>`;
    } else if (state === 'extension') {
      const existing = accounts.find(record => record.id === target);
      body = `<p class="lead">${t('authExtensionIntro')}</p>
        ${existing ? `<p class="muted">${t('authExtensionRecord',{name:html(existing.name)})}</p>` : ''}
        <details id="auth-extension-help" class="auth-extension" data-keep-open><summary>${t('authInstallExtension')}</summary>
          <p class="muted">${t('browserStep2',{chrome:'<code>chrome://extensions</code>',edge:'<code>edge://extensions</code>'})}</p>
          ${folder ? `<code class="path">${html(folder)}</code>` : ''}
          ${action('folder','folder')}
          <p class="muted">${t('browserStep3')}</p>
        </details>
        <div class="actions">${action('usage','authUsage',true)}${action('cancel','cancel')}</div>
        ${missingClient ? secondary('install','authInstall') : ''}`;
    } else {
      body = `<p class="lead">${t('authIntro')}</p>
        ${failedHere ? `<p class="error" role="alert">${t('authFailed')} ${html(detail)}</p>` : ''}
        <div class="actions">${action('start', failedHere ? 'authRetry' : 'authSignIn',true)}
          ${!account && accounts.length ? button('cancel-add',t('cancel')) : ''}</div>
        ${secondary('extension','authExtension')}
        ${account ? `<div class="auth-remove">${removeAccountButton(account)}</div>` : ''}`;
    }
    return `<section class="first auth-view" aria-labelledby="auth-title">${heading}${body}${guideLink('account')}</section>`;
  }

  async function extension(attempt) {
    // Take the baseline before opening the browser. Only a subsequent explicit pairing counts.
    const previous = await dispatch('browser_pairing', target ? {id:target} : {});
    if (attempt !== revision) return;
    sequence = previous?.sequence ?? null;
    const info = await dispatch('setup_browser');
    if (attempt !== revision) return;
    folder = info?.path || '';
    await dispatch('open_usage');
    if (attempt === revision) change('extension');
  }

  async function refreshSoon() {
    if (refreshRunning) await refreshRunning;
    await refresh();
  }

  async function run(name) {
    if (name === 'usage' || name === 'folder' || name === 'install') {
      const routes = {usage:'open_usage', folder:'open_extension', install:'auth_open_install'};
      try { await dispatch(routes[name]); } catch (err) { showError(err); }
      return;
    }
    if (state === 'starting' || state === 'finishing') return;
    const active = document.activeElement;
    const attempt = ++revision;
    clearError();
    try {
      if (name === 'cancel') {
        if (state === 'pending') {
          change('starting');
          render(true);
          const reply = await dispatch('auth_cancel');
          if (attempt !== revision) return;
          if (reply?.state === 'connected') apply(reply); else reset();
        } else reset();
      } else {
        if (state === 'pending' || state === 'extension') return;
        target = page === 'add' ? null : selectedId || null;
        detail = '';
        missingClient = false;
        change('starting');
        render(true);
        if (name === 'extension') await extension(attempt);
        else {
          const reply = await dispatch('auth_start',target ? {id:target} : {});
          if (attempt !== revision) return;
          if (reply?.state === 'missing_cli') {
            missingClient = true;
            await extension(attempt);
          } else apply(reply);
        }
      }
    } catch (err) {
      if (attempt !== revision) return;
      detail = err?.message || String(err);
      change('failed');
    }
    render(true);
    if (active?.closest('[data-auth]') && document.activeElement === document.body && !$('#content').hidden) {
      $('#auth-title')?.focus({preventScroll:true});
    }
    if (state === 'finishing') await refreshSoon();
  }

  async function observe(records, initial) {
    const atRequest = revision;
    const wasFinishing = state === 'finishing';
    if (state !== 'starting' && target && !records.some(a => a.id === target)) {
      // Another window or the CLI removed the record while the user was signing in.
      if (state === 'pending') await dispatch('auth_cancel');
      if (atRequest === revision) reset();
      return;
    }
    if (initial || state === 'pending') {
      const reply = await dispatch('auth_status');
      if (atRequest !== revision) return;
      // Completed results are sticky on the host. A reload only restores an active attempt.
      if (initial && reply?.state === 'pending') {
        if (reply.id && !records.some(a => a.id === reply.id)) {
          await dispatch('auth_cancel');
          return;
        }
        target = reply.id || null;
        apply(reply);
        if (target) remember(target);
        page = target ? 'overview' : 'add';
      } else if (!initial && state === 'pending') apply(reply);
    }
    if (state === 'extension') {
      const receipt = await dispatch('browser_pairing', target ? {id:target} : {});
      if (atRequest !== revision) return;
      if (receipt?.id && receipt.sequence > (sequence ?? 0) && (!target || target === receipt.id)) {
        connectedId = receipt.id;
        change('finishing');
      }
    }
    if (state === 'finishing' && records.some(a => a.id === connectedId && confirmed(a))) {
      const id = connectedId;
      reset();
      return id;
    }
    if (wasFinishing && !records.some(a => a.id === connectedId)) reset();
  }

  document.addEventListener('click', event => {
    const control = event.target.closest?.('[data-auth]');
    if (control && !control.disabled) void run(control.dataset.auth);
  });
  return {
    confirmed, markup, observe,
    get activeTarget() {
      return ['starting','pending','extension','finishing'].includes(state) ? target : undefined;
    },
    get signature() { return JSON.stringify([state,target,detail,folder,missingClient]); },
  };
})();
