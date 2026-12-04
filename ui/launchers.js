'use strict';

(() => {
  const nav = $('#open-launchers');
  const panel = $('#launchers');
  const dialog = $('#launcher-dialog');
  const form = $('#launcher-form');
  const descriptions = {quit:'launcherQuitHelp', quit_all:'launcherQuitAllHelp', repair:'launcherRepairHelp', remove:'launcherRemoveHelp'};
  const labels = {add:'launcherAdd', rename:'launcherRename', icon:'launcherIcon', open:'launcherOpen', quit:'launcherQuit',
    quit_all:'launcherQuitAll', repair:'launcherRepair', remove:'launcherRemove'};
  let items = [];
  let peers = null;
  let editing = null;
  let working = false;
  let feedbackKey = '';

  function button(operation, name, disabled = false) {
    return `<button type="button" class="btn" data-launcher-action="${operation}" data-name="${html(name)}"${disabled ? ' data-unavailable disabled' : ''}>${html(t(labels[operation]))}</button>`;
  }

  function list() {
    const container = $('#launcher-list');
    const focus = document.activeElement;
    const open = new Set([...container.querySelectorAll('details[open]')].map(d => d.dataset.name));
    const name = focus?.closest('[data-name]')?.dataset.name;
    const operation = container.contains(focus) && focus?.dataset.launcherAction;
    container.innerHTML = items.length ? items.map(row => {
      const flags = [t(row.broken ? 'launcherBroken' : row.running ? 'launcherRunning' : 'launcherClosed')];
      if (row.is_default) flags.push(t('launcherDefaultBadge'));
      return `<article class="launcher-row"><div class="launcher-info"><h3>${html(row.name)}</h3><p class="muted"><span class="launcher-dot" data-state="${row.broken ? 'broken' : row.running ? 'on' : 'off'}" aria-hidden="true"></span>${html(flags.join(' · '))}</p></div>
        <div class="launcher-row-actions">${button('open',row.name,row.broken)}
        <details data-name="${html(row.name)}"${open.has(row.name) ? ' open' : ''}><summary aria-label="${html(t('launcherManageName',{name:row.name}))}">${html(t('launcherManage'))}</summary>
        <div class="launcher-more">${button('rename',row.name)}${button('icon',row.name)}${button('quit',row.name,!row.running)}${button('remove',row.name)}</div></details></div></article>`;
    }).join('') : `<p class="muted launcher-empty">${html(t('launcherEmpty'))}</p>`;
    if (name && container.contains(document.activeElement) === false && !panel.hidden) {
      const selector = operation ? `[data-launcher-action="${CSS.escape(operation)}"][data-name="${CSS.escape(name)}"]` : `details[data-name="${CSS.escape(name)}"] > summary`;
      container.querySelector(selector)?.focus({preventScroll:true});
    }
  }

  async function readList() {
    const rows = await dispatch('desktop_launchers_list');
    if (!Array.isArray(rows) || !rows.every(r => r && typeof r.name === 'string' &&
        typeof r.running === 'boolean' && typeof r.is_default === 'boolean' && typeof r.broken === 'boolean')) throw new Error(t('badResponse'));
    items = rows;
    list();
    if (peers) await readPeers();
  }

  function setBusy(value) {
    working = value;
    panel.setAttribute('aria-busy',String(value));
    for (const b of panel.querySelectorAll('[data-launcher-action]')) {
      // Keep the initiating button focused while a request is in flight.
      b.disabled = b.hasAttribute('data-unavailable') || (value && b !== document.activeElement);
      if (value && !b.disabled) b.setAttribute('aria-disabled','true');
      else b.removeAttribute('aria-disabled');
    }
    for (const control of form.elements) control.disabled = value;
    $('#launcher-feedback').textContent = value ? t('chatWorking') : feedbackKey ? t(feedbackKey) : '';
  }

  function showErrorAt(node, error) {
    node.textContent = String(error?.message || error);
    node.hidden = false;
  }

  function renderPeers() {
    const node = $('#launcher-peers');
    if (!peers) return;
    node.hidden = false;
    if (peers.loading || peers.error || !peers.rows.length) {
      const message = document.createElement('p');
      message.className = peers.error ? 'error' : 'muted';
      message.setAttribute('role',peers.error ? 'alert' : 'status');
      message.textContent = peers.error ? t('failed',{error:peers.error}) : t(peers.loading ? 'chatWorking' : 'launcherNoPeers');
      node.replaceChildren(message);
      return;
    }
    const statuses = new Map([['idle','launcherIdle'],['busy','launcherBusy'],['-','launcherUnknown']]);
    const headers = ['launcherPeerSession','launcherPeerAccount','launcherPeerStatus'].map(key => `<th scope="col">${html(t(key))}</th>`).join('');
    const rows = peers.rows.map(peer => {
      const status = statuses.has(peer.status) ? t(statuses.get(peer.status)) : peer.status;
      const account = peer.account === '?' ? t('launcherUnknown') : peer.account;
      return `<tr><td>${html(peer.session === '(unnamed)' ? t('launcherUnnamed') : peer.session)}</td><td>${html(account)}</td><td>${html(status)}</td></tr>`;
    }).join('');
    node.innerHTML = `<table aria-label="${html(t('launcherPeers'))}"><thead><tr>${headers}</tr></thead><tbody>${rows}</tbody></table>`;
  }

  function setOutput(id, output) {
    const node = $(id);
    node.hidden = !output;
    node.textContent = output;
  }

  async function readPeers() {
    peers = {loading:true};
    renderPeers();
    try {
      const result = await dispatch('desktop_launchers_action',{operation:'peers'});
      if (result?.ok === false) throw new Error(result.output || t('badResponse'));
      if (!Array.isArray(result?.rows) || !result.rows.every(row =>
        row && [row.account,row.status,row.session].every(value => typeof value === 'string'))) throw new Error(t('badResponse'));
      peers = {rows:result.rows};
    } catch (error) {
      peers = {error:String(error?.message || error || t('badResponse'))};
    }
    renderPeers();
  }

  async function run(operation, params = {}) {
    if (working) return;
    feedbackKey = '';
    setBusy(true);
    $('#launcher-error').hidden = true;
    $('#launcher-dialog-error').hidden = true;
    try {
      if (operation === 'list') {
        await readList();
      } else if (operation === 'peers') {
        await readPeers();
      } else {
        const result = await dispatch('desktop_launchers_action', {operation, ...params});
        if (!result || typeof result.output !== 'string') throw new Error(t('badResponse'));
        if (operation === 'doctor' || operation === 'repair') setOutput('#launcher-doctor',result.output);
        if (dialog.open) dialog.close();
        if (operation !== 'doctor') await readList();
        feedbackKey = result.ok === false ? 'launcherAttention' : 'launcherDone';
        if (operation === 'add' && !params.default) feedbackKey = 'launcherCreated';
        if (!panel.hidden && (operation === 'add' || operation === 'rename')) {
          const name = params.new_name || params.name;
          panel.querySelector(`[data-launcher-action="open"][data-name="${CSS.escape(name)}"]`)?.focus({preventScroll:true});
        }
      }
    } catch (error) {
      showErrorAt(dialog.open ? $('#launcher-dialog-error') : $('#launcher-error'), error);
    } finally { setBusy(false); }
  }

  function nameField(value) {
    return `<label for="launcher-name">${html(t('launcherName'))}</label>
      <input id="launcher-name" type="text" required maxlength="30" autocomplete="off" value="${html(value)}" aria-describedby="launcher-name-help">
      <small class="muted" id="launcher-name-help">${html(t('launcherNameHint'))}</small>`;
  }

  function iconFields(launcher) {
    const keep = launcher && !launcher.icon_style
      ? `<option value="">${html(t('launcherKeepIcon'))}</option>` : '';
    const color = /^[a-f0-9]{6}$/i.test(launcher?.icon_color) ? launcher.icon_color : '3b6fd8';
    const canRecolor = !launcher || launcher.icon_style === 'letter' || launcher.icon_style === 'claude';
    return `<label for="launcher-style">${html(t('launcherStyle'))}</label>
      <select id="launcher-style">${keep}<option value="letter">${html(t('launcherLetter'))}</option><option value="claude">${html(t('launcherBadge'))}</option><option value="image">${html(t('launcherPicture'))}</option></select>
      <div id="launcher-color-row" ${canRecolor ? '' : 'hidden'}><label class="launcher-check"><input id="launcher-custom-color" type="checkbox"> ${html(t('launcherCustomColor'))}</label><input id="launcher-color" type="color" aria-label="${html(t('launcherColor'))}" value="#${color}" hidden></div>
      <div id="launcher-picture-row" ${launcher?.icon_style === 'image' ? '' : 'hidden'}><button type="button" class="btn" id="launcher-picture">${html(t('launcherPick'))}</button><span id="launcher-file" class="muted"></span></div>`;
  }

  function edit(operation, name) {
    const launcher = operation === 'icon' ? items.find(item => item.name === name) : null;
    editing = {operation,name,picture:'',originalStyle:launcher?.icon_style || ''};
    $('#launcher-dialog-title').textContent = name ? `${t(labels[operation])} · ${name}` : t(labels[operation]);
    const description = descriptions[operation];
    const help = $('#launcher-dialog-help');
    help.hidden = !description;
    help.textContent = description ? t(description,{name}) : '';
    if (description) dialog.setAttribute('aria-describedby',help.id);
    else dialog.removeAttribute('aria-describedby');
    $('#launcher-dialog-error').hidden = true;
    let fields = '';
    if (operation === 'add' || operation === 'rename') fields += nameField(operation === 'rename' ? name : '');
    if (operation === 'add') fields += `<label class="launcher-check"><input type="checkbox" id="launcher-default" aria-describedby="launcher-profile-hint"> ${html(t('launcherDefault'))}</label>
      <small id="launcher-profile-hint" class="muted" role="status">${html(t('guideLauncherNew'))}</small>
      <details class="launcher-icon-options"><summary>${html(t('guideIconOptions'))}</summary><div>${iconFields()}</div></details>`;
    if (operation === 'icon') fields += iconFields(launcher);
    $('#launcher-fields').innerHTML = fields;
    if (launcher) $('#launcher-style').value = editing.originalStyle;
    $('#launcher-submit').textContent = t(operation === 'rename' || operation === 'icon' ? 'save' : labels[operation]);
    $('#launcher-submit').classList.toggle('remove-confirm',operation === 'remove');
    dialog.showModal();
    ($('#launcher-name') || (fields ? $('#launcher-style') : $('#launcher-cancel'))).focus({preventScroll:true});
  }

  form.addEventListener('change', event => {
    if (event.target.id === 'launcher-default') {
      $('#launcher-profile-hint').textContent = t(event.target.checked ? 'guideLauncherUsual' : 'guideLauncherNew');
      return;
    }
    if (event.target.id === 'launcher-custom-color') {
      $('#launcher-color').hidden = !event.target.checked;
      return;
    }
    if (event.target.id !== 'launcher-style') return;
    const picture = event.target.value === 'image';
    $('#launcher-color-row').hidden = picture || !event.target.value;
    $('#launcher-picture-row').hidden = !picture;
  });

  form.addEventListener('click', async event => {
    if (event.target.id !== 'launcher-picture' || working) return;
    const previous = editing;
    setBusy(true);
    try {
      const file = await dispatch('desktop_launchers_pick_icon');
      if (editing !== previous || file == null) return;
      if (typeof file !== 'string' || !file) throw new Error(t('badResponse'));
      editing.picture = file;
      $('#launcher-file').textContent = file.split('/').pop();
      $('#launcher-dialog-error').hidden = true;
    } catch (error) { showErrorAt($('#launcher-dialog-error'),error); }
    finally { setBusy(false); $('#launcher-picture')?.focus({preventScroll:true}); }
  });
  form.addEventListener('input', event => { if (event.target.id === 'launcher-name') event.target.setCustomValidity(''); });
  form.addEventListener('submit', event => {
    event.preventDefault();
    if (!editing || working) return;
    const {operation, name, picture, originalStyle} = editing;
    const params = name ? {name} : {};
    const input = $('#launcher-name');
    if (input) {
      const value = input.value.trim();
      if (!/^[a-z0-9][a-z0-9 _-]{0,29}$/i.test(value)) {
        input.setCustomValidity(t('launcherNameHint'));
        input.reportValidity();
        return;
      }
      params[operation === 'add' ? 'name' : 'new_name'] = value;
    }
    if (operation === 'add') params.default = $('#launcher-default').checked;
    const style = $('#launcher-style');
    if (style) {
      if (style.value === 'image' && !picture && originalStyle !== 'image') {
        showErrorAt($('#launcher-dialog-error'),t('launcherPick'));
        $('#launcher-picture').focus();
        return;
      }
      if (style.value === 'image') {
        if (picture) params.icon = picture;
      } else if (style.value && (operation === 'add' || style.value !== originalStyle)) {
        params.icon = style.value;
      }
      if (style.value && style.value !== 'image' && $('#launcher-custom-color').checked) params.color = $('#launcher-color').value.slice(1).toUpperCase();
      if (operation === 'icon' && !params.icon && !params.color) { dialog.close(); return; }
    }
    void run(operation, params);
  });
  dialog.addEventListener('cancel',event => { if (working) event.preventDefault(); });
  dialog.addEventListener('close', () => { if (!dialog.open) editing = null; });
  $('#launcher-cancel').addEventListener('click', () => { if (!working) dialog.close(); });

  panel.addEventListener('click', event => {
    const control = event.target.closest('[data-launcher-action]');
    if (!control || working || control.disabled) return;
    const {launcherAction:op,name} = control.dataset;
    if (op === 'open' || op === 'list' || op === 'doctor' || op === 'peers') void run(op,name ? {name} : {});
    else edit(op,name);
  });

  function title() { $('#trail').innerHTML = `Cusage <span aria-hidden="true">/</span> ${html(t('launcherTitle'))}`; }
  nav.addEventListener('click', () => {
    if (nav.hidden || !openUtility('launchers')) return;
    peers = null;
    setOutput('#launcher-peers','');
    setOutput('#launcher-doctor','');
    title();
    $('#launcher-title').focus({preventScroll:true});
    void run('list');
  });
  function refreshView() {
    if (!panel.hidden) {
      title();
      list();
      renderPeers();
      setBusy(working);
    }
  }
  window.addEventListener('cusage-languagechange', refreshView);
  window.CusageLaunchers = {refreshView, get busy() { return working; }};
  dispatch('desktop_launchers_available').then(available => {
    nav.hidden = available !== true;
    document.documentElement.toggleAttribute('data-desktop-launchers', !nav.hidden);
    window.dispatchEvent(new Event('cusage-desktop-support'));
  }).catch(() => {});
})();
