// Explicit refreshes cover the whole account list, including filtered-out profiles.
window.CusageBulkUsage = (() => {
  const button = document.getElementById('refresh-all-usage');
  const status = document.getElementById('usage-refresh-status');
  let items = [];
  let clearTimer;

  const waiting = item => item.state === 'pending' || item.state === 'browser';
  const pending = id => items.some(item => item.id === id && waiting(item));

  function renderStatus() {
    const busy = items.some(waiting);
    button.disabled = !loaded || !accounts.length;
    button.setAttribute('aria-busy', String(busy));
    button.setAttribute('aria-disabled', String(busy || button.disabled));
    const messages = [];
    if (items.length) {
      const done = items.filter(item => !waiting(item)).length;
      if (busy) messages.push(t('refreshAllProgress',{done,total:items.length}));
      else messages.push(t('refreshAllDone',{count:items.filter(item => item.state === 'updated').length}));
      for (const [state,key] of [['browser','refreshAllBrowserPending'],['failed','refreshAllFailed'],
        ['skipped','refreshAllSkipped'],['expired','refreshAllBrowserExpired']]) {
        const names = items.filter(item => item.state === state).map(item => item.name);
        if (names.length) messages.push(t(key,{names:names.join(', ')}));
      }
    }
    const message = messages.join('\n');
    if (status.textContent !== message) status.textContent = message;
    status.tabIndex = status.scrollHeight > status.clientHeight + 1 ? 0 : -1;
    if (items.length && items.every(item => item.state === 'updated') && !clearTimer) {
      clearTimer = setTimeout(() => { items = []; clearTimer = null; renderStatus(); }, 6000);
    }
  }

  async function updateItem(item) {
    const account = accounts.find(a => a.id === item.id);
    if (!account) return 'skipped';
    if (account.code_paired && await readUsage(item.id)) return 'updated';
    if (!account.browser_paired) return account.code_paired ? 'failed' : 'skipped';
    const reply = await dispatch('browser_request_refresh', {id:item.id});
    if (reply?.id !== item.id || !reply.request_id || !['queued','running'].includes(reply.status)) return 'failed';
    item.request_id = reply.request_id;
    item.requestedAt = now();
    return 'browser';
  }

  async function start() {
    if (!loaded || !accounts.length || items.some(waiting)) return;
    clearTimeout(clearTimer);
    clearTimer = null;
    items = accounts.map(({id,name,code_paired,browser_paired}) => ({
      id, name, state:code_paired || browser_paired ? 'pending' : 'skipped'
    }));
    const queue = items.filter(waiting);
    // Hand requests to the extension before starting the slower Claude Code processes.
    const codeIds = new Set(accounts.filter(a => a.code_paired).map(a => a.id));
    queue.sort((a,b) => Number(codeIds.has(a.id)) - Number(codeIds.has(b.id)));
    render();
    async function worker() {
      while (queue.length) {
        const item = queue.shift();
        try { item.state = await updateItem(item); }
        catch { item.state = 'failed'; }
        render();
      }
    }
    await Promise.all(Array.from({length:Math.min(2, queue.length)}, worker));
  }

  async function pollBrowser() {
    const requests = items.filter(item => item.state === 'browser');
    if (!requests.length) return;
    let replies;
    try {
      replies = await dispatch('browser_refresh_status', {
        requests:requests.map(({id,request_id}) => ({id,request_id}))
      });
    } catch {
      // Retry transient native reads while the five-minute browser request is still valid.
      for (const item of requests) {
        if (now() - item.requestedAt >= 300) item.state = 'failed';
      }
      return;
    }
    for (const item of requests) {
      const result = Array.isArray(replies) && replies.find(r => r.id === item.id && r.request_id === item.request_id);
      if (result && ['updated','failed','expired'].includes(result.status)) item.state = result.status;
      else if (!result || !['queued','running'].includes(result.status)) item.state = 'failed';
    }
  }

  button.addEventListener('click', start);
  return {render:renderStatus, pending, pollBrowser};
})();
