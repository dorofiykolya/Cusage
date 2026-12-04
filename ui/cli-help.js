'use strict';

(() => {
  const panel = $('#cli-help');
  const guide = $('#cli-guide');
  const feedback = $('#cli-feedback');
  const openButton = $('#open-cli-help');
  let lastFocus = null;
  let accountKey = '';
  let loading = false;
  let feedbackTimer;
  let feedbackKey = '';
  let feedbackDetail = '';
  let view = 0;
  let enabling = null;
  let info = null;

  function messages() {
    const language = document.documentElement.lang.toLowerCase().split('-')[0];
    return CusageHelpLocales[language] || CusageHelpLocales.uk;
  }

  function format(pattern, values) {
    return pattern.replace(/\{(\w+)\}/g, (_, key) => values[key]);
  }

  function announce(key, detail = '') {
    clearTimeout(feedbackTimer);
    feedbackKey = key;
    feedbackDetail = detail;
    const text = [messages()[key], detail].filter(Boolean).join(' ');
    if (feedback.textContent !== text) feedback.textContent = text;
    if (key === 'copied') feedbackTimer = setTimeout(() => announce(''), 2500);
  }

  function keepReadingPosition(change) {
    // Translated rows may wrap differently. Keep the visible command in place.
    const scroller = workspaceScroller();
    const top = scroller === document.scrollingElement ? 0 : scroller.getBoundingClientRect().top;
    const visible = element => {
      const bounds = element.getBoundingClientRect();
      return bounds.bottom > top && bounds.top < top + scroller.clientHeight;
    };
    const focus = document.activeElement;
    const anchor = scroller.scrollTop > 0 && (
      panel.contains(focus) && visible(focus) ? focus :
        [...panel.querySelectorAll('summary, .cli-example, .cli-start, .cli-access')].find(visible));
    const before = anchor && anchor.getBoundingClientRect().top;
    change();
    if (anchor && anchor.isConnected) scroller.scrollTop += anchor.getBoundingClientRect().top - before;
  }

  function translateLabels() {
    const t = messages();
    $('#cli-link-label').textContent = t.title;
    $('#cli-title').textContent = t.title;
    const intro = panel.querySelector('.cli-intro');
    if (intro.innerHTML !== t.intro) intro.innerHTML = t.intro;
    if (!panel.hidden) $('#trail').innerHTML = `Cusage <span aria-hidden="true">/</span> ${html(t.title)}`;
  }

  function commandRow(label, command) {
    const t = messages();
    return `<div class="cli-example"><p>${html(label)}</p><div class="cli-command"><code tabindex="0">${html(command)}</code><button type="button" class="cli-copy" data-copy aria-label="${html(format(t.copyAria, { label }))}">${html(t.copy)}</button></div></div>`;
  }

  function section(title, contents) {
    return `<details class="cli-group"><summary>${html(title)}</summary><div class="cli-group-body">${contents}</div></details>`;
  }

  function accessPanel(data) {
    const t = messages();
    const configured = data.enabled || data.on_path;
    const explanation = configured ? (data.on_path ? t.onPath : t.enabled) : t[data.setup_kind] || t.unsupported;
    const paths = !configured && data.setup_kind === 'profile' && Array.isArray(data.setup_paths)
      ? data.setup_paths.map((path) => `<code class="cli-file">${html(path)}</code>`).join('') : '';
    return `<section class="cli-access" aria-labelledby="cli-access-title"><h2 id="cli-access-title">${t.short}</h2>
      <p class="muted">${html(explanation)}</p>${paths}
      ${!configured && data.can_enable ? `<button type="button" id="enable-cli" class="btn" ${enabling ? 'disabled' : ''}>${html(t.enable)}</button>` : ''}
    </section>`;
  }

  function guideMarkup(data) {
    const t = messages();
    const a = getAccount();
    // Stored IDs from Cusage contain only shell-safe ASCII. New accounts use the documented example.
    const selected = a && /^[a-zA-Z0-9][a-zA-Z0-9_-]*$/.test(a.id);
    const id = selected ? a.id : 'work';
    const cmd = (args) => `${data.command} ${args}`;
    const accountNote = selected ? format(t.selected, { name: html(a.name), id: html(id) }) : t.sample;
    const shell = data.shell ? ` (${html(data.shell)})` : '';
    const accounts = [
      `<p class="muted">${accountNote}</p>`,
      commandRow(t.show, cmd(`show ${id}`)),
      commandRow(t.refreshUsage, cmd(`refresh ${id}`)),
      commandRow(t.openAccount, cmd(`open ${id}`)),
      ...($('#open-launchers').hidden ? [] : [
        commandRow(window.CusageI18n.t('bindTitle'), cmd(`desktop bind-window ${id}`)),
      ]),
      commandRow(window.CusageI18n.t('switchRestartOption'), cmd(`open ${id} --restart-if-needed`)),
      commandRow(t.openWeb, cmd(`open ${id} --web`)),
      commandRow(t.openEditor, cmd(`open ${id} --vscode`)),
      commandRow(t.watch, cmd(`watch ${id} --interval 5`)),
      `<p class="muted">${t.stop}</p>`,
      commandRow(t.json, cmd(`show ${id} --json`)),
      commandRow(t.add, cmd('add Work')),
      commandRow(t.rename, cmd(`rename ${id} "Work 2"`)),
      commandRow(t.remove, cmd(`remove ${id}`)),
    ].join('');
    const sources = [
      commandRow(t.browserSetup, cmd('browser setup')),
      commandRow(t.browserPath, cmd('browser path')),
      `<p class="muted">${html(t.sourceNote)}</p>`,
      commandRow(t.login, cmd(`code login ${id}`)),
      commandRow(t.run, cmd(`code run ${id}`)),
      commandRow(t.saveWorkspace, cmd(`code workspace ${id} .`)),
      commandRow(t.showWorkspace, cmd(`code workspace ${id}`)),
      commandRow(t.clearWorkspace, cmd(`code workspace ${id} --clear`)),
    ].join('');
    return `<section class="cli-start"><h2>${html(t.first)}</h2>
      <p class="muted">${format(t.paste, { shell })}</p>
      <div class="cli-command cli-first"><code tabindex="0">${html(cmd('list'))}</code><button type="button" class="cli-copy" data-copy aria-label="${html(t.copyList)}">${html(t.copy)}</button></div>
    </section>
    <div id="cli-access">${accessPanel(data)}</div>
    ${section(t.examples, accounts)}
    ${section(t.chatHelp, [
      commandRow(window.CusageI18n.t('catalogTitle'), cmd('chats code sync catalog')),
      commandRow(window.CusageI18n.t('syncPreview'), cmd(`chats code sync transfer CHAT_ID --to ${id}`)),
      commandRow(window.CusageI18n.t('previewApply'), cmd(`chats code sync transfer CHAT_ID --to ${id} --confirm RECEIPT`)),
      commandRow(window.CusageI18n.t('catalogSchedule'), cmd(`chats code sync configure ${id} DESTINATION_ID --automatic`)),
      commandRow(window.CusageI18n.t('syncSelectAccounts'), cmd('chats code sync configure --all --automatic')),
      ...($('#open-launchers').hidden ? [] : [
        commandRow(window.CusageI18n.t('syncFinder'), cmd(`chats code sync configure ${id} --include-finder --automatic`)),
        commandRow(window.CusageI18n.t('syncOpenFinder'), cmd('chats code sync open-finder')),
      ]),
      commandRow(window.CusageI18n.t('syncAll'), cmd('chats code sync run')),
      commandRow(window.CusageI18n.t('syncHistory'), cmd('chats code sync history')),
      commandRow(window.CusageI18n.t('syncResults'), cmd('chats code sync status')),
      commandRow(t.desktopList, cmd(`chats code desktop list ${id}`)),
      commandRow(t.desktopContinue, cmd(`chats code desktop continue ${id} DESTINATION_ID DESKTOP_SESSION_ID`)),
      `<p class="muted">${html(t.desktopSteps)}</p>`,
      commandRow(t.discoverSessions, cmd('chats code discover')),
      `<p class="muted">${html(t.sessionIds)}</p>`,
      commandRow(t.importSession, cmd(`chats code import ${id} SESSION_ID`)),
      commandRow(t.listSessions, cmd(`chats code list ${id}`)),
      commandRow(t.continueSession, cmd(`chats code continue ${id} DESTINATION_ID SESSION_ID`)),
      commandRow(t.listChats, cmd(`chats list ${id}`)),
      commandRow(t.help, cmd('chats --help')),
    ].join(''))}
    ${section(t.sources, sources)}
    ${section(window.CusageI18n.t('launcherGuide'), [
      `<p class="muted">${html(window.CusageI18n.t('launcherGuideInfo'))}</p>`,
      commandRow(window.CusageI18n.t('launcherGuideList'),cmd('desktop list')),
      commandRow(window.CusageI18n.t('launcherGuideAdd'),cmd('desktop add Work')),
      commandRow(window.CusageI18n.t('launcherGuideOpen'),cmd('desktop open Work')),
      commandRow(window.CusageI18n.t('launcherPeers'),cmd('desktop peers')),
      commandRow(t.help,cmd('desktop --help')),
    ].join(''))}
    ${section(t.more, [
      commandRow(t.path, data.path),
      commandRow(t.help, cmd('--help')),
      ...(data.path_command ? [commandRow(t.temporary, data.path_command)] : []),
    ].join(''))}`;
  }

  function translateGuide() {
    if (!info) {
      const loading = guide.querySelector('[data-locating]');
      if (loading) loading.textContent = messages().locating;
      const retry = guide.querySelector('[data-retry]');
      if (retry) retry.textContent = messages().retry;
      return;
    }
    // Update labels and account-specific examples in place to preserve disclosures and focus.
    const translated = document.createElement('template');
    translated.innerHTML = guideMarkup(info);
    const labels = 'h2, summary, .cli-command code, .cli-group-body > p, .cli-start > p, .cli-access > p, .cli-example > p, .cli-copy, #enable-cli';
    const source = translated.content.querySelectorAll(labels);
    guide.querySelectorAll(labels).forEach((element, i) => {
      const next = source[i];
      if (element.innerHTML !== next.innerHTML) element.innerHTML = next.innerHTML;
      if (next.hasAttribute('aria-label')) element.setAttribute('aria-label', next.getAttribute('aria-label'));
    });
  }

  function activeAccountKey() {
    const a = getAccount();
    return JSON.stringify([a?.id, a?.name]);
  }

  async function loadGuide() {
    if (loading || enabling) return;
    loading = true;
    const current = ++view;
    const previous = info;
    if (!previous) {
      announce('');
      if (guide.contains(document.activeElement)) $('#cli-title').focus({preventScroll:true});
      guide.innerHTML = `<p class="muted cli-start" role="status" data-locating>${html(messages().locating)}</p>`;
    }
    try {
      const data = await dispatch('cli_info');
      if (current !== view) return;
      info = data;
      if (!previous) {
        accountKey = activeAccountKey();
        guide.innerHTML = guideMarkup(info);
      } else if (accessPanel(previous) !== accessPanel(data)) {
        // PATH may have been configured outside the app since the last visit.
        const access = $('#cli-access');
        const movedFocus = !panel.hidden && access.contains(document.activeElement);
        access.innerHTML = accessPanel(data);
        if (movedFocus) {
          const title = $('#cli-access-title');
          title.tabIndex = -1;
          title.focus({preventScroll:true});
        }
      }
    } catch (error) {
      if (current !== view) return;
      info = null;
      guide.innerHTML = `<div class="error cli-start" role="alert">${html(error?.message || error)}</div><button class="btn" type="button" data-retry>${html(messages().retry)}</button>`;
    } finally { loading = false; }
  }

  async function copyCode(control) {
    const current = view;
    const code = control.closest('.cli-command').querySelector('code');
    try {
      await navigator.clipboard.writeText(code.textContent);
      if (current === view && !panel.hidden) announce('copied');
    } catch {
      if (current !== view || panel.hidden || !code.isConnected) return;
      // Some WebViews only permit copying an explicit selection.
      const range = document.createRange();
      range.selectNodeContents(code);
      const selection = window.getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      let copied = false;
      try { copied = document.execCommand('copy'); } catch { /* Keep the text selected. */ }
      announce(copied ? 'copied' : 'selectCopy');
    }
  }

  panel.addEventListener('focusin', event => { lastFocus = event.target; });
  window.CusageCliGuide = {
    open() {
      translateLabels();
      this.refresh();
      if (feedbackKey === 'copied' || feedbackKey === 'selectCopy') announce('');
      loadGuide();
      const target = lastFocus?.isConnected && lastFocus.getClientRects().length ? lastFocus : $('#cli-title');
      target.focus({preventScroll:true});
    },
    refresh() {
      const next = activeAccountKey();
      if (!info || next === accountKey) return;
      accountKey = next;
      keepReadingPosition(translateGuide);
    },
  };
  openButton.addEventListener('click', openCliGuide);
  window.addEventListener('cusage-desktop-support', () => { if (info && !panel.hidden) keepReadingPosition(translateGuide); });
  translateLabels();
  window.addEventListener('cusage-languagechange', () => {
    const translate = () => {
      translateLabels();
      translateGuide();
      announce(feedbackKey, feedbackDetail);
    };
    if (panel.hidden) translate();
    else keepReadingPosition(translate);
  });
  guide.addEventListener('click', async (event) => {
    const control = event.target.closest('button');
    if (!control) return;
    control.focus({preventScroll:true});
    if (control.hasAttribute('data-copy')) { await copyCode(control); return; }
    if (control.hasAttribute('data-retry')) { await loadGuide(); return; }
    if (control.id !== 'enable-cli' || enabling) return;
    control.setAttribute('aria-disabled', 'true');
    const current = ++view;
    announce('enabling');
    enabling = dispatch('enable_cli');
    try {
      const data = await enabling;
      if (current === view) {
        const replaceFocus = !panel.hidden && document.activeElement === control;
        const replaceAccess = () => {
          info = data;
          $('#cli-access').innerHTML = accessPanel(info);
          announce('enabled');
        };
        if (panel.hidden) replaceAccess();
        else keepReadingPosition(replaceAccess);
        if (replaceFocus) {
          $('#cli-access-title').tabIndex = -1;
          $('#cli-access-title').focus({preventScroll:true});
        }
      }
    } catch (error) {
      if (current === view) {
        announce('enableError', String(error?.message || error));
        const retry = $('#enable-cli');
        if (retry) retry.removeAttribute('aria-disabled');
      }
    } finally { enabling = null; }
  });
})();
