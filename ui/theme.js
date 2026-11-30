// Run before the stylesheet loads so the first frame uses the saved palette.
(() => {
  const key = 'cusage-theme';
  const system = window.matchMedia('(prefers-color-scheme: dark)');
  const normalize = (value) => ['dark', 'light'].includes(value) ? value : 'system';
  let preference = 'system';
  try { preference = normalize(localStorage.getItem(key)); } catch { /* Use the system palette. */ }

  function apply() {
    const theme = preference === 'system' ? (system.matches ? 'dark' : 'light') : preference;
    document.documentElement.dataset.theme = theme;
    document.documentElement.dataset.themePreference = preference;
    const selector = document.getElementById('theme-choice');
    if (selector) selector.value = preference;
  }

  function syncNative() {
    const invoke = window.__TAURI__?.core?.invoke;
    if (invoke) invoke('set_theme', { mode: preference }).catch(() => {});
  }

  apply();
  system.addEventListener('change', apply);
  window.addEventListener('storage', (event) => {
    if (event.key !== key && event.key !== null) return;
    preference = normalize(event.newValue);
    apply();
    syncNative();
  });
  document.addEventListener('DOMContentLoaded', () => {
    const selector = document.getElementById('theme-choice');
    selector.value = preference;
    syncNative();
    selector.addEventListener('change', () => {
      preference = normalize(selector.value);
      apply();
      syncNative();
      try { localStorage.setItem(key, preference); } catch { /* Keep the choice for this window. */ }
    });
  });
})();
