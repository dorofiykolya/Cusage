// Apply the saved zoom as soon as the window opens. All controls share this preference.
(() => {
  const key = 'cusage-zoom';
  const levels = [80, 90, 100, 110, 125, 150, 175, 200];
  const selector = 'select[data-zoom-choice]';
  const webview = window.__TAURI__?.webview?.getCurrentWebview();
  const isMac = navigator.platform.includes('Mac');
  const normalize = value => levels.includes(Number(value)) ? Number(value) : 100;
  let percent = 100;
  try { percent = normalize(localStorage.getItem(key)); } catch { /* Use the default size. */ }

  let applying = false;
  let nativePercent = 100;
  let editedChoice = null;
  function revealChoice() {
    const choice = editedChoice;
    editedChoice = null;
    if (!choice) return;
    requestAnimationFrame(() => {
      if (choice !== document.activeElement) return;
      // A new responsive layout can move the focused picker into another scroll container.
      choice.scrollIntoView({block: 'nearest', inline: 'nearest'});
    });
  }
  async function applyZoom() {
    if (applying) return;
    if (!webview) {
      document.documentElement.style.zoom = String(percent / 100);
      revealChoice();
      return;
    }
    // Finish each native change before applying the newest choice from a rapid series.
    applying = true;
    let requested;
    do {
      requested = percent;
      try {
        await webview.setZoom(requested / 100);
        nativePercent = requested;
        document.documentElement.style.zoom = '';
      } catch {
        // If the bridge is unavailable, scale relative to the last applied native zoom.
        document.documentElement.style.zoom = String(requested / nativePercent);
      }
    } while (requested !== percent);
    applying = false;
    revealChoice();
  }

  function bindSelect(select) {
    const format = new Intl.NumberFormat(document.documentElement.lang, {style: 'percent'});
    select.replaceChildren(...levels.map(level => new Option(format.format(level / 100), String(level))));
    select.value = String(percent);
  }
  window.CusageZoom = {bindSelect};

  function setPercent(next, save, choice = null) {
    if (next === percent) return;
    percent = next;
    editedChoice = choice;
    document.querySelectorAll(selector).forEach(select => { select.value = String(next); });
    if (save) {
      try { localStorage.setItem(key, String(next)); } catch { /* Keep the choice for this window. */ }
    }
    applyZoom();
  }
  function step(direction) {
    const next = levels[levels.indexOf(percent) + direction];
    if (next !== undefined) setPercent(next, true);
  }

  applyZoom();
  const refreshLabels = () => document.querySelectorAll(selector).forEach(bindSelect);
  document.addEventListener('DOMContentLoaded', refreshLabels);
  window.addEventListener('cusage-languagechange', refreshLabels);
  document.addEventListener('change', event => {
    const choice = event.target;
    if (choice.matches?.(selector)) setPercent(normalize(choice.value), true, choice);
  });
  window.addEventListener('storage', event => {
    if (event.key === key || event.key === null) setPercent(normalize(event.newValue), false);
  });
  window.addEventListener('keydown', event => {
    const modifier = isMac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
    if (!modifier || event.altKey || event.defaultPrevented || event.isComposing) return;
    switch (event.key) {
      case '+': case '=': step(1); break;
      case '-': case '−': step(-1); break;
      case '0': setPercent(100, true); break;
      default: return;
    }
    event.preventDefault();
  });

  // A wheel notch typically reports three lines or 100 pixels. Trackpads send smaller deltas.
  const wheelStep = 100;
  let wheelDistance = 0;
  let lastWheelTime = 0;
  window.addEventListener('wheel', event => {
    if (!event.ctrlKey || event.metaKey || event.shiftKey || event.altKey || event.defaultPrevented || !event.deltaY) return;
    event.preventDefault();
    const now = performance.now();
    const direction = Math.sign(event.deltaY);
    if (now - lastWheelTime > 250 || direction !== Math.sign(wheelDistance)) wheelDistance = 0;
    lastWheelTime = now;
    if (event.deltaMode === WheelEvent.DOM_DELTA_PAGE) wheelDistance += direction * wheelStep;
    else if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) wheelDistance += event.deltaY * (wheelStep / 3);
    else wheelDistance += event.deltaY;
    if (Math.abs(wheelDistance) >= wheelStep) {
      step(-direction);
      wheelDistance %= wheelStep;
    }
  }, {passive: false});
})();
