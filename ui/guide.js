'use strict';

function pointToGuideControl(control) {
  control.focus();
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
    const color = getComputedStyle(control).getPropertyValue('--focus').trim();
    control.animate([{boxShadow:'0 0 0 3px ' + color}, {boxShadow:'0 0 0 6px transparent'}],
      {duration:520, easing:'ease-out'});
  }
}

(() => {
  const panel = $('#user-guide');
  const topicSelect = $('#guide-topic');
  const article = $('#guide-article');
  const dialog = $('#guide-image-dialog');
  const images = {
    signin: ['Account', 1068, 378], quota: ['Quota', 1068, 630],
    'launcher-setup': ['LauncherSetup', 848, 752], launchers: ['Launchers', 1068, 480],
    chats: ['DesktopChats', 1068, 332], verify: ['Verify', 1068, 524],
    workspace: ['Workspace', 1016, 322],
    'sync-catalog': ['SyncCatalog', 1040, 1104], 'sync-preview': ['SyncPreview', 1040, 846],
    'sync-setup': ['SyncSetup', 1040, 1176], 'sync-results': ['SyncResults', 1068, 554],
    'sync-history': ['SyncHistory', 1068, 634], 'sync-desktop': ['SyncDesktop', 944, 540]
  };
  // Each key places the illustration directly after the step that it demonstrates.
  const topics = {
    account: {prefix:'Account', pictures:{1:'signin'}},
    quota: {prefix:'Quota', pictures:{2:'quota'}},
    launchers: {prefix:'Launchers', mac:true, pictures:{2:'launcher-setup', 3:'launchers'}},
    desktopChats: {prefix:'DesktopChats', mac:true, pictures:{2:'chats', 3:'verify'}},
    sync: {prefix:'Sync', steps:[1,'Preview',2,3], pictures:{1:'sync-catalog', Preview:'sync-preview', 2:'sync-history', 3:'sync-results'}},
    workspace: {prefix:'Workspace', pictures:{1:'workspace'}}
  };
  let topic = 'account';
  let previousScreen;
  let previousTrigger;
  let enlarged = '';

  const label = (prefix, key) => t('guide' + prefix + key);
  const available = id => Object.hasOwn(topics, id) && (!topics[id].mac || !$('#open-launchers').hidden);
  const imagePath = id => './guide-images/' + lang() + '/' + id + '.webp';

  function figure(id) {
    const [prefix, width, height] = images[id];
    const alt = html(label(prefix, 'Alt'));
    return `<figure class="guide-figure">
      <button type="button" data-guide-zoom="${id}" aria-haspopup="dialog" aria-controls="guide-image-dialog" aria-label="${html(t('guideEnlarge'))} · ${alt}">
        <img src="${imagePath(id)}" width="${width}" height="${height}" alt="${alt}">
        <span class="guide-zoom-label"><svg class="preference-icon" viewBox="0 0 24 24" aria-hidden="true"><circle cx="10" cy="10" r="6.5"/><path d="m15 15 6 6M7 10h6m-3-3v6"/></svg>${html(t('guideEnlarge'))}</span>
      </button><figcaption>${html(label(prefix, 'Caption'))}</figcaption></figure>`;
  }

  function updateImage() {
    const [prefix, width] = images[enlarged];
    const img = $('#guide-image-full');
    img.src = imagePath(enlarged);
    img.alt = label(prefix, 'Alt');
    dialog.style.width = (width + 2) + 'px';
    $('#guide-image-caption').textContent = label(prefix, 'Caption');
  }

  function showTopic(animate = false) {
    const {prefix, pictures, steps = [1,2,3]} = topics[topic];
    topicSelect.value = topic;
    $('#guide-topic-label').textContent = label(prefix, 'Title');
    article.setAttribute('aria-label', label(prefix, 'Title'));
    article.innerHTML = `<ol class="guide-steps">${steps.map(step =>
      `<li><p>${html(label(prefix, 'Step' + step))}</p>${pictures[step] ? figure(pictures[step]) : ''}</li>`
    ).join('')}</ol>${topic === 'sync' && available('desktopChats') ? figure('sync-desktop') : ''}<p class="guide-tip">${html(label(prefix, 'Tip'))}</p>`;
    updateAction();
    if (animate && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
      article.animate([{opacity:.45, transform:'translateY(4px)'}, {opacity:1, transform:'none'}], {duration:180, easing:'ease-out'});
    }
  }

  function translate() {
    if (panel.hidden) return;
    $('#guide-zoom-keys').textContent = t('guideZoomKeys', {
      menu:t('menuLabel'), appearance:t('appearance'), zoom:t('interfaceZoom'),
      key:navigator.platform.includes('Mac') ? '⌘' : 'Ctrl'
    });
    if (!available(topic)) topic = 'account';
    topicSelect.replaceChildren(...Object.keys(topics).filter(available).map(id =>
      new Option(label(topics[id].prefix, 'Title'), id)));
    $('#trail').innerHTML = `Cusage <span aria-hidden="true">/</span> ${html(t('guideTitle'))}`;
    showTopic();
    if (dialog.open) updateImage();
  }

  document.addEventListener('click', event => {
    const trigger = event.target.closest?.('#open-user-guide, [data-open-guide]');
    if (!trigger || trigger.disabled) return;
    const requested = trigger.dataset.openGuide;
    if (requested && !available(requested)) return;
    if (panel.hidden) {
      previousScreen = document.querySelector('#workspace > section:not([hidden])')?.id || 'content';
      previousTrigger = requested;
      openUtility('user-guide');
    }
    if (requested) topic = requested;
    translate();
    const scroller = workspaceScroller();
    scroller.scrollTop = pageStart(scroller);
    $('#guide-title').focus({preventScroll:true});
  });

  $('#guide-back').addEventListener('click', () => {
    if (previousScreen === 'launchers') {
      openUtility('launchers');
      CusageLaunchers.refreshView();
    }
    else if (previousScreen === 'sync-center') openSyncCenter();
    else if (previousScreen === 'cli-help') openCliGuide();
    else if (previousScreen === 'app-menu') backToAppMenu($('#open-user-guide'));
    else showPage(page);
    const source = document.getElementById(previousScreen);
    const trigger = previousTrigger && source?.querySelector(`[data-open-guide="${previousTrigger}"]`);
    (trigger || (previousScreen === 'app-menu' ? $('#open-user-guide') : $('#open-app-menu'))).focus({preventScroll:true});
  });

  const needsAccount = () => topic !== 'account' && topic !== 'launchers' && topic !== 'sync' && !signIn.confirmed(getAccount());
  function updateAction() {
    const button = $('#guide-go');
    const title = needsAccount() ? t('guideConnectAction') : label(topics[topic].prefix, 'Action');
    if (button.textContent !== title) button.textContent = title;
  }
  $('#guide-go').addEventListener('click', () => {
    if (topic === 'sync') { openSyncCenter(); return; }
    if (topic === 'launchers') { $('#open-launchers').click(); return; }
    if (topic === 'account' || needsAccount()) {
      showPage(topic === 'account' || !getAccount() ? 'add' : 'overview', true);
      const login = $('#content [data-auth="start"]');
      if (login) pointToGuideControl(login);
      return;
    }
    const destination = {quota:'overview', desktopChats:'chats', workspace:'settings'};
    showPage(destination[topic]);
    if (topic === 'desktopChats') { void CusageChats.focusDesktopSearch(); return; }
    const target = topic === 'workspace' ? $('#workspace-directory') : $('#content h1');
    if (target) pointToGuideControl(target);
  });
  window.CusageGuide = {updateAction, translate};

  topicSelect.addEventListener('change', () => {
    if (!available(topicSelect.value)) return;
    topic = topicSelect.value;
    showTopic(true);
  });
  article.addEventListener('click', event => {
    const button = event.target.closest('[data-guide-zoom]');
    if (!button) return;
    enlarged = button.dataset.guideZoom;
    updateImage();
    dialog.showModal();
    $('#guide-image-scroll').scrollTo(0, 0);
  });
  dialog.addEventListener('close', () => {
    if (dialog.open) return;
    if (!panel.hidden) article.querySelector(`[data-guide-zoom="${enlarged}"]`)?.focus({preventScroll:true});
    enlarged = '';
  });
  window.addEventListener('cusage-languagechange', translate);
  window.addEventListener('cusage-desktop-support', translate);
})();
