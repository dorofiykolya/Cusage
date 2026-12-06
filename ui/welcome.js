// Each version is the first stable release with this user-facing capability.
(() => {
  const releases = [
    {version:'0.14.5', detail:'welcomeReleaseRefreshAll', destination:'dashboard', focus:'refresh-all-usage'},
    {version:'0.14.4', detail:'welcomeReleaseAccountReset', destination:'dashboard'},
    {version:'0.14.3', detail:'welcomeReleaseAccountList', destination:'dashboard', focus:'search'},
    {version:'0.14.1', detail:'welcomeReleaseZoom', destination:'menu', focus:'zoom-choice'},
    {version:'0.14.0', detail:'welcomeReleaseDashboard', destination:'dashboard'},
    {version:'0.13.0', detail:'welcomeReleaseMenuBar', lesson:'menuBar', requiresMenuBar:true},
    {version:'0.12.1', detail:'welcomeReleaseCatalog', lesson:'continue'},
    {version:'0.11.4', detail:'welcomeReleaseDraftPreview', lesson:'continue'},
    {version:'0.11.3', detail:'welcomeReleaseMenu', destination:'menu'},
    {version:'0.11.2', detail:'welcomeReleaseLanguage', destination:'intro', focus:'language'},
    {version:'0.11.0', detail:'welcomeReleaseTours', lesson:'handoff', destination:'intro'},
    {version:'0.10.0', detail:'welcomeReleasePreview', lesson:'continue'},
    {version:'0.8.0', detail:'welcomeReleaseFinder', lesson:'continue'},
    {version:'0.7.0', detail:'welcomeReleaseSidebar', lesson:'continue'},
    {version:'0.6.0', detail:'welcomeReleaseHistory', lesson:'continue'},
    {version:'0.4.0', detail:'welcomeReleaseLaunchers', lesson:'handoff'},
    {version:'0.2.0', detail:'welcomeReleaseLibrary', lesson:'continue'}
  ];
  const introLessons = {
    connect: {description:'welcomeConnectHint', path:'M12 5v14m-7-7h14'},
    continue: {description:'welcomeContinueHint', path:'M5 7h12l-3-3m3 3-3 3M19 17H7l3-3m-3 3 3 3'},
    handoff: {description:'welcomeHandoffHint', path:'M3 5h12v8H8l-3 3v-3H3z M12 17h4l3 3v-3h2V9h-3'}
  };
  const t = (key, params) => window.CusageI18n.t(key, params);
  let visit = null;
  let request = null;
  let userActed = false;
  let dialog;
  let mode;
  let opener;
  let player;
  let lessonId;
  // language.js writes this on DOMContentLoaded, including on a fresh GUI launch.
  let priorGui = false;
  try { priorGui = !!localStorage.getItem('cusage-language'); } catch {}

  for (const event of ['pointerdown', 'keydown']) {
    document.addEventListener(event, () => { userActed = true; }, {capture:true, once:true});
  }

  function comparedToRelease(version, release) {
    // The catalog contains stable releases; a prerelease precedes its matching tag.
    const [main, pre] = version.split('+')[0].split('-');
    const parts = main.split('.').map(Number);
    const target = release.split('.').map(Number);
    for (let i = 0; i < 3; i++) {
      if (parts[i] !== target[i]) return parts[i] - target[i];
    }
    return pre ? -1 : 0;
  }

  function highlights() {
    const installed = visit?.version || releases[0].version;
    return releases.filter(({version}) => {
      const current = comparedToRelease(installed, version);
      return visit?.previousVersion ? current >= 0 && comparedToRelease(visit.previousVersion, version) < 0 : current === 0;
    });
  }

  function element(tag, className, label) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (label) node.textContent = label;
    return node;
  }

  function icon(path) {
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('aria-hidden', 'true');
    svg.setAttribute('focusable', 'false');
    const line = document.createElementNS(ns, 'path');
    line.setAttribute('d', path);
    svg.append(line);
    return svg;
  }

  function button(label, action, css = 'btn') {
    const control = element('button', css, label);
    control.type = 'button';
    control.addEventListener('click', action);
    return control;
  }

  function ensureDialog() {
    if (dialog) return;
    dialog = element('dialog', 'welcome-dialog');
    dialog.id = 'welcome-dialog';
    dialog.addEventListener('cancel', event => { event.preventDefault(); close(); });
    document.body.append(dialog);
  }

  function clearPlayer() {
    player?.destroy();
    player = null;
    lessonId = null;
    dialog.classList.remove('welcome-playing');
  }

  function close(restoreFocus = true) {
    clearPlayer();
    dialog.close();
    if (restoreFocus) {
      const target = opener?.isConnected && opener !== document.body && opener.getClientRects().length ? opener :
        document.querySelector('#dashboard:not([hidden]) #dashboard-heading, #content:not([hidden]) h1') || document.querySelector('#search');
      target?.focus({preventScroll:true});
    }
  }

  function tryLesson(id) {
    close(false);
    window.CusageLearning.tryLesson(id);
  }

  function watch(id, sourceKey) {
    clearPlayer();
    lessonId = id;
    dialog.classList.add('welcome-playing');
    dialog.removeAttribute('aria-labelledby');
    dialog.setAttribute('aria-label', t(window.CusageLearning.titleKey(id)));
    const stage = element('div', 'welcome-player');
    dialog.replaceChildren(stage, languageError());
    player = window.CusageLessons.mount(stage, id, {
      onClose: () => close(), onBack: () => render(sourceKey), onTry: () => tryLesson(id)
    });
  }

  function languageChoice() {
    const label = element('label', 'welcome-language');
    const settings = document.getElementById('language-choice');
    const select = settings.cloneNode(true);
    select.id = 'welcome-language-choice';
    label.htmlFor = select.id;
    select.dataset.welcomeKey = 'language';
    select.value = window.CusageI18n.language;
    label.title = t('language');
    label.append(settings.closest('label').querySelector('svg').cloneNode(true), select);
    return label;
  }

  function languageError() {
    const alert = element('p', 'error');
    alert.dataset.languageError = '';
    alert.setAttribute('role', 'alert');
    alert.hidden = true;
    return alert;
  }

  function introChoices() {
    const choices = element('div', 'welcome-choices');
    for (const [id, item] of Object.entries(introLessons)) {
      const row = button('', () => watch(id, id), 'welcome-choice');
      row.dataset.welcomeKey = id;
      const copy = element('span', 'welcome-choice-copy');
      copy.append(element('strong', '', t(window.CusageLearning.titleKey(id))), element('span', '', t(item.description)));
      row.append(icon(item.path), copy, icon('m9 6 6 6-6 6'));
      choices.append(row);
    }
    return choices;
  }

  function newsList() {
    const list = element('ul', 'welcome-releases');
    for (const entry of highlights()) {
      if (entry.requiresMenuBar && !window.CusageLearning.canTry('menuBar')) continue;
      const key = 'demo-' + entry.version;
      const item = element('li');
      item.append(element('span', 'welcome-version', entry.version), element('p', '', t(entry.detail, {dashboard:t('dashboardHome')})));
      const actions = element('div', 'welcome-actions');
      if (entry.lesson) {
        const demo = button(t('welcomeDemo'), () => watch(entry.lesson, key));
        demo.dataset.welcomeKey = key;
        actions.append(demo);
      }
      if (entry.destination === 'intro') {
        actions.append(button(t('welcomeTry'), () => {
          mode = 'intro';
          render(entry.focus);
        }, 'btn primary'));
      } else if (entry.destination === 'menu' || entry.destination === 'dashboard') {
        const launch = button(t('welcomeTry'), () => {
          close(false);
          document.getElementById(entry.destination === 'dashboard' ? 'open-dashboard' : 'open-app-menu').click();
          if (entry.focus) document.getElementById(entry.focus).focus();
        }, 'btn primary');
        launch.dataset.welcomeKey = 'try-' + entry.version;
        actions.append(launch);
      } else {
        const launch = button(t('welcomeTry'), () => tryLesson(entry.lesson), 'btn primary');
        launch.dataset.welcomeTry = entry.lesson;
        launch.hidden = !window.CusageLearning.canTry(entry.lesson);
        actions.append(launch);
      }
      item.append(actions);
      list.append(item);
    }
    if (list.children.length) return list;
    return element('p', 'welcome-empty', t('welcomeNoTours'));
  }

  function render(focusKey) {
    clearPlayer();
    dialog.removeAttribute('aria-label');
    dialog.setAttribute('aria-labelledby', 'welcome-title');
    const body = element('div', 'welcome-body');
    const header = element('header', 'welcome-header');
    const title = element('h2', '', t(mode === 'intro' ? 'welcomeTitle' : 'welcomeNews'));
    title.id = 'welcome-title';
    title.tabIndex = -1;
    const params = {version:visit?.version || releases[0].version, previous:visit?.previousVersion};
    const subtitle = mode === 'intro' ? 'welcomeIntroHint' : params.previous ? 'welcomeRange' : 'welcomeVersion';
    const top = element('div', 'welcome-heading-row');
    top.append(title, languageChoice());
    header.append(top, element('p', '', t(subtitle, params)), languageError());
    body.append(header, mode === 'intro' ? introChoices() : newsList());
    const footer = element('footer', 'welcome-footer');
    footer.append(element('p', '', t('welcomeReopen')),
      button(t(mode === 'intro' ? 'welcomeSkip' : 'welcomeDone'), () => close()));
    dialog.replaceChildren(body, footer);
    const controls = Array.from(dialog.querySelectorAll('[data-welcome-key]'));
    const focusTarget = controls.find(node => node.dataset.welcomeKey === focusKey) || title;
    if (dialog.open) focusTarget.focus({preventScroll:true});
  }

  async function open(nextMode, from) {
    if (nextMode !== 'intro' && nextMode !== 'news') return;
    const entries = nextMode === 'news' ? highlights() : [];
    if (entries.some(entry => entry.requiresMenuBar)) {
      const available = await loadMenuBarPreference();
      // Skip the automatic overview when this release only adds a macOS feature.
      if (!from && !available && entries.every(entry => entry.requiresMenuBar)) return;
    }
    const signingIn = typeof signIn !== 'undefined' && signIn.activeTarget !== undefined;
    if (!from && (userActed || signingIn || document.querySelector('dialog[open]'))) return;
    ensureDialog();
    mode = nextMode;
    opener = from || document.activeElement;
    render();
    if (!dialog.open) dialog.showModal();
    dialog.querySelector('h2')?.focus({preventScroll:true});
  }

  async function start() {
    const invoke = window.__TAURI__?.core?.invoke;
    if (visit || request || !invoke) return;
    try {
      request = invoke('welcome_status', {priorGui});
      const result = await request;
      if (!result?.version) return;
      visit = result;
      if (result.presentation) await open(result.presentation);
    } catch {
      // Account operations stay available if optional release metadata cannot be read.
    } finally {
      request = null;
    }
  }

  document.addEventListener('click', event => {
    const control = event.target.closest?.('[data-open-welcome]');
    if (control) open(control.dataset.openWelcome, control);
  });
  window.addEventListener('cusage-desktop-support', () => {
    for (const control of dialog?.querySelectorAll('[data-welcome-try]') || []) {
      control.hidden = !window.CusageLearning.canTry(control.dataset.welcomeTry);
    }
  });
  window.addEventListener('cusage-languagechange', () => {
    if (!dialog?.open) return;
    if (player) {
      dialog.setAttribute('aria-label', t(window.CusageLearning.titleKey(lessonId)));
      player.translate();
    } else {
      render(document.activeElement?.dataset.welcomeKey);
    }
  });
  window.CusageWelcome = {start, open, label: type => t(type === 'news' ? 'welcomeNews' : 'welcomeHome')};
})();
