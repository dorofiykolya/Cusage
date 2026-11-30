// Apply the last displayed language immediately. The native preference is shared with the CLI.
(() => {
  const codes = Object.keys(window.CusageLocales);
  const primary = value => String(value || '').toLowerCase().split(/[-_]/)[0];
  const key = 'cusage-language';
  let lang = (navigator.languages || [navigator.language]).map(primary).find(l => codes.includes(l)) || 'en';
  try { const saved = localStorage.getItem(key); if (codes.includes(saved)) lang = saved; } catch {}
  document.documentElement.lang = lang;

  function t(id, params = {}) {
    const text = window.CusageLocales[lang][id] ?? window.CusageLocales.en[id] ?? id;
    return text.replace(/\{(\w+)\}/g, (match, name) => params[name] ?? match);
  }
  window.CusageI18n = { t, get language() { return lang; } };
  function apply(next) {
    if (!codes.includes(next)) return;
    lang = document.documentElement.lang = next;
    try { localStorage.setItem(key, next); } catch {}
    document.title = t('title');
    for (const node of document.querySelectorAll('[data-i18n]')) node.textContent=t(node.dataset.i18n);
    for (const attr of ['aria-label','title','placeholder']) {
      for (const node of document.querySelectorAll('[data-tr-' + attr + ']')) node.setAttribute(attr, t(node.getAttribute('data-tr-' + attr)));
    }
    const selector = document.querySelector('#language-choice');
    if (selector) selector.value = lang;
    window.dispatchEvent(new Event('cusage-languagechange'));
  }
  document.addEventListener('DOMContentLoaded', async () => {
    const selector = document.querySelector('#language-choice');
    const invoke = window.__TAURI__?.core?.invoke;
    let changed = false;
    apply(lang);
    selector.addEventListener('change', async () => {
      changed = true;
      const next = selector.value;
      selector.disabled = true;
      try {
        if (invoke) await invoke('dispatch', {action:'set_language', params:{language:next}});
        apply(next);
      } catch (error) {
        selector.value = lang;
        const alert = document.querySelector('#error');
        alert.textContent = t('failed', {error:String(error)});
        alert.hidden = false;
      } finally { selector.disabled = false; }
    });
    if (invoke) {
      try {
        const saved = await invoke('dispatch', {action:'get_language', params:{}});
        if (!changed && saved !== lang) apply(saved);
      } catch { /* The interface can still use its cached preference offline. */ }
    }
  });
})();
