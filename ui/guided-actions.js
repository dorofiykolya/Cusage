'use strict';

(() => {
  const dialog = document.getElementById('lesson-dialog');
  const lessons = window.CusageLessonScenes.lessons;
  let active;

  function canTry(id) {
    if (id === 'menuBar') return !document.getElementById('menu-bar-enabled').disabled;
    return Object.hasOwn(lessons, id) && (id !== 'handoff' || !document.getElementById('open-launchers').hidden);
  }

  function tryLesson(id) {
    if (!canTry(id)) return false;
    if (id === 'connect') showPage('add', true);
    if (id === 'continue') openSyncCenter();
    if (id === 'menuBar') {
      document.getElementById('open-app-menu').click();
      document.getElementById('menu-bar-enabled').focus();
    }
    if (id === 'handoff') {
      const panel = document.getElementById('launchers');
      if (panel.hidden) document.getElementById('open-launchers').click();
      else panel.querySelector('[data-launcher-action="peers"]:enabled')?.focus();
    }
    return true;
  }

  function finish(tryIt = false) {
    if (!active) return;
    const {id, player, opener, onClose, onTry} = active;
    active = null;
    player.destroy();
    dialog.close();
    dialog.replaceChildren();
    if (tryIt) {
      if (onTry) onTry(id);
      else tryLesson(id);
    } else {
      // Polling can replace the button while the demo is open.
      const target = opener?.isConnected ? opener : [...document.querySelectorAll(`[data-lesson="${id}"]`)].find(button => button.getClientRects().length);
      if (target?.getClientRects().length) target.focus({preventScroll:true});
      onClose?.();
    }
  }

  function show(id, opener = document.activeElement, {onClose, onTry} = {}) {
    if (!Object.hasOwn(lessons, id) || active || document.querySelector('dialog[open]')) return;
    dialog.setAttribute('aria-label', CusageI18n.t(lessons[id].title));
    const player = CusageLessons.mount(dialog, id, {
      onClose:() => finish(),
      onTry:() => { if (canTry(id)) finish(true); }
    });
    active = {id, player, opener, onClose, onTry};
    dialog.showModal();
    dialog.querySelector('.lp-title').focus({preventScroll:true});
  }

  dialog.addEventListener('cancel', event => {
    event.preventDefault();
    finish();
  });
  dialog.addEventListener('close', () => { if (!dialog.open) finish(); });
  window.addEventListener('cusage-languagechange', () => {
    if (!active) return;
    dialog.setAttribute('aria-label', CusageI18n.t(lessons[active.id].title));
    active.player.translate();
  });
  document.addEventListener('click', event => {
    const button = event.target.closest?.('button[data-lesson]');
    if (button) show(button.dataset.lesson, button);
  });
  window.CusageLearning = {show, tryLesson, canTry, titleKey:id => lessons[id].title};
})();
