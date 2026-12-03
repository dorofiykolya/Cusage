// The current results describe each destination. The journal reads immutable runs and their changes.
const CusageSyncHistory = (() => {
  const events = {
    copied: ['syncAdded','ready'], updated: ['syncUpdated','ready'], current: ['syncCurrent','ready'],
    archived: ['syncEventArchived','waiting'], missing: ['syncEventMissing','waiting'],
    deleted: ['syncEventDeleted','removed'], pending: ['syncPending','waiting'],
    conflict: ['syncConflict','attention'], error: ['syncError','attention']
  };

  function create(visible, accountName) {
    let runs = [], cursor = null, expanded = null, loaded = false, reading = false, revealNext = false, error = '';
    const details = new Map();

    function route(event) {
      return [event.source, event.target !== event.source && event.target].filter(Boolean).map(accountName).join(' → ');
    }

    function changes(run, detail) {
      if (!run.event_count) return '';
      if (!detail || (detail.loading && !detail.events.length)) return '<p class="muted" role="status">' + html(t('chatWorking')) + '</p>';
      const rows = detail.events.map(event => {
        const [key,group] = events[event.state] || events.error;
        const label = t(key), path = route(event);
        const title = event.title || event.id;
        return `<li><div class="sync-row-title">${title || path ? '<strong>' + html(title || path) + '</strong>' : ''}<span class="sync-state" data-group="${group}">${html(label)}</span></div>
          ${title && path ? '<small>' + html(path) + '</small>' : ''}
          ${event.detail ? '<small class="sync-event-detail">' + html(event.detail) + '</small>' : ''}</li>`;
      }).join('');
      return `<ul class="sync-events">${rows}</ul>${detail.error ? '<p class="error" role="alert">' + html(detail.error) + '</p>' : ''}
        ${detail.next != null || detail.error ? '<button type="button" class="btn" id="sync-older-events"' + (detail.loading ? ' disabled' : '') + '>' + html(t(detail.error ? 'chatRefresh' : 'chatMore')) + '</button>' : ''}`;
    }

    function summary(run) {
      return run.event_count ? Object.entries(run.counts).filter(([,count]) => count > 0)
        .map(([state,count]) => t((events[state] || events.error)[0]) + ' · ' + count).join('　') : t('syncNoChanges');
    }

    function render() {
      const panel = document.getElementById('sync-history-view');
      if (!panel || !visible()) return;
      const focus = panel.contains(document.activeElement) ? document.activeElement.id : '';
      const rows = runs.map(run => {
        const open = expanded === run.id, time = stamp(run.finished_at || run.started_at);
        const label = '<span><strong>' + html(time) + '</strong><small>' + html(t(run.automatic ? 'syncScheduledRun' : 'syncManualRun')) + '</small></span>';
        const meta = '<span class="sync-run-counts">' + html(summary(run)) + '</span>';
        const id = 'sync-run-detail-' + run.id;
        return `<li>${run.event_count
          ? `<button id="sync-log-${run.id}" class="sync-run-summary" type="button" data-sync-run="${run.id}" aria-expanded="${open}" aria-controls="${id}">${label}${meta}<span class="sync-chevron" aria-hidden="true"></span></button>
            <div class="sync-run-detail" id="${id}" ${open ? '' : 'hidden'}>${open ? changes(run,details.get(run.id)) : ''}</div>`
          : `<div class="sync-run-summary">${label}${meta}</div>`}</li>`;
      }).join('');
      panel.innerHTML = `<ul id="sync-history-runs">${rows}</ul>
        ${!runs.length && !error ? '<p class="muted">' + html(t(loaded ? 'syncHistoryEmpty' : 'chatWorking')) + '</p>' : ''}
        ${error ? '<p class="error" role="alert">' + html(error) + '</p><button type="button" id="sync-history-retry" class="btn">' + html(t('chatRefresh')) + '</button>' : ''}
        ${cursor != null ? '<button type="button" id="sync-older-runs" class="btn"' + (reading ? ' disabled' : '') + '>' + html(t('syncOlderRuns')) + '</button>' : ''}`;
      if (focus) (document.getElementById(focus) || document.getElementById('sync-log-' + expanded) || document.getElementById('sync-history-tab'))?.focus({preventScroll:true});
    }

    async function loadEvents(id, more = false) {
      let detail = details.get(id);
      if (detail?.loading || (detail && !detail.error && !more)) return;
      if (!detail) { detail = {events:[],next:null}; details.set(id,detail); }
      detail.loading = true; detail.error = ''; render();
      try {
        const params = {run_id:id,limit:40};
        if (detail.next != null) params.before = detail.next;
        const page = await dispatch('code_chat_sync_events',params);
        if (!Array.isArray(page?.events)) throw new Error(t('badResponse'));
        detail.events.push(...page.events); detail.next = page.next_before;
      } catch (err) { detail.error = t('failed',{error:err?.message || String(err)}); }
      finally { detail.loading = false; render(); }
    }

    async function refresh(more = false, reveal = false) {
      if (!visible() || (more && cursor == null)) return;
      if (reading) { if (reveal) revealNext = true; return; }
      reading = true;
      const oldError = error;
      try {
        const params = {limit:12};
        if (more) params.before = cursor;
        const page = await dispatch('code_chat_sync_history',params);
        if (!Array.isArray(page?.runs)) throw new Error(t('badResponse'));
        const first = page.runs[0]?.id;
        const hadRuns = runs.length > 0;
        const changed = more || !loaded || oldError || first !== runs[0]?.id;
        if (more) { runs.push(...page.runs); cursor = page.next_before; }
        else if (changed) {
          const overlap = runs.findIndex(run => run.id === page.runs.at(-1)?.id);
          if (overlap < 0) { runs = page.runs; cursor = page.next_before; }
          else runs = [...page.runs, ...runs.slice(overlap + 1)];
        }
        if ((!hadRuns || reveal) && !more) expanded = page.runs[0]?.event_count ? first : null;
        loaded = true; reading = false; error = '';
        if (changed || reveal) render();
        if (expanded != null && !details.has(expanded)) await loadEvents(expanded);
      } catch (err) {
        error = t('failed',{error:err?.message || String(err)});
        reading = false;
        if (oldError !== error) render();
      } finally {
        if (revealNext) { revealNext = false; void refresh(false,true); }
      }
    }

    function click(button) {
      if (button.dataset.syncRun) {
        const id = Number(button.dataset.syncRun);
        expanded = expanded === id ? null : id;
        render();
        if (expanded != null) void loadEvents(id);
      } else if (button.id === 'sync-older-events' && expanded != null) void loadEvents(expanded,true);
      else if (button.id === 'sync-older-runs') void refresh(true);
      else if (button.id === 'sync-history-retry') void refresh();
    }
    return {render,refresh,click};
  }
  return {create};
})();
