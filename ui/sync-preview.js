// A one-time transfer keeps its catalog, destinations and review receipt separate from the schedule.
const CusageSyncPreview = (() => {
  const pageSize = 40;
  const states = {
    copied: ['previewAdd','add','+'], updated: ['previewUpdate','update','↗'],
    sidebar: ['previewSidebar','sidebar','↻'], current: ['syncNoChanges','quiet','='],
    pending: ['syncPending','quiet','…'], archived: ['syncArchived','quiet','–'],
    deleted: ['syncEventDeleted','quiet','–'], missing: ['syncEventMissing','quiet','–'],
    conflict: ['syncConflict','attention','!'], error: ['syncError','attention','!'],
    unavailable: ['chatDesktopUnavailable','attention','!'], unreported: ['catalogUnreported','attention','!']
  };
  const reasons = {active:'chatDesktopActive', missing:'chatDesktopMissing', split:'chatDesktopSplit',
    ambiguous:'chatDesktopAmbiguous', unsupported:'chatDesktopUnsupported', conflict:'syncConflict'};
  const completed = {copied:'syncCopied', updated:'syncUpdated', current:'syncCurrent'};
  const changed = row => ['copied','updated','sidebar'].includes(row.state);
  const key = row => JSON.stringify([row.id,row.target]);
  const button = (id,label,primary = false,disabled = false) =>
    `<button type="button" id="${id}" class="btn${primary ? ' primary' : ''}" ${disabled ? 'disabled' : ''}>${html(t(label))}</button>`;
  const check = condition => { if (!condition) throw new Error(t('badResponse')); };
  const text = value => typeof value === 'string' && !!value;

  function create({initialIds = [], destinations, name, active, repaint, close, applying, applied}) {
    let phase = 'choose', busy = false, stale = false, error = '', receipt = '', partial = false;
    let catalog = [], issues = [], absent = [], routes = [], query = '', limit = pageSize;
    const selected = new Set(initialIds), targets = new Set();
    const matching = () => {
      const term = query.trim().toLocaleLowerCase(lang());
      return term ? catalog.filter(c => [c.title,c.id,...c.sources.map(name)].some(value =>
        value.toLocaleLowerCase(lang()).includes(term))) : catalog;
    };
    const canReview = () => {
      const available = new Set(destinations());
      return !!selected.size && !!targets.size && [...targets].every(id => available.has(id));
    };
    const coversSelection = () => {
      const coverage = new Set(routes.map(row => JSON.stringify([row.id,row.target.replace(/^@desktop:/,'')])));
      return [...selected].every(id => [...targets].every(target => coverage.has(JSON.stringify([id,target]))));
    };
    const canApply = () => !busy && !stale && !error && !!receipt && canReview() && coversSelection() && routes.some(changed);
    const focus = id => {
      const el = document.getElementById(id);
      if (el && !document.getElementById('sync-center').hidden) el.focus();
    };
    function readIssues(data) {
      check(Array.isArray(data?.errors) && data.errors.every(e => typeof e?.source === 'string' && typeof e.detail === 'string'));
      return data.errors;
    }
    function readCatalog(data) {
      issues = readIssues(data);
      check(Array.isArray(data.chats));
      const seen = new Set(), titles = new Map();
      catalog = data.chats.map(chat => {
        check(text(chat?.id) && !seen.has(chat.id) && typeof chat.title === 'string' && Array.isArray(chat.sources) &&
          chat.sources.length && chat.sources.every(text) && (chat.unavailable == null || text(chat.unavailable)));
        seen.add(chat.id);
        const title = chat.title || chat.id;
        titles.set(title,(titles.get(title) || 0) + 1);
        return {...chat,title};
      }).sort((a,b) => (b.modified_at || 0) - (a.modified_at || 0) || a.title.localeCompare(b.title,lang()) || a.id.localeCompare(b.id));
      for (const chat of catalog) chat.duplicate = titles.get(chat.title) > 1;
      const available = new Set(catalog.filter(c => !c.unavailable).map(c => c.id));
      absent = [...selected].filter(id => !available.has(id));
      for (const id of absent) selected.delete(id);
      for (const id of targets) if (!destinations().includes(id)) targets.delete(id);
    }
    function readRoutes(data) {
      const errors = readIssues(data);
      check(Array.isArray(data.items));
      const seen = new Set();
      for (const row of data.items) {
        check(row && selected.has(row.id) && typeof row.title === 'string' && typeof row.source === 'string' &&
          text(row.target) && targets.has(row.target.replace(/^@desktop:/,'')) && text(row.state) && !seen.has(key(row)));
        seen.add(key(row));
      }
      issues = errors;
      return data.items;
    }
    async function load(review) {
      if (!active() || busy || review && !canReview()) return;
      phase = review ? 'review' : 'choose';
      busy = true; stale = false; error = receipt = ''; routes = []; issues = []; limit = pageSize;
      repaint(); focus('sync-preview-heading');
      try {
        const data = review ? await dispatch('code_chat_catalog_preview',{ids:[...selected],targets:[...targets]})
          : await dispatch('code_chat_sync_catalog',{});
        if (!active()) return;
        if (review) {
          check(text(data?.receipt));
          routes = readRoutes(data); receipt = data.receipt;
        } else readCatalog(data);
      } catch (err) {
        if (active()) error = t('failed',{error:err?.message || String(err)});
      } finally {
        busy = false;
        if (active()) repaint();
      }
    }
    async function apply() {
      if (phase !== 'review' || !active() || !canApply()) return;
      busy = true; applying(1); repaint(); focus('sync-preview-heading');
      try {
        const data = await dispatch('code_chat_catalog_apply',{ids:[...selected],targets:[...targets],receipt});
        if (!active()) return;
        receipt = '';
        if (data?.stale === true) { stale = true; return; }
        const result = readRoutes(data);
        const reported = new Set(result.map(key));
        // A missing result for a planned write must never appear as a successful transfer.
        const missing = routes.filter(row => changed(row) && !reported.has(key(row)));
        routes = [...result,...missing.map(row => ({...row,state:'unreported'}))];
        partial = !!issues.length || routes.some(row => !Object.hasOwn(completed,row.state) && !['archived','deleted'].includes(row.state));
        phase = 'result'; limit = pageSize;
        applied(data);
      } catch (err) {
        if (active()) { receipt = ''; error = t('failed',{error:err?.message || String(err)}); }
      } finally {
        applying(-1); busy = false;
        if (active()) { repaint(); focus(stale || error ? 'sync-preview-refresh' : 'sync-preview-heading'); }
      }
    }
    function choices(matches) {
      return matches.slice(0,limit).map(chat => `<li><label class="preview-choice">
        <input type="checkbox" data-preview-id="${html(chat.id)}" ${selected.has(chat.id) ? 'checked' : ''} ${chat.unavailable ? 'disabled' : ''}>
        <span title="${html(chat.id)}"><strong>${html(chat.title)}</strong>${chat.duplicate ? ' <small class="catalog-id">' + html(chat.id.slice(0,8)) + '</small>' : ''}
        <small>${html(t('catalogSources',{names:chat.sources.map(name).join(', ')}))}</small>
        ${chat.unavailable ? '<small class="catalog-issue">' + html(t(Object.hasOwn(reasons,chat.unavailable) ? reasons[chat.unavailable] : 'chatDesktopUnavailable')) + '</small>' : ''}</span>
      </label></li>`).join('') || `<li class="muted">${html(t(query.trim() ? 'chatNoMatches' : 'catalogEmpty'))}</li>`;
    }
    function controls(matches = matching()) {
      const all = document.getElementById('sync-preview-all');
      if (!all) return;
      const eligible = matches.filter(c => !c.unavailable);
      const count = eligible.filter(c => selected.has(c.id)).length;
      all.checked = !!count && count === eligible.length;
      all.indeterminate = count > 0 && count < eligible.length;
      all.disabled = !eligible.length;
      document.getElementById('sync-preview-count').textContent = t(query.trim() ? 'catalogMatchCount' : 'catalogCount',
        {n:selected.size,total:catalog.length,available:eligible.length,matches:matches.length});
      document.getElementById('sync-preview-more').hidden = matches.length <= limit;
      document.getElementById('sync-preview').disabled = !canReview();
    }
    function chooser() {
      const ids = destinations();
      return `${absent.length ? '<p class="error" role="status">' + html(t('catalogMissing',{ids:absent.join(', ')})) + '</p>' : ''}
        <div class="sync-filters"><input type="search" id="sync-preview-filter" autocomplete="off" value="${html(query)}" aria-label="${html(t('catalogSearch'))}" placeholder="${html(t('catalogSearch'))}"></div>
        <div class="preview-selection"><label><input type="checkbox" id="sync-preview-all"> ${html(t('previewSelectMatches'))}</label><span id="sync-preview-count" role="status"></span></div>
        <ul id="sync-preview-choices">${choices(matching())}</ul>${button('sync-preview-more','chatMore')}
        <fieldset class="catalog-targets"><legend id="sync-targets-heading">${html(t('catalogDestinations'))}</legend>
          ${ids.length ? `<div class="sync-accounts">${ids.map(id => `<label><input type="checkbox" data-preview-target="${html(id)}" ${targets.has(id) ? 'checked' : ''}><span>${html(name(id))}</span></label>`).join('')}</div>` :
          '<p class="muted">' + html(t('catalogNoTargets')) + '</p>'}
        </fieldset>`;
    }
    function review() {
      const result = phase === 'result';
      const chats = new Map();
      for (const row of routes) {
        if (!chats.has(row.id)) chats.set(row.id,[]);
        chats.get(row.id).push(row);
      }
      const routeRow = row => {
        const [label,tone,sign] = Object.hasOwn(states,row.state) ? states[row.state] : states.error;
        const source = row.source && row.source !== row.target
          ? `<span>${html(name(row.source))}</span><span class="preview-arrow" aria-hidden="true">→</span><span class="sr-only"> ${html(t('previewTo'))} </span>` : '';
        return `<li data-preview-route data-source="${html(row.source)}" data-target="${html(row.target)}" data-state="${html(row.state)}">
          <span class="preview-route">${source}<strong>${html(name(row.target))}</strong></span>
          <span class="preview-state" data-tone="${tone}"><b aria-hidden="true">${sign}</b>${html(t(result && Object.hasOwn(completed,row.state) ? completed[row.state] : label))}</span></li>`;
      };
      const rows = [...chats.entries()].slice(0,limit).map(([id,items]) => `<li class="preview-chat" data-preview-chat="${html(id)}">
        <h3 title="${html(id)}">${html(items[0].title || id)}</h3><ul>${items.map(routeRow).join('')}</ul></li>`).join('');
      return `<p class="muted preview-summary">${html(t('catalogReviewCount',{chats:selected.size,targets:targets.size}))}</p>
        ${!result && !coversSelection() ? '<p class="error" role="alert">' + html(t('catalogIncomplete')) + '</p>' : ''}
        ${rows ? '<ul class="preview-diff">' + rows + '</ul>' : ''}
        ${chats.size > limit ? button('sync-preview-more','chatMore') : ''}
        ${!result && routes.length > 0 && routes.every(row => row.state === 'current') ? '<p class="muted">' + html(t('syncNoChanges')) + '</p>' : ''}`;
    }
    function diagnostics(expanded) {
      if (!issues.length) return '';
      const message = issue => html([name(issue.source),issue.detail].filter(Boolean).join(' · '));
      const more = issues.slice(1);
      return `<div class="catalog-diagnostics"><p class="error">${message(issues[0])}</p>
        ${more.length ? `<details id="catalog-issues" ${expanded ? 'open' : ''}><summary>${html(t('catalogMoreIssues',{n:more.length}))}</summary>
          <ul>${more.map(issue => '<li>' + message(issue) + '</li>').join('')}</ul></details>` : ''}</div>`;
    }
    function draw() {
      const panel = document.getElementById('chat-sync-panel');
      const previous = panel.contains(document.activeElement) ? document.activeElement : null;
      const {previewId,previewTarget} = previous?.dataset || {};
      const scroll = document.getElementById('sync-preview-choices')?.scrollTop || 0;
      const targetScroll = panel.querySelector('.catalog-targets .sync-accounts')?.scrollTop || 0;
      const caret = previous?.type === 'search' ? [previous.selectionStart,previous.selectionEnd] : null;
      const choosing = phase === 'choose', result = phase === 'result', saving = busy && !!receipt;
      panel.innerHTML = `<section id="sync-preview-panel" aria-labelledby="sync-preview-heading" aria-busy="${busy}">
        <header class="preview-heading"><h2 id="sync-preview-heading" tabindex="-1">${html(t(choosing ? 'catalogTitle' : result ? 'syncResults' : 'syncPreview'))}</h2>
        ${button('sync-preview-close',result ? 'catalogDone' : 'cancel',false,saving)}</header>
        ${result ? '<p role="status" data-sync-outcome="' + (partial ? 'partial' : 'complete') + '">' + html(t(partial ? 'previewIncomplete' : 'syncFinished')) + '</p>' :
          '<p class="muted preview-intro">' + html(t(choosing ? 'catalogChooseHelp' : 'previewReviewHelp')) + '</p>'}
        ${busy ? '<p class="muted" role="status">' + html(t('chatWorking')) + '</p>' : ''}
        ${stale ? '<p role="alert" class="preview-warning">' + html(t('previewStale')) + '</p>' : ''}
        ${error ? '<p class="error" role="alert">' + html(error) + '</p>' : ''}
        ${diagnostics(panel.querySelector('#catalog-issues')?.open)}
        ${!busy && !error ? (choosing ? chooser() : review()) : ''}
        <footer class="actions preview-actions">
          ${!busy && (choosing || error || stale || !result && !coversSelection()) ? button('sync-preview-refresh',choosing ? 'chatRefresh' : 'previewRefresh',!!error || stale) : ''}
          ${!busy && !error && !stale && !result ? (choosing ? button('sync-preview','syncPreview',true,!canReview()) : button('sync-apply','previewApply',true,!canApply())) : ''}
          ${!choosing && !busy ? button('sync-preview-back',result ? 'catalogOpen' : 'previewEdit') : ''}
        </footer></section>`;
      if (choosing && !busy && !error) controls();
      const list = document.getElementById('sync-preview-choices');
      if (list) list.scrollTop = scroll;
      const targetList = panel.querySelector('.catalog-targets .sync-accounts');
      if (targetList) targetList.scrollTop = targetScroll;
      const restored = previous?.id ? document.getElementById(previous.id) : previewId ? panel.querySelector(`[data-preview-id="${CSS.escape(previewId)}"]`) :
        previewTarget ? panel.querySelector(`[data-preview-target="${CSS.escape(previewTarget)}"]`) : null;
      if (restored) {
        restored.focus({preventScroll:true});
        if (caret) restored.setSelectionRange(...caret);
      }
    }
    function click(id) {
      if (id === 'sync-preview-close' && !(busy && receipt)) { close(); return; }
      if (busy) return;
      if (id === 'sync-preview') void load(true);
      if (id === 'sync-preview-back') void load(false);
      if (id === 'sync-preview-refresh') void load(phase === 'review');
      if (id === 'sync-apply') void apply();
      if (id === 'sync-preview-more') {
        const previousLimit = limit;
        limit += pageSize;
        draw();
        const rows = phase === 'choose' ? '#sync-preview-choices > li' : '.preview-chat';
        const next = document.querySelectorAll(rows)[previousLimit];
        if (next) {
          const input = next.querySelector('input:enabled');
          if (!input) next.tabIndex = -1;
          (input || next).focus();
        }
      }
    }
    function change(el) {
      if (phase !== 'choose' || busy || el.disabled) return;
      const matches = matching();
      if (el.id === 'sync-preview-all') {
        for (const chat of matches) {
          if (!chat.unavailable) { if (el.checked) selected.add(chat.id); else selected.delete(chat.id); }
        }
        document.getElementById('sync-preview-choices').innerHTML = choices(matches);
      } else if (el.dataset.previewId) {
        if (el.checked) selected.add(el.dataset.previewId); else selected.delete(el.dataset.previewId);
      } else if (el.dataset.previewTarget) {
        if (el.checked) targets.add(el.dataset.previewTarget); else targets.delete(el.dataset.previewTarget);
      } else return;
      controls(matches);
    }
    function filter(value) {
      query = value; limit = pageSize;
      const list = document.getElementById('sync-preview-choices'), matches = matching();
      list.innerHTML = choices(matches); list.scrollTop = 0;
      controls(matches);
    }
    return {load,draw,click,change,filter};
  }
  return {create};
})();
