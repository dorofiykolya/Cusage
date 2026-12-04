// Only the native scheduler copies chat history in the background. This view reads its report.
const CusageChatSync = (() => {
  let view = null;
  let mutations = 0;
  const pageSize = 40;
  const states = {
    copied:['syncCopied','ready'], updated:['syncUpdated','ready'], current:['syncCurrent','ready'],
    pending:['syncPending','waiting'], archived:['syncArchived','waiting'],
    deleted:['syncEventDeleted','waiting'], missing:['syncEventMissing','waiting'],
    conflict:['syncConflict','attention'], error:['syncError','attention']
  };

  function leave() {
    if (!view) return;
    clearInterval(view.poll);
    view = null;
    document.getElementById('chat-sync-panel').replaceChildren();
  }

  function validStatus(status) {
    return status && Array.isArray(status.accounts) && Array.isArray(status.items) && Array.isArray(status.errors);
  }

  function preferences(status) {
    return {accounts:[...status.accounts].sort(), automatic:status.automatic, include_device:status.include_device,
      include_finder:!!status.finder?.enabled};
  }

  function name(v, id) {
    if (!id) return '';
    if (id === '@device') return t('syncDevice');
    if (id === '@finder') return t('syncFinder');
    if (id.startsWith('@desktop:')) return t('chatDesktopProfile',{account:name(v,id.slice(9))});
    const record = v.records.find(a => a.id === id);
    return record ? CusageChats.accountLabel(record,v.records) : id;
  }

  const eligible = v => v.records.filter(a => a.code_paired && signIn.confirmed(a));
  const dirty = v => v.status && JSON.stringify(v.draft) !== JSON.stringify(preferences(v.status));
  function checkbox(id, checked, account, disabled = false) {
    const member = account ? ' data-sync-account="' + html(account) + '"' : '';
    return '<input type="checkbox" id="' + html(id) + '"' + member + (checked ? ' checked' : '') + (disabled ? ' disabled' : '') + '>';
  }

  function hasPair(v) {
    return v.draft.accounts.length + Number(v.draft.include_finder && !!v.status.finder?.available) >= 2;
  }

  function canReadPreview(v) {
    return v.status && hasPair(v) && (!v.requested || v.draft.accounts.includes(v.requested.account));
  }

  function draftGroup(v) {
    const {accounts,include_device,include_finder} = v.draft;
    const saved = preferences(v.status);
    if (include_device === saved.include_device && include_finder === saved.include_finder &&
        accounts.length === saved.accounts.length && accounts.every((id,i) => id === saved.accounts[i])) return;
    return {accounts:[...accounts],include_device,include_finder};
  }

  async function saveSettings(v) {
    const {include_finder, ...settings} = v.draft;
    if (include_finder !== !!v.status.finder?.enabled) settings.include_finder = include_finder;
    accept(v,await dispatch('code_chat_sync_configure',settings),true);
  }

  function chooseProfiles(v) {
    document.getElementById('sync-settings').open = v.expanded = true;
    v.choosingProfiles = true;
    draw(v);
    const settings = document.getElementById('sync-settings');
    const source = v.requested && !v.draft.accounts.includes(v.requested.account)
      && document.getElementById('sync-member-' + v.requested.account);
    const enough = eligible(v).length + Number(!!v.status.finder?.available) >= 2;
    const next = source && !source.disabled ? source : settings.querySelector('.sync-profiles input:not(:disabled):not(:checked)');
    (enough && next ? next : document.getElementById('add')).focus();
  }

  function openPreview(v) {
    if (v !== view || v.busy || v.preview || !v.status) return;
    if (!canReadPreview(v)) { chooseProfiles(v); return; }
    const request = v.requested;
    v.revision++;
    v.error = v.message = '';
    const preview = CusageSyncPreview.create({
      initialIds:request?.ids, group:draftGroup(v), automatic:() => v.status.automatic,
      draftAutomatic:v.draft.automatic, saveGroup:() => saveSettings(v), name:id => name(v,id),
      active:() => view === v && v.preview === preview,
      repaint:() => draw(v),
      applying:delta => { mutations += delta; },
      close:() => {
        v.preview = null; v.requested = null; draw(v);
        document.getElementById('sync-pick')?.focus(); void refresh(v);
      },
      applied:(status,selected,planned) => {
        accept(v,status);
        const expected = new Set(planned.map(routeKey));
        const unresolved = status.items.filter(row => selected.has(row.id) && (
          ['pending','conflict','error'].includes(row.state) || expected.has(routeKey(row)) && states[row.state]?.[1] !== 'ready'
        ));
        const partial = status.errors.length > 0 || unresolved.length > 0;
        v.firstResults = new Set(unresolved.map(routeKey));
        v.preview = null; v.requested = null;
        v.message = partial ? 'previewIncomplete' : 'syncFinished';
        v.tab = partial ? 'results' : 'history';
        if (partial) { v.filter = ''; v.group = 'all'; v.limit = pageSize; }
        draw(v); document.getElementById(partial ? 'sync-results-tab' : 'sync-history-tab')?.focus();
        if (!partial) void v.history.refresh(false,true);
      }
    });
    v.preview = preview;
    void preview.load(!!request);
  }

  function selectChats(account, ids) {
    if (!view || !account || !Array.isArray(ids) || !ids.length || view.busy || view.preview) return;
    view.requested = {account,ids:[...new Set(ids)]};
    view.expanded = true;
    const settings = document.getElementById('sync-settings');
    if (settings) settings.open = true;
    if (canReadPreview(view)) openPreview(view);
    else draw(view);
  }

  function settingsMarkup(v, connected) {
    const {draft, status} = v;
    const allSelected = connected.length > 0 && connected.every(a => draft.accounts.includes(a.id));
    const records = v.records.filter(a => (a.code_paired && signIn.confirmed(a)) || v.status.accounts.includes(a.id));
    const finder = status.finder;
    const saved = status.accounts.length + Number(!!finder?.enabled && !!finder.available) >= 2;
    const count = draft.accounts.length + Number(draft.include_finder);
    const canSync = hasPair(v);
    const stopPair = finder?.enabled && !draft.include_finder && count === 1;
    const autoInfo = status.automatic && status.background === 'installed' ? 'syncInstalled' :
      status.automatic ? 'syncAppOnly' : 'syncAutoInfo';
    const minutes = Math.max(1, Math.round((status.interval_seconds || 300) / 60));
    const minimum = connected.length + Number(!!finder?.available) < 2
      ? (finder?.available ? 'syncNeedFinderAccount' : 'syncNeedAccounts')
      : (finder?.available ? 'syncChooseFinder' : 'syncChoose');
    const needSource = v.requested && !draft.accounts.includes(v.requested.account);
    const previewHint = needSource ? t('previewSource',{account:name(v,v.requested.account)}) : '';
    const guiding = v.choosingProfiles && !canReadPreview(v);
    const hintId = guiding ? 'sync-profile-help' : previewHint ? 'sync-preview-hint' : !canSync ? 'sync-minimum' : '';
    return `<div id="sync-configuration">
      <details id="sync-settings" ${(v.expanded ?? !saved) ? 'open' : ''}>
        <summary id="sync-settings-heading">${html(t('syncSettings'))}</summary>
        <fieldset class="sync-profiles" aria-labelledby="sync-profiles-heading" ${v.busy ? 'disabled' : ''}>
          <div class="sync-bulk">
            <h3 id="sync-profiles-heading">${html(t('syncProfiles'))}</h3>
            <span role="status">${html(t('syncSelected',{n:count}))}</span>
            <button type="button" id="sync-select-all" ${connected.length && !v.busy ? '' : 'disabled'}>${html(t(allSelected ? 'syncClearAccounts' : 'syncSelectAccounts'))}</button>
          </div>
          ${guiding ? '<p id="sync-profile-help" role="status">' + html(previewHint || t(connected.length + Number(!!finder?.available) >= 2 ? 'previewPickProfiles' : minimum)) + '</p>' : ''}
          <div class="sync-accounts">${records.map(a => `<label>${checkbox('sync-member-' + a.id,draft.accounts.includes(a.id),a.id,!connected.includes(a) && !draft.accounts.includes(a.id))}<span>${html(CusageChats.accountLabel(a,v.records))}</span></label>`).join('')}</div>
          ${finder?.available || finder?.enabled ? `<label class="sync-finder-option">${checkbox('sync-finder',draft.include_finder)}<span>${html(t('syncFinder'))}
            ${finder.email ? '<small>' + html(finder.email) + '</small>' : ''}<small>${html(t(finder.available ? 'syncFinderInfo' : 'syncFinderMacOnly'))}</small></span></label>` : ''}
        </fieldset>
        <fieldset class="sync-preferences" ${v.busy ? 'disabled' : ''}>
          <legend>${html(t('syncPreferences'))}</legend>
          <label class="sync-option"><span>${html(t('syncIncludeDevice'))}<small>${html(t('syncExternalInfo'))}</small></span>${checkbox('sync-device',draft.include_device,null,!draft.accounts.length)}</label>
          <label class="sync-option"><span>${html(t('syncAutomatic',{n:minutes}))}<small>${html(t(autoInfo))}</small></span>${checkbox('sync-auto',draft.automatic,null,!canSync)}</label>
          ${status.background_error ? `<details id="sync-schedule-details" ${v.showError ? 'open' : ''}><summary>${html(t('syncScheduleDetails'))}</summary><p class="error">${html(status.background_error)}</p></details>` : ''}
        </fieldset>
      </details>
      <div class="actions sync-actions">
        <button type="button" class="btn primary" id="sync-pick" ${hintId ? 'aria-describedby="' + hintId + '"' : ''} ${v.busy ? 'disabled' : ''}>${html(t('syncPreview'))}</button>
        ${dirty(v) ? '<button type="button" id="' + (stopPair ? 'sync-stop' : 'sync-save') + '" class="btn"' + ((count === 1 && !stopPair) || v.busy ? ' disabled' : '') + '>' + html(t(stopPair ? 'syncStop' : 'save')) + '</button>' : ''}
        ${v.requested ? '<button type="button" class="btn" id="sync-preview-forget">' + html(t('cancel')) + '</button>' :
          `<button type="button" class="btn" id="sync-run" ${!canSync ? 'aria-describedby="' + (guiding ? 'sync-profile-help' : 'sync-minimum') + '"' : ''} ${!canSync || v.busy ? 'disabled' : ''}>${html(t(v.busy === 'run' ? 'chatWorking' : dirty(v) ? 'syncSaveRun' : 'syncAll'))}</button>`}
        ${v.requested ? '<p class="preview-request">' + html(t('previewRequested',{n:v.requested.ids.length,account:name(v,v.requested.account)})) + '</p>' : ''}
        ${previewHint && !guiding ? '<p id="sync-preview-hint" class="muted">' + html(previewHint) + '</p>' : ''}
        ${!canSync && !guiding ? '<p id="sync-minimum" class="muted">' + html(t(minimum)) + '</p>' : ''}
      </div>
    </div>`;
  }

  function draw(v) {
    const panel = document.getElementById('chat-sync-panel');
    if (v !== view || !panel) return;
    if (v.preview) { v.preview.draw(); return; }
    const focus = panel.contains(document.activeElement) ? document.activeElement : null;
    const focusId = focus?.id;
    const caret = focus?.type === 'search' ? [focus.selectionStart,focus.selectionEnd] : null;
    const session = focus?.dataset.syncSession, target = focus?.dataset.syncTarget;
    const scroll = panel.querySelector('.sync-results')?.scrollTop || 0;
    const accountScroll = panel.querySelector('.sync-accounts')?.scrollTop || 0;
    if (!v.status) {
      panel.innerHTML = v.error ? '<p class="error" role="alert">' + html(v.error) + '</p><button type="button" class="btn" id="sync-retry">' + html(t('chatRefresh')) + '</button>'
        : '<p class="muted" role="status">' + html(t('chatWorking')) + '</p>';
      return;
    }
    const status = v.status;
    const connected = eligible(v);
    const active = document.getElementById('sync-settings');
    if (active) v.expanded = active.open;
    panel.innerHTML = `
      <p class="muted sync-intro">${html(t('syncIntro'))}</p>
      ${guideLink('sync')}
      ${settingsMarkup(v,connected)}
      <p class="muted sync-feedback" role="status">${html(v.message ? t(v.message) : '')}</p>
      ${v.error ? '<p class="error" role="alert">' + html(v.error) + '</p>' : ''}
      ${CusageDesktopLibrary.pending(v)}
      ${CusageDesktopLibrary.markup(v, connected.filter(a => a.verified_email && status.accounts.includes(a.id)))}
      <div class="sync-views" role="group" aria-label="${html(t('syncTitle'))}">
        <button type="button" id="sync-history-tab" aria-pressed="${v.tab === 'history'}" aria-controls="sync-history-view">${html(t('syncHistory'))}</button>
        <button type="button" id="sync-results-tab" aria-pressed="${v.tab === 'results'}" aria-controls="sync-results-view">${html(t('syncResults'))}</button>
      </div>
      <section id="sync-history-view" class="sync-report" aria-labelledby="sync-history-tab" ${v.tab === 'history' ? '' : 'hidden'}></section>
      <section id="sync-results-view" class="sync-report" aria-labelledby="sync-results-tab" ${v.tab === 'results' ? '' : 'hidden'}>
        <p class="muted">${html(status.last_run ? t('syncLast',{time:stamp(status.last_run)}) : t('syncNever'))}</p>
        ${status.errors.map(e => '<p class="error">' + html(name(v,e.source)) + ' · ' + html(e.detail) + '</p>').join('')}
        ${status.items.length ? `<div class="sync-filters"><input type="search" id="sync-filter" autocomplete="off" placeholder="${html(t('chatFilter'))}" aria-label="${html(t('chatFilter'))}" value="${html(v.filter)}">
          <select id="sync-state" aria-label="${html(t('syncResults'))}">${[['all','syncAllResults'],['ready','syncReady'],['waiting','syncWaiting'],['attention','syncAttention']].map(([value,key]) => `<option value="${value}"${v.group === value ? ' selected' : ''}>${html(t(key))}</option>`).join('')}</select></div>` : ''}
        <ul class="sync-results"></ul><button type="button" class="btn" id="sync-more" hidden>${html(t('chatMore'))}</button>
      </section>`;
    results(v);
    v.history.render();
    const restored = focusId ? document.getElementById(focusId) : session && [...panel.querySelectorAll('[data-sync-session]')].find(b => b.dataset.syncSession === session && b.dataset.syncTarget === target);
    if (focus) restored?.focus({preventScroll:true});
    if (caret) restored?.setSelectionRange(...caret);
    panel.querySelector('.sync-results').scrollTop = scroll;
    panel.querySelector('.sync-accounts').scrollTop = accountScroll;
  }

  const routeKey = row => JSON.stringify([row.id,row.target]);

  function results(v) {
    const list = document.querySelector('#chat-sync-panel .sync-results');
    if (!list) return;
    const query = v.filter.trim().toLocaleLowerCase(lang());
    const matches = v.status.items.filter(item => {
      const group = (states[item.state] || states.error)[1];
      return (v.group === 'all' || group === v.group) && (!query ||
        [item.title, item.id, name(v,item.target)].some(value => value?.toLocaleLowerCase(lang()).includes(query)));
    });
    // Bring unfinished routes from this confirmation into view even in a large library.
    if (v.firstResults?.size) matches.sort((a,b) => Number(v.firstResults.has(routeKey(b))) - Number(v.firstResults.has(routeKey(a))));
    list.innerHTML = matches.slice(0,v.limit).map(item => {
      const [key, group] = states[item.state] || states.error;
      const title = html(item.title || item.id);
      const route = item.source === item.target ? name(v,item.target) : name(v,item.source) + ' → ' + name(v,item.target);
      const canShow = group === 'ready' && eligible(v).some(a => a.id === item.target);
      return `<li><div class="sync-row-title">${canShow ? `<button type="button" class="sync-link" data-sync-session="${html(item.id)}" data-sync-target="${html(item.target)}" title="${html(t('syncShow',{account:name(v,item.target)}))}">${title}</button>` : `<strong>${title}</strong>`}
        <span class="sync-state" data-group="${group}">${html(t(key))}</span></div>
        <small>${html(route)}${validTime(item.at) ? ' · ' + html(stamp(item.at)) : ''}</small></li>`;
    }).join('');
    if (!matches.length && v.status.last_run) list.innerHTML = '<li class="muted">' + html(t(v.status.items.length ? 'chatNoMatches' : 'syncEmpty')) + '</li>';
    document.getElementById('sync-more').hidden = matches.length <= v.limit;
  }

  function accept(v, status, force = false) {
    if (!validStatus(status)) throw new Error(t('badResponse'));
    const keepDraft = dirty(v) && !force;
    const changed = JSON.stringify(status) !== JSON.stringify(v.status);
    if (!keepDraft) v.draft = preferences(status);
    if (v.status?.last_run !== status.last_run) {
      v.firstResults = null;
      if (v.message === 'previewIncomplete') v.message = '';
    }
    v.status = status;
    return changed;
  }

  async function refresh(v) {
    if (v !== view || v.busy || v.preview || v.reading || document.hidden || !document.getElementById('chat-sync-panel')?.getClientRects().length) return;
    v.reading = true;
    const revision = v.revision;
    try {
      const status = await dispatch('code_chat_sync_status',{});
      if (v !== view || revision !== v.revision) return;
      const changed = accept(v,status);
      if (changed || v.readError) { v.readError = false; v.error = ''; draw(v); }
      if (v.requested && !dirty(v) && canReadPreview(v)) openPreview(v);
      else if (v.tab === 'history') void v.history.refresh();
    } catch (err) {
      if (v === view && revision === v.revision) {
        v.error = t('failed',{error:err?.message || String(err)}); v.readError = true; draw(v);
      }
    } finally { v.reading = false; }
  }

  async function update(v, run) {
    if (v.busy || !v.status) return;
    v.busy = run ? 'run' : 'save'; v.revision++; mutations++;
    v.error = ''; v.message = ''; draw(v);
    try {
      if (dirty(v)) await saveSettings(v);
      if (run) accept(v,await dispatch('code_chat_sync_run',{}),true);
      v.message = run ? 'syncFinished' : 'syncSaved';
    } catch (err) {
      v.error = t('failed',{error:err?.message || String(err)});
    } finally {
      mutations--; v.busy = ''; draw(v);
      if (v === view && v.requested && !v.error && canReadPreview(v)) openPreview(v);
      else if (run && v === view) void v.history.refresh(false,true);
    }
  }

  function mount(records, force = false) {
    const signature = JSON.stringify(records.map(a => [a.id,a.name,a.verified_email,!!a.code_paired,signIn.confirmed(a)]));
    if (!view) {
      const v = view = {records,signature,status:null,draft:null,expanded:null,busy:'',tab:'history',filter:'',group:'all',limit:pageSize,revision:0,desktop:{}};
      v.history = CusageSyncHistory.create(() => v === view && v.tab === 'history' && !document.getElementById('sync-center').hidden,id => name(v,id));
      v.poll = setInterval(() => { void refresh(v); }, 10000);
      draw(v); void refresh(v);
    } else {
      view.records = records;
      if (force || view.signature !== signature) { view.signature = signature; draw(view); }
    }
  }

  document.addEventListener('change', event => {
    const v = view, el = event.target;
    if (!v?.draft || v.busy || !el.closest('#chat-sync-panel')) return;
    if (v.preview) { v.preview.change(el); return; }
    if (el.id === 'sync-desktop-account') {
      v.desktop = {target:el.value, expanded:true}; draw(v); return;
    }
    if (el.id === 'sync-state') { v.group = el.value; v.limit = pageSize; results(v); return; }
    if (el.dataset.syncAccount) {
      const ids = new Set(v.draft.accounts);
      if (el.checked) ids.add(el.dataset.syncAccount); else ids.delete(el.dataset.syncAccount);
      v.draft.accounts = [...ids].sort();
      if (!ids.size) { v.draft.automatic = false; v.draft.include_device = false; }
    } else if (el.id === 'sync-auto') v.draft.automatic = el.checked;
    else if (el.id === 'sync-device') v.draft.include_device = el.checked;
    else if (el.id === 'sync-finder') v.draft.include_finder = el.checked;
    else return;
    if (v.draft.accounts.length + Number(v.draft.include_finder) < 2) v.draft.automatic = false;
    v.message = ''; draw(v);
  });
  document.addEventListener('toggle', event => {
    if (!event.target.isConnected) return;
    if (view && event.target.id === 'sync-desktop') view.desktop.expanded = event.target.open;
    if (view && event.target.id === 'sync-settings') view.expanded = event.target.open;
    if (view && event.target.id === 'sync-schedule-details') view.showError = event.target.open;
  }, true);
  document.addEventListener('input', event => {
    if (event.target.id === 'sync-preview-filter') view?.preview?.filter(event.target.value);
    if (view && event.target.id === 'sync-filter') { view.filter = event.target.value; view.limit = pageSize; results(view); }
  });
  document.addEventListener('click', event => {
    const button = event.target.closest('#chat-sync-panel button'), v = view;
    if (!button || !v || button.disabled) return;
    if (v.preview) { v.preview.click(button.id); return; }
    if (button.id === 'sync-pick') { openPreview(v); return; }
    if (button.id === 'sync-preview-forget') { v.requested = null; draw(v); document.getElementById('sync-settings-heading')?.focus(); return; }
    if (button.id === 'sync-history-tab' || button.id === 'sync-results-tab') {
      v.tab = button.id === 'sync-history-tab' ? 'history' : 'results'; draw(v);
      if (v.tab === 'history') void v.history.refresh();
    }
    if (button.closest('#sync-history-view')) v.history.click(button);
    if (button.id === 'sync-select-all' && !v.busy) {
      const connected = eligible(v);
      v.draft.accounts = connected.every(a => v.draft.accounts.includes(a.id)) ? [] : connected.map(a => a.id).sort();
      if (!v.draft.accounts.length) { v.draft.automatic = false; v.draft.include_device = false; v.draft.include_finder = false; }
      v.message = ''; draw(v);
    }
    if (button.id === 'sync-retry') void refresh(v);
    if (button.id === 'sync-stop' && !v.busy) {
      v.draft = {accounts:[],include_device:false,include_finder:false,automatic:false};
      void update(v,false);
    }
    if (button.id === 'sync-run' || button.id === 'sync-save') void update(v, button.id === 'sync-run');
    if (button.id === 'sync-more') { v.limit += pageSize; results(v); }
    if (button.dataset.syncSession) void CusageChats.showSyncedChat(button.dataset.syncTarget,button.dataset.syncSession);
  });
  window.addEventListener('cusage-desktop-support', () => { if (view) draw(view); });
  window.addEventListener('cusage-desktop-opened', () => { if (view) void refresh(view); });
  return {mount,leave,selectChats,
    get hasUnsavedSettings() { return !!view && !!dirty(view); },
    get busy() { return mutations > 0 || !!view?.preview || !!view?.requested; }};
})();
