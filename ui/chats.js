// Fetch titles only while the account's Chats tab is open. Transcripts stay in the native backend.
const CusageChats = (() => {
  let view = null;
  let confirmation = null;
  let jobs = 0;
  const pageSize = 60;
  const desktopIssues = new Map([
    ['split','chatDesktopSplit'], ['missing','chatDesktopMissing'],
    ['unsupported','chatDesktopUnsupported'], ['active','chatDesktopActive'],
    ['ambiguous','chatDesktopAmbiguous']
  ]);
  const dialog = document.querySelector('#chat-confirm');

  function accountLabel(account) {
    if (!account) return '';
    const {name, verified_email:email} = account;
    const label = email && email !== name ? `${name} · ${email}` : name;
    const duplicate = view?.records?.some(a => a.id !== account.id && a.name === name && a.verified_email === email);
    return duplicate ? `${label} · ${account.id}` : label;
  }

  function signature(account, records) {
    return JSON.stringify(['chats', account.id, records.map(a =>
      [a.id, a.name, a.verified_email, a.workspace_dir, !!a.code_paired, signIn.confirmed(a)])]);
  }

  function leave() {
    CusageChatSync.leave();
    if (view) document.querySelector('#chat-library')?.replaceChildren();
    view = null;
    confirmation = null;
    if (dialog.open) dialog.close();
  }

  function mount(account, records) {
    const mode = view?.mode || 'code';
    const initial = !view || view.id !== account.id || (mode === 'code' && !view.preview && !!view.account.code_paired !== !!account.code_paired);
    if (initial) {
      leave();
      view = {id:account.id, mode, archived:false, target:account.id, items:[], selected:new Set(),
        preview:null, filter:'', limit:pageSize, busy:false, note:'', error:''};
    }
    view.account = account;
    view.records = records;
    if (!targets(view).some(a => a.id === view.target)) view.target = '';
    if (view.preview?.verification && view.preview.verification.email !== records.find(a => a.id === view.target)?.verified_email)
      delete view.preview.verification;
    if (view.verification && view.verification.email !== account.verified_email) delete view.verification;
    const s = view;
    if (initial) void run(s, () => load(s));
    else paint(s);
  }

  function desktopPreview(s) {
    return s.preview?.kind === 'desktop';
  }

  function targets(s) {
    if (desktopPreview(s)) return s.records.filter(a => a.verified_email && signIn.confirmed(a));
    return s.records.filter(a => signIn.confirmed(a) && (s.mode === 'chat' || a.code_paired));
  }

  function btn(action, label, options = '') {
    const primary = ['continue','import'].includes(action) ? ' primary' : '';
    return `<button type="button" class="btn${primary}" id="chat-${action}" data-chat-action="${action}" ${options}>${html(label)}</button>`;
  }

  function rows(s) {
    return s.preview ? s.preview.items : s.items;
  }

  function matching(s) {
    const query = s.filter.trim().toLocaleLowerCase(lang());
    if (!query) return rows(s);
    return rows(s).filter(row => [row.title || row.id, desktopPreview(s) && row.project]
      .some(value => value && value.toLocaleLowerCase(lang()).includes(query)));
  }

  function fillList(s) {
    const list = document.querySelector('#chat-rows');
    if (!list) return;
    const matches = matching(s);
    const shown = matches.slice(0,s.limit);
    const desktop = desktopPreview(s);
    const input = desktop ? 'type="radio" name="desktop-session"' : 'type="checkbox"';
    list.innerHTML = shown.map(row => {
      const details = [];
      if (desktop && row.source === 'default') details.push(t('chatDesktopDefault'));
      if (desktop && row.source === 'launcher') details.push(t('chatLauncher',{name:row.launcher}));
      if (desktop && row.source === 'profile') details.push(t('chatDesktopProfile',{account:accountLabel(s.account)}));
      details.push(row.project);
      if (validTime(row.modified_at)) details.push(stamp(row.modified_at));
      if (typeof row.updated_at === 'string') {
        const at = Date.parse(row.updated_at) / 1000;
        if (validTime(at)) details.push(stamp(at));
      }
      if (Number.isInteger(row.messages)) details.push(t('chatMessages',{n:row.messages}));
      if (row.origin_account && row.origin_account !== s.id) {
        const origin = s.records.find(a => a.id === row.origin_account);
        details.push(t('chatOrigin',{account:origin?.name || row.origin_account}));
      }
      const unavailable = desktop && row.unavailable;
      const reason = desktopIssues.get(unavailable) || 'chatDesktopUnavailable';
      return `<label class="chat-row"><input ${input} data-chat-id="${html(row.id)}"${s.selected.has(row.id) ? ' checked' : ''} ${s.busy || unavailable ? 'disabled' : ''}><span><strong>${html(row.title || row.id)}</strong>${details.filter(Boolean).length ? `<small>${html(details.filter(Boolean).join(' · '))}</small>` : ''}${unavailable ? `<small>${html(t(reason))}</small>` : ''}</span></label>`;
    }).join('');
    if (!shown.length && !s.busy && !s.error) {
      const empty = s.filter ? 'chatNoMatches' : desktop ? 'chatDesktopEmpty' : s.preview ? (s.mode === 'code' ? 'chatDeviceEmpty' : 'chatEmptyExport')
        : s.mode === 'code' ? (s.archived ? 'chatEmptyArchive' : 'chatEmptySessions') : 'chatEmpty';
      list.innerHTML = `<p class="muted">${t(empty)}</p>`;
    }
    document.querySelector('#chat-more').hidden = matches.length <= shown.length;
    controls(s);
  }

  function controls(s) {
    const panel = document.querySelector('#chat-library');
    if (!panel) return;
    const count = s.selected.size;
    const targetAvailable = targets(s).some(a => a.id === s.target);
    const other = targetAvailable && s.target !== s.id;
    const canContinue = targetAvailable && count === 1 && (!desktopPreview(s) ||
      s.preview.canContinue && rows(s).some(row => s.selected.has(row.id) && !row.unavailable));
    const shown = [...panel.querySelectorAll('[data-chat-id]')];
    const checked = shown.filter(box => box.checked).length;
    const all = panel.querySelector('#chat-select-shown');
    if (all) {
      all.checked = !!shown.length && checked === shown.length;
      all.indeterminate = checked > 0 && checked < shown.length;
      all.disabled = s.busy || !shown.length;
      panel.querySelector('#chat-count').textContent = t('chatCount',{n:count});
    }
    for (const [action, enabled] of Object.entries({
      import:count > 0 && (s.mode !== 'code' || s.account.code_paired), copy:other && count > 0, delete:count > 0, archive:count > 0,
      restore:count > 0, continue:canContinue
    })) {
      const control = panel.querySelector(`[data-chat-action="${action}"]`);
      if (control) control.disabled = s.busy || !enabled;
    }
    const resume = panel.querySelector('#chat-continue');
    if (resume && s.mode === 'code') {
      if (desktopPreview(s)) {
        const verification = s.preview.verification;
        resume.textContent = verification ? t('chatDesktopConfirm',{account:verification.email}) : t('chatDesktopContinue');
        if (verification) resume.setAttribute('aria-describedby','chat-status');
        else resume.removeAttribute('aria-describedby');
      } else resume.textContent = t(other ? 'chatCopyResume' : 'chatResume');
    }
    const open = panel.querySelector('#chat-open-desktop');
    if (open) {
      open.hidden = other || !targetAvailable;
      open.disabled = s.busy || count !== 1;
      open.textContent = s.verification ? t('chatDesktopConfirm',{account:s.verification.email}) : t('chatDesktopContinue');
      if (s.verification) open.setAttribute('aria-describedby','chat-status');
      else open.removeAttribute('aria-describedby');
    }
  }

  function targetPicker(s, disabled) {
    return `<label for="chat-target">${t('chatTarget')}</label>
      <select id="chat-target" ${disabled}>${s.target ? '' : `<option value="">${t('chatChooseTarget')}</option>`}${targets(s).map(a => `<option value="${html(a.id)}"${a.id === s.target ? ' selected' : ''}>${html(accountLabel(a))}</option>`).join('')}</select>`;
  }

  function discoveryButtons(disabled) {
    return btn('discover',t('chatDeviceFind'),disabled) + btn('desktop',t('chatDesktopFind'),disabled);
  }

  function paint(s) {
    const panel = document.querySelector('#chat-library');
    if (s !== view || !panel) return;
    if (s.syncOpen) {
      panel.innerHTML = `<header class="chat-toolbar"><h2 tabindex="-1" id="sync-heading">${html(t('syncTitle'))}</h2>${btn('sync-back',t('guideBack'))}</header><div id="chat-sync-panel"></div>`;
      CusageChatSync.mount(s,accountLabel);
      return;
    }
    const active = panel.contains(document.activeElement) ? document.activeElement : null;
    if (active) s.focus = active.id ? '#' + CSS.escape(active.id) :
      active.dataset.chatId ? `[data-chat-id="${CSS.escape(active.dataset.chatId)}"]` : null;
    const preserveFocus = active || (s.focus && document.activeElement === document.body);
    const disabled = s.busy ? 'disabled' : '';
    const code = s.mode === 'code';
    const desktop = desktopPreview(s);
    const connected = !code || s.account.code_paired;
    const showList = connected || !!s.preview;
    const source = accountLabel(s.account);
    const heading = desktop ? t('chatDesktopSessions') : s.preview ? t(code ? 'chatDeviceSessions' : 'chatSelectImport') : t(code ? (s.archived ? 'chatArchived' : 'chatSessions') : 'chatLibrary');
    const filterLabel = t(desktop ? 'chatDesktopFilter' : 'chatFilter');
    panel.innerHTML = `<div class="chat-toolbar">
      <div class="chat-modes">${btn('code','Claude Code',`aria-pressed="${code}" ${disabled}`)}${btn('chat','Claude Chat',`aria-pressed="${!code}" ${disabled}`)}</div>
      <div class="chat-toolbar-actions">${code && !s.preview ? btn('sync',t('syncTitle'),disabled) : ''}${(connected && !s.preview || desktop) ? btn('refresh',t('chatRefresh'),disabled) : ''}</div></div>
      <h2 id="chat-heading" class="section-title chat-heading">${html(heading)}</h2>
      ${code && (!s.preview || desktop) ? guideLink('desktopChats') : ''}
      ${!showList ? `<p class="chat-intro muted">${t('chatNoCode')}</p><div class="actions" data-ws-section="${html(s.id)}">${discoveryButtons(disabled)}${CusageWorkspaces.loginButton()}</div>` : `
      ${code && s.preview ? `<p class="chat-intro muted">${html(desktop ? t(s.preview.canContinue ? 'chatDesktopInfo' : 'chatDesktopMacOnly') : t('chatDeviceInfo',{account:source}))}</p>` : ''}
      ${desktop && s.preview.launchers.length ? `<div><label for="chat-launcher-source">${t('chatLauncherSource')}</label>
        <select id="chat-launcher-source" ${disabled}><option value="">${t('chatLauncherUsual')}</option>
        ${s.preview.launchers.map(name => `<option value="${html(name)}"${s.preview.launcher === name ? ' selected' : ''}>${html(t('chatLauncher',{name}))}</option>`).join('')}</select></div>` : ''}
      ${!s.preview ? `<p class="chat-intro muted">${t(code ? 'chatCodeInfo' : 'chatImportInfo')}</p>
        ${code ? `<div class="actions">${!s.archived ? discoveryButtons(disabled) : ''}${btn('archived',t(s.archived ? 'chatSessions' : 'chatArchived'),disabled)}</div>` : `<div class="chat-cloud-links">${btn('pick',t('chatPick'),disabled)}${btn('export',t('chatOpenExport'),disabled)}${btn('history',t('chatOpenHistory'),disabled)}</div>`}` : ''}
      ${rows(s).length ? `<div><input class="chat-filter" id="chat-filter" type="search" autocomplete="off" placeholder="${html(filterLabel)}" aria-label="${html(filterLabel)}" value="${html(s.filter)}" ${disabled}></div>` : ''}
      ${desktop ? '' : `<div class="chat-list-head"${rows(s).length ? '' : ' hidden'}><label><input id="chat-select-shown" type="checkbox">${t('chatAll')}</label><span id="chat-count" class="muted"></span></div>`}
      <div id="chat-rows" class="chat-list"${desktop ? ' role="radiogroup" aria-labelledby="chat-heading"' : ''}></div>${btn('more',t('chatMore'),disabled)}
      ${code && !s.archived && !s.preview && !s.items.length && !s.busy && !s.error ? `<div data-ws-section="${html(s.id)}">${CusageWorkspaces.projectActions(s.account)}</div>` : ''}
      <div class="chat-tools">${desktop ?
        `${rows(s).length && s.preview.canContinue ? targetPicker(s,disabled) : ''}<div class="actions">${rows(s).length ? btn('continue',t('chatDesktopContinue')) : ''}${btn('cancel',t('cancel'),disabled)}</div>` : s.preview ?
        `<div class="actions">${btn('import',t('chatImportTo',{account:source}))}${btn('cancel',t('cancel'),disabled)}</div>
          ${!connected ? `<p class="chat-intro muted">${t('chatDeviceConnect')}</p><div class="actions" data-ws-section="${html(s.id)}">${CusageWorkspaces.loginButton()}</div>` : ''}` :
        s.archived && rows(s).length ? `<div class="actions">${btn('restore',t('chatRestore'))}${btn('delete',t('chatDeleteArchive'),'aria-haspopup="dialog"')}</div>` :
        rows(s).length ? `${targetPicker(s,disabled)}
          <div class="actions">${btn('continue',t(code ? 'chatResume' : 'chatHandoff'))}${code && s.account.verified_email && !document.getElementById('open-launchers').hidden ? btn('open-desktop',t('chatDesktopContinue')) : ''}${btn('copy',t(code ? 'chatCopy' : 'chatCopyLocal'))}${btn(code ? 'archive' : 'delete',t(code ? 'chatArchive' : 'chatDelete'),'aria-haspopup="dialog"')}</div>
          <p class="muted">${t(code ? 'chatCodeTransferInfo' : 'chatHandoffInfo')}</p>` : ''}</div>`}
      <p id="chat-status" class="chat-feedback muted" role="status">${html(s.busy ? t('chatWorking') : verificationMessage(s) || s.note)}</p>
      ${s.error ? `<p class="error chat-feedback" role="alert">${html(s.error)}</p>` : ''}`;
    if (showList) {
      fillList(s);
      panel.querySelector('#chat-rows').scrollTop = s.scroll || 0;
    }
    if (preserveFocus && s.focus) panel.querySelector(s.focus)?.focus({preventScroll:true});
    if (confirmation?.s === s) drawConfirmation();
  }

  function verificationMessage(s) {
    const verification = s.preview?.verification || s.verification;
    return verification && t('chatDesktopVerify',{account:verification.email});
  }

  async function showSyncedChat(target, id) {
    if (!view?.records.some(a => a.id === target && a.code_paired && signIn.confirmed(a))) return;
    leave();
    remember(target);
    showPage('chats');
    const s = view;
    if (!s || s.id !== target) return;
    await s.pending;
    if (s !== view || s.error) return;
    const index = s.items.findIndex(row => row.id === id);
    if (index < 0) { s.note = t('syncMissing'); paint(s); return; }
    if (index >= pageSize) {
      s.filter = s.items[index].title || id;
      s.limit = Math.max(pageSize,matching(s).findIndex(row => row.id === id) + 1);
    }
    s.selected.add(id);
    paint(s);
    document.querySelector(`[data-chat-id="${CSS.escape(id)}"]`)?.focus();
  }

  async function discover(s, desktop, launcher = '') {
    const params = launcher ? {id:s.id,launcher} : {id:s.id};
    const result = await dispatch(desktop ? 'code_chat_desktop_discover' : 'code_chat_discover',params);
    if (s !== view) return;
    const items = desktop ? result?.items : result;
    if (!Array.isArray(items) || (desktop && typeof result.can_continue !== 'boolean')) throw new Error(t('badResponse'));
    const previousTarget = desktopPreview(s) ? s.preview.previousTarget : s.target;
    const target = desktopPreview(s) ? s.target : '';
    resetList(s);
    const launchers = Array.isArray(result?.launchers) ? result.launchers : [];
    s.preview = desktop ? {items,kind:'desktop',canContinue:result.can_continue,previousTarget,launcher,launchers} : {items};
    if (desktop) s.target = targets(s).some(a => a.id === target) ? target : '';
  }

  async function load(s) {
    if (s.mode === 'code' && !s.account.code_paired) return;
    const items = s.mode === 'code' ? await dispatch('code_chat_list',{id:s.id, archived:s.archived})
      : await dispatch('chat_list',{id:s.id});
    if (s !== view) return;
    if (!Array.isArray(items)) throw new Error(t('badResponse'));
    s.items = items;
    const ids = new Set(rows(s).map(r => r.id));
    for (const id of s.selected) if (!ids.has(id)) s.selected.delete(id);
  }

  function run(s, work) {
    if (s !== view || s.busy) return;
    s.busy = true;
    jobs++;
    s.error = s.note = '';
    paint(s);
    s.pending = (async () => {
      try { await work(); }
      catch (err) { s.error = t('failed',{error:err?.message || String(err)}); }
      finally { jobs--; s.busy = false; paint(s); }
    })();
    return s.pending;
  }

  async function focusDesktopSearch() {
    const s = view;
    const focus = document.activeElement;
    const stillHere = () => s === view && !document.querySelector('#content').hidden && document.activeElement === focus;
    if (!s) return;
    await s.pending;
    if (!stillHere()) return;
    if (s.syncOpen || s.mode !== 'code' || s.archived || (s.preview && !desktopPreview(s))) {
      if (s.syncOpen) { CusageChatSync.leave(); s.syncOpen = false; }
      await run(s, async () => {
        resetList(s);
        s.mode = 'code';
        s.archived = false;
        s.items = [];
        await load(s);
      });
      if (!stillHere()) return;
    }
    const control = document.querySelector('#chat-desktop, #chat-launcher-source, #chat-filter');
    if (control) pointToGuideControl(control);
  }

  async function openSync() {
    const s = view;
    if (!s) return;
    await s.pending;
    if (s !== view || document.querySelector('#content').hidden) return;
    s.mode = 'code';
    resetList(s);
    s.syncOpen = true; paint(s);
    pointToGuideControl(document.getElementById('sync-heading'));
  }

  function resetList(s) {
    delete s.verification;
    if (desktopPreview(s)) s.target = s.preview.previousTarget;
    s.filter = ''; s.scroll = 0; s.limit = pageSize; s.selected.clear(); s.preview = null;
    if (!targets(s).some(a => a.id === s.target)) s.target = '';
  }

  function drawConfirmation() {
    const {s, ids, action} = confirmation;
    const archive = action === 'archive';
    const permanent = action === 'delete' && s.mode === 'code';
    const selected = new Set(ids);
    document.getElementById('chat-confirm-title').textContent = t(permanent ? 'chatPurgeTitle' : archive ? 'chatArchiveTitle' : 'chatDeleteTitle',{n:ids.length});
    document.getElementById('chat-confirm-help').textContent = t(permanent ? 'chatPurgeInfo' : archive ? 'chatArchiveInfo' : 'chatLocalOnly',{account:accountLabel(s.account)});
    document.getElementById('chat-confirm-list').innerHTML = s.items.filter(row => selected.has(row.id)).map(row => `<li>${html(row.title || row.id)}</li>`).join('');
    document.getElementById('chat-approve').textContent = t(permanent ? 'chatPurge' : archive ? 'chatAcceptArchive' : 'chatAcceptDelete');
  }

  function confirm(s, action, ids) {
    confirmation = {s,action,ids};
    drawConfirmation();
    dialog.showModal();
    document.getElementById('chat-confirm-cancel').focus();
  }
  document.getElementById('chat-confirm-cancel').addEventListener('click', () => dialog.close());
  dialog.addEventListener('close', () => { if (!dialog.open) confirmation = null; });
  document.getElementById('chat-approve').addEventListener('click', () => {
    const request = confirmation;
    dialog.close();
    if (request?.s === view) void run(view, () => changeSelected(request.s,request.action,request.ids));
  });

  async function continueInDesktop(s, chat) {
    const {id, target, preview} = s;
    const email = targets(s).find(a => a.id === target)?.verified_email;
    const managed = !preview;
    if (!email || (managed ? target !== id || !s.items.some(row => row.id === chat) :
      !preview.canContinue || !preview.items.some(row => row.id === chat && !row.unavailable)))
      throw new Error(t('badResponse'));
    const owner = preview || s;
    const verification = owner.verification;
    delete owner.verification;
    const params = managed ? {id,chat} : {id,target,chat};
    if (verification?.email === email && verification.chat === chat) params.receipt = verification.receipt;
    const result = await dispatch(managed ? 'code_chat_open_desktop' : 'code_chat_desktop_continue',params);
    if (s !== view || s.preview !== preview || target !== s.target || email !== targets(s).find(a => a.id === target)?.verified_email) return;
    if (!result || typeof result.opened !== 'boolean') throw new Error(t('badResponse'));
    if (!result.opened) throw new Error(result.error || t('chatDesktopOpenFailed',{account:email}));
    if (result.mode === 'verify' && result.email === email && typeof result.receipt === 'string' && result.receipt) {
      owner.verification = {email,chat,receipt:result.receipt};
    } else if (result.mode === 'signin') {
      s.note = t('chatDesktopSignin',{account:email});
    } else if (result.mode === 'direct' && params.receipt) {
      const row = rows(s).find(item => item.id === chat);
      s.note = t('chatDesktopRequested',{account:email,title:row.title || result.session_id});
    } else throw new Error(t('badResponse'));
  }

  async function changeSelected(s, action, ids) {
    const {id, target} = s;
    const targetName = accountLabel(s.records.find(a => a.id === target));
    const params = {id,target,ids};
    if (action === 'continue') {
      const chat = ids[0];
      if (desktopPreview(s)) {
        await continueInDesktop(s,chat);
      } else if (s.mode === 'code') {
        if (target === id) await dispatch('code_chat_resume',{id,chat});
        else await dispatch('code_chat_continue',{id,target,chat});
        s.note = `Claude Code · ${targetName}`;
      } else {
        const result = await dispatch('chat_continue',{id,target,chat});
        if (result) {
          s.note = t('chatSaved',{path:result.path});
          if (result.opened) s.note += '\n' + t('chatAttach',{account:targetName});
          else s.error = result.error || t('badResponse');
        }
      }
      return;
    }
    if (s.mode === 'code') {
      let done = 0;
      for (const chat of ids) {
        try { await dispatch('code_chat_' + action,action === 'copy' ? {id,target,chat} : {id,chat}); }
        catch (err) {
          const item = s.items.find(row => row.id === chat);
          s.error = t('failed',{error:`${item?.title || chat} · ${err?.message || String(err)}`});
          break;
        }
        ++done;
        s.selected.delete(chat);
      }
      if (action === 'import' && done === ids.length) {
        resetList(s);
        if (!s.target) s.target = s.id;
      }
      s.note = action === 'copy' ? t('chatCopied',{n:done,account:targetName}) : t('chatDone',{n:done});
    } else {
      const args = action === 'import' ? {id,path:s.preview.path,ids} : action === 'copy' ? params : {id,ids};
      const n = await dispatch('chat_' + action,args);
      s.note = n === 0 ? t('chatUnchanged') : action === 'copy' ? t('chatCopied',{n,account:targetName}) : t('chatDone',{n});
      resetList(s);
    }
    if (s === view) await load(s);
  }

  document.addEventListener('input', event => {
    if (event.target.id === 'chat-filter' && view && !view.busy) {
      view.filter = event.target.value; view.scroll = 0; view.limit = pageSize;
      if (desktopPreview(view) && view.selected.size && !matching(view).some(row => view.selected.has(row.id))) {
        view.selected.clear();
        clearDesktopFeedback(view);
      }
      fillList(view);
      document.querySelector('#chat-rows').scrollTop = 0;
    }
  });
  document.addEventListener('scroll', event => {
    if (event.target.id === 'chat-rows' && view) view.scroll = event.target.scrollTop;
  }, {capture:true,passive:true});
  function clearDesktopFeedback(s) {
    delete (s.preview || s).verification;
    s.note = s.error = '';
    const panel = document.querySelector('#chat-library');
    panel.querySelector('#chat-status').textContent = '';
    panel.querySelector('[role="alert"]')?.remove();
  }
  document.addEventListener('change', event => {
    const s = view, el = event.target;
    if (!s || s.busy || !el.closest('#chat-library')) return;
    if (el.id === 'chat-launcher-source' && desktopPreview(s)) {
      const name = el.value;
      clearDesktopFeedback(s);
      s.selected.clear();
      void run(s, () => discover(s,true,name));
      return;
    }
    if ((desktopPreview(s) || s.verification) && (el.id === 'chat-target' || el.id === 'chat-select-shown' || el.dataset.chatId)) clearDesktopFeedback(s);
    if (el.id === 'chat-target') s.target = el.value;
    else if (el.id === 'chat-select-shown') {
      for (const box of document.querySelectorAll('#chat-library [data-chat-id]')) {
        box.checked = el.checked;
        if (el.checked) s.selected.add(box.dataset.chatId); else s.selected.delete(box.dataset.chatId);
      }
    } else if (el.dataset.chatId) {
      if (desktopPreview(s)) s.selected.clear();
      if (el.checked) s.selected.add(el.dataset.chatId); else s.selected.delete(el.dataset.chatId);
    }
    controls(s);
  });
  document.addEventListener('click', event => {
    const button = event.target.closest('[data-chat-action]');
    if (!button || button.disabled || !view || view.busy) return;
    const s = view, action = button.dataset.chatAction;
    if (action === 'sync') {
      delete s.verification; s.syncOpen = true; paint(s);
      document.getElementById('sync-heading').focus(); return;
    }
    if (action === 'sync-back') {
      CusageChatSync.leave(); s.syncOpen = false;
      void run(s, () => load(s)).then(() => { if (s === view) document.getElementById('chat-sync')?.focus(); });
      return;
    }
    if (action === 'open-desktop') { void run(s, () => continueInDesktop(s,[...s.selected][0])); return; }
    if (action === 'delete' || action === 'archive') { confirm(s,action,[...s.selected]); return; }
    if (action === 'more') { s.limit += pageSize; fillList(s); return; }
    void run(s, async () => {
      if (action === 'chat' || action === 'code' || action === 'archived') {
        if (action === s.mode) return;
        resetList(s); s.items = [];
        s.archived = action === 'archived' && !s.archived;
        if (action !== 'archived') s.mode = action;
        if (!targets(s).some(a => a.id === s.target)) s.target = s.id;
        await load(s);
      } else if (action === 'discover' || action === 'desktop') {
        await discover(s,action === 'desktop');
      } else if (action === 'refresh') {
        delete s.verification;
        if (desktopPreview(s)) {
          delete s.preview.verification;
          await discover(s,true,s.preview.launcher);
        }
        else await load(s);
      }
      else if (action === 'history' || action === 'export') {
        await dispatch('chat_open_' + action,{id:s.id});
        s.note = t('chatOpened',{account:accountLabel(s.account)});
      }
      else if (action === 'pick') {
        const preview = await dispatch('chat_pick_import',{id:s.id});
        if (!preview || s !== view) return;
        if (!Array.isArray(preview.items) || !preview.path) throw new Error(t('badResponse'));
        resetList(s);
        s.preview = preview;
      } else if (action === 'cancel') {
        resetList(s);
        await load(s);
      }
      else await changeSelected(s,action,[...s.selected]);
    });
  });

  window.addEventListener('cusage-desktop-support', () => { if (view && !view.syncOpen) paint(view); });
  return {mount,leave,signature,focusDesktopSearch,openSync,showSyncedChat,get busy() { return jobs > 0 || CusageChatSync.busy; }};
})();
