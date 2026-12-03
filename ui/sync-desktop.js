// Desktop owns its account window and its picker. Verify the visible account before staging histories.
const CusageDesktopLibrary = (() => {
  function markup(v, accounts) {
    if (document.getElementById('open-launchers').hidden || !accounts.length) return '';
    let target = accounts.find(a => a.id === v.desktop.target);
    if (!target) {
      target = accounts[0];
      v.desktop = {target:target.id,expanded:v.desktop.expanded};
    }
    const state = v.desktop;
    if (state.verify && state.verify.email !== target.verified_email) delete state.verify;
    const usable = v.status.items.some(item => item.target === target.id && ['copied','updated','current'].includes(item.state));
    const reasons = {pending:'syncPending',archived:'syncArchived',removed:'syncEventDeleted',deleted:'syncEventDeleted',missing:'syncEventMissing',conflict:'syncConflict',error:'syncError',unavailable:'syncDesktopUnavailable'};
    const skipped = state.result?.skipped || [];
    const choices = accounts.map(a => `<option value="${html(a.id)}" ${a.id === target.id ? 'selected' : ''}>${html(CusageChats.accountLabel(a,v.records))}</option>`).join('');
    return `<details id="sync-desktop" ${state.expanded ? 'open' : ''}><summary>${html(t('syncDesktopTitle'))}</summary>
      <p class="muted">${html(t('syncDesktopInfo'))}</p>
      <label for="sync-desktop-account">${html(t('chatTarget'))}</label>
      <select id="sync-desktop-account" ${v.busy ? 'disabled' : ''}>${choices}</select>
      <p class="muted" id="sync-desktop-help">${html(state.verify ? t('chatDesktopVerify',{account:state.verify.email}) : usable ? '' : t('syncDesktopNeedsCopy'))}</p>
      <div class="actions"><button type="button" class="btn" id="sync-desktop-prepare" aria-describedby="sync-desktop-help" ${v.busy || !usable ? 'disabled' : ''}>${html(t(v.busy === 'desktop' ? 'chatWorking' : state.verify ? 'syncDesktopConfirm' : 'syncDesktopPrepare'))}</button></div>
      ${state.result ? `<p role="status">${html(t('syncDesktopReady',{n:state.result.ready}))}</p>
        ${state.result.ready ? '<p class="muted">' + html(t('syncDesktopResume')) + '</p>' : ''}` : ''}
      ${skipped.length ? `<details class="sync-skipped" ${state.skipped ? 'open' : ''}><summary>${html(t('syncDesktopSkipped',{n:skipped.length}))}</summary><ul>${skipped.map(item => '<li>' + html(item.title || item.id) + ' · ' + html(t(reasons[item.reason] || 'syncDesktopUnavailable')) + '</li>').join('')}</ul></details>` : ''}
      ${state.error ? '<p class="error" role="alert">' + html(state.error) + '</p>' : ''}
    </details>`;
  }

  async function prepare(v) {
    const state = v.desktop;
    const params = {id:state.target};
    if (state.verify) params.receipt = state.verify.receipt;
    delete state.result; delete state.verify; delete state.error;
    try {
      const result = await dispatch('code_chat_sync_desktop_library',params);
      if (result?.mode === 'verify' && result.email && result.receipt) state.verify = result;
      else if (result?.mode === 'prepared' && Number.isInteger(result.ready) && Array.isArray(result.skipped)) state.result = result;
      else throw new Error(t('badResponse'));
    } catch (err) { state.error = t('failed',{error:err?.message || String(err)}); }
  }
  return {markup,prepare};
})();
