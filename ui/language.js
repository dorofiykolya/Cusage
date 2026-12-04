// Apply the last displayed language immediately. The native preference is shared with the CLI.
(() => {
  const codes = Object.keys(window.CusageLocales);
  const primary = value => String(value || '').toLowerCase().split(/[-_]/)[0];
  const key = 'cusage-language';
  let lang = (navigator.languages || [navigator.language]).map(primary).find(l => codes.includes(l)) || 'en';
  try { const saved = localStorage.getItem(key); if (codes.includes(saved)) lang = saved; } catch {}
  document.documentElement.lang = lang;
  let savedLanguage = lang;
  let revision = 0;
  let writes = Promise.resolve();

  function t(id, params = {}) {
    const text = window.CusageLocales[lang][id] ?? window.CusageLocales.en[id] ?? id;
    return text.replace(/\{(\w+)\}/g, (match, name) => params[name] ?? match);
  }
  window.CusageI18n = { t, get language() { return lang; } };
  function cache(next) {
    try { localStorage.setItem(key, next); } catch {}
  }
  function apply(next) {
    if (!codes.includes(next)) return;
    lang = document.documentElement.lang = next;
    document.title = t('title');
    for (const node of document.querySelectorAll('[data-i18n]')) node.textContent=t(node.dataset.i18n);
    for (const attr of ['aria-label','title','placeholder']) {
      for (const node of document.querySelectorAll('[data-tr-' + attr + ']')) node.setAttribute(attr, t(node.getAttribute('data-tr-' + attr)));
    }
    for (const selector of document.querySelectorAll('select[data-language-choice]')) selector.value = lang;
    window.dispatchEvent(new Event('cusage-languagechange'));
  }
  document.addEventListener('change', event => {
    const selector = event.target;
    if (!selector.matches?.('select[data-language-choice]') || !codes.includes(selector.value)) return;
    const next = selector.value;
    const choice = ++revision;
    // Apply the choice before a lesson can open. Save rapid keyboard selections in order.
    apply(next);
    writes = writes.then(async () => {
      try {
        const invoke = window.__TAURI__?.core?.invoke;
        if (invoke) await invoke('dispatch', {action:'set_language', params:{language:next}});
        savedLanguage = next;
        cache(next);
      } catch (error) {
        if (choice !== revision) return;
        apply(savedLanguage);
        const alert = document.querySelector('#welcome-dialog[open] [data-language-error]') || document.querySelector('#error');
        alert.textContent = t('failed', {error:String(error)});
        alert.hidden = false;
      }
    });
  }, true);
  document.addEventListener('DOMContentLoaded', async () => {
    const invoke = window.__TAURI__?.core?.invoke;
    cache(lang);
    apply(lang);
    if (invoke) {
      try {
        const saved = await invoke('dispatch', {action:'get_language', params:{}});
        if (!revision && codes.includes(saved)) {
          savedLanguage = saved;
          if (saved !== lang) { cache(saved); apply(saved); }
        }
      } catch { /* The interface can still use its cached preference offline. */ }
    }
  });
})();
