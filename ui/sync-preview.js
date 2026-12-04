// Keep session identifiers and the native review receipt together until confirmation.
const CusageSyncPreview = (() => {
  const pageSize = 40;
  const states = {
    copied: ['previewAdd','add','+'], updated: ['previewUpdate','update','↗'],
    sidebar: ['previewSidebar','sidebar','↻'], current: ['syncNoChanges','quiet','='],
    pending: ['syncPending','quiet','…'], archived: ['syncArchived','quiet','–'],
    deleted: ['syncEventDeleted','quiet','–'], missing: ['syncEventMissing','quiet','–'],
    conflict: ['syncConflict','attention','!'], error: ['syncError','attention','!']
  };
  const changed = row => ['copied','updated','sidebar'].includes(row.state);
  const button = (id,key,primary = false,disabled = false) =>
    `<button type="button" id="${id}" class="btn${primary ? ' primary' : ''}" ${disabled ? 'disabled' : ''}>${html(t(key))}</button>`;

  function create({initialIds = [], group, automatic, draftAutomatic, saveGroup, name, active, repaint, close, applying, applied}) {
    let phase = 'choose', loading = false, saving = false, stale = false, error = '', saveError = '';
    let receipt = '', chats = [], issues = [], unavailable = [], query = '', limit = pageSize;
    const selected = new Set(initialIds);
    const heading = () => phase === 'choose' ? 'previewChoose' : 'syncPreview';
    const matching = () => {
      const term = query.trim().toLocaleLowerCase(lang());
      return term ? chats.filter(c => [c.title,c.id].some(s => s.toLocaleLowerCase(lang()).includes(term))) : chats;
    };
    const canApply = () => !saving && !loading && !stale && !error && receipt && chats.some(chat => chat.rows.some(changed))
      && chats.length === selected.size && chats.every(chat => selected.has(chat.id));
    const focus = id => {
      const element = document.getElementById(id);
      if (element && !document.getElementById('sync-center').hidden) element.focus();
    };
    function read(data) {
      if (!data || typeof data.receipt !== 'string' || !data.receipt || !Array.isArray(data.items) || !Array.isArray(data.errors))
        throw new Error(t('badResponse'));
      const groups = new Map();
      for (const row of data.items) {
        if (!row || !['id','source','target','state','title'].every(key => typeof row[key] === 'string') || !row.id ||
            phase === 'review' && !selected.has(row.id)) throw new Error(t('badResponse'));
        if (!groups.has(row.id)) groups.set(row.id,{id:row.id,title:row.title || row.id,rows:[]});
        groups.get(row.id).rows.push(row);
      }
      for (const issue of data.errors) {
        if (typeof issue?.source !== 'string' || typeof issue.detail !== 'string') throw new Error(t('badResponse'));
      }
      chats = [...groups.values()].sort((a,b) => a.title.localeCompare(b.title,lang()) || a.id.localeCompare(b.id));
      if (phase === 'choose') {
        unavailable = [...selected].filter(id => !groups.has(id));
        for (const id of unavailable) selected.delete(id);
      }
      const counts = new Map();
      for (const chat of chats) counts.set(chat.title,(counts.get(chat.title) || 0) + 1);
      for (const chat of chats) chat.duplicateTitle = counts.get(chat.title) > 1;
      issues = data.errors;
      receipt = data.receipt;
    }
    async function load(toReview) {
      if (!active() || loading || saving || toReview && !selected.size) return;
      phase = toReview ? 'review' : 'choose';
      loading = true; stale = false; error = saveError = ''; receipt = ''; chats = []; issues = []; unavailable = []; limit = pageSize;
      repaint();
      focus('sync-preview-heading');
      try {
        const params = toReview ? {ids:[...selected]} : {};
        if (group) params.group = group;
        const data = await dispatch('code_chat_sync_preview',params);
        if (active()) read(data);
      } catch (err) {
        if (active()) error = t('failed',{error:err?.message || String(err)});
      } finally {
        loading = false;
        if (active()) repaint();
      }
    }
    async function saveReviewedGroup() {
      if (!group || phase !== 'review' || !canApply() || !active()) return;
      saving = true; saveError = ''; applying(1); repaint();
      try {
        await saveGroup();
        group = undefined;
      } catch (err) {
        saveError = t('failed',{error:err?.message || String(err)});
      } finally {
        applying(-1); saving = false;
      }
      if (!active()) return;
      if (!group) await load(true);
      else { repaint(); focus('sync-preview-save-group'); }
    }
    async function apply() {
      if (group || phase !== 'review' || !canApply() || !active()) return;
      saving = true; applying(1); repaint();
      try {
        const result = await dispatch('code_chat_sync_apply_preview',{ids:[...selected],receipt});
        if (!active()) return;
        if (result?.stale === true) { stale = true; receipt = ''; }
        else applied(result,selected,chats.flatMap(chat => chat.rows.filter(changed)));
      } catch (err) {
        if (active()) { receipt = ''; error = t('failed',{error:err?.message || String(err)}); }
      } finally {
        applying(-1); saving = false;
        if (active()) { repaint(); focus('sync-preview-refresh'); }
      }
    }
    function choices() {
      const matches = matching();
      return matches.slice(0,limit).map(chat => `<li><label class="preview-choice">
        <input type="checkbox" data-preview-id="${html(chat.id)}" ${selected.has(chat.id) ? 'checked' : ''}>
        <span title="${html(chat.id)}"><strong>${html(chat.title)}</strong><small>${html([...new Set(chat.rows.map(row => name(row.source)).filter(Boolean))].join(', '))}${chat.duplicateTitle ? ' · ' + html(chat.id.slice(0,8)) : ''}</small></span>
      </label></li>`).join('') || `<li class="muted">${html(t(query ? 'chatNoMatches' : 'syncEmpty'))}</li>`;
    }
    function filterControls() {
      const matches = matching();
      const all = document.getElementById('sync-preview-all');
      if (!all) return;
      const count = matches.reduce((n,chat) => n + Number(selected.has(chat.id)),0);
      all.checked = count > 0 && count === matches.length;
      all.indeterminate = count > 0 && count < matches.length;
      all.disabled = !matches.length;
      document.getElementById('sync-preview-count').textContent = t('chatCount',{n:selected.size});
      document.getElementById('sync-preview-more').hidden = matches.length <= limit;
      document.getElementById('sync-preview').disabled = !selected.size;
    }
    function chooser() {
      return `${unavailable.length ? '<p class="error" role="status">' + html(t('previewMissing',{ids:unavailable.join(', ')})) + '</p>' : ''}
        <div class="sync-filters"><input type="search" id="sync-preview-filter" autocomplete="off" value="${html(query)}" aria-label="${html(t('chatFilter'))}" placeholder="${html(t('chatFilter'))}"></div>
        <div class="preview-selection"><label><input type="checkbox" id="sync-preview-all"> ${html(t('previewSelectMatches'))}</label><span id="sync-preview-count" role="status"></span></div>
        <ul id="sync-preview-choices">${choices()}</ul>
        ${button('sync-preview-more','chatMore')}`;
    }
    function review() {
      const found = new Set(chats.map(chat => chat.id));
      const missing = [...selected].filter(id => !found.has(id));
      const routeRow = row => {
        const [label,tone,sign] = Object.hasOwn(states,row.state) ? states[row.state] : states.error;
        const source = row.source && row.source !== row.target
          ? `<span>${html(name(row.source))}</span><span class="preview-arrow" aria-hidden="true">→</span><span class="sr-only"> ${html(t('previewTo'))} </span>` : '';
        return `<li data-preview-route data-source="${html(row.source)}" data-target="${html(row.target)}" data-state="${html(row.state)}">
          <span class="preview-route">${source}<strong>${html(name(row.target))}</strong></span>
          <span class="preview-state" data-tone="${tone}"><b aria-hidden="true">${sign}</b>${html(t(label))}</span></li>`;
      };
      const rows = chats.slice(0,limit).map(chat => `<li class="preview-chat" data-preview-chat="${html(chat.id)}">
        <h3 title="${html(chat.id)}">${html(chat.title)}</h3><ul>${chat.rows.map(routeRow).join('')}</ul></li>`).join('');
      return `<p class="muted preview-summary">${html(t('chatCount',{n:selected.size}))}</p>
        ${missing.length ? '<p class="error" role="alert">' + html(t('previewMissing',{ids:missing.join(', ')})) + '</p>' : ''}
        ${rows ? `<ul class="preview-diff">${rows}</ul>` : ''}
        ${chats.length > limit ? button('sync-preview-more','chatMore') : ''}
        ${chats.length && chats.every(chat => chat.rows.every(row => row.state === 'current')) ? `<p class="muted">${html(t('syncNoChanges'))}</p>` : ''}`;
    }
    function draw() {
      const panel = document.getElementById('chat-sync-panel');
      const previous = panel.contains(document.activeElement) ? document.activeElement : null;
      const id = previous?.id, chatId = previous?.dataset.previewId;
      const scroll = document.getElementById('sync-preview-choices')?.scrollTop ?? 0;
      const caret = previous?.type === 'search' ? [previous.selectionStart,previous.selectionEnd] : null;
      const choosing = phase === 'choose';
      const warning = stale ? `<p role="alert" class="preview-warning">${html(t('previewStale'))}</p>` : '';
      panel.innerHTML = `<section id="sync-preview-panel" aria-labelledby="sync-preview-heading">
        <header class="preview-heading"><h2 id="sync-preview-heading" tabindex="-1">${html(t(heading()))}</h2>
        ${button('sync-preview-close','cancel',false,saving)}</header>
        <p class="muted preview-intro">${html(t(choosing ? 'previewChooseHelp' : group ? 'previewSaveHelp' : 'previewReviewHelp'))}</p>
        ${group && !choosing && draftAutomatic ? '<p class="muted preview-schedule">' + html(t('previewDraftSchedule')) + '</p>' :
          automatic() ? '<p class="muted preview-schedule">' + html(t('previewScheduled')) + '</p>' : ''}
        ${loading ? '<p class="muted" role="status">' + html(t('chatWorking')) + '</p>' : ''}
        ${warning}${error || saveError ? '<p class="error" role="alert">' + html(error || saveError) + '</p>' : ''}
        ${issues.map(e => '<p class="error">' + html([name(e.source),e.detail].filter(Boolean).join(' · ')) + '</p>').join('')}
        ${!loading && (receipt || stale || chats.length) ? (choosing ? chooser() : review()) : ''}
        <footer class="actions preview-actions">
          ${!loading && (error || stale) ? button('sync-preview-refresh','previewRefresh',true) : ''}
          ${!loading && !error && !stale ? (choosing ? button('sync-preview','syncPreview',true,!selected.size) :
            button(group ? 'sync-preview-save-group' : 'sync-apply',saving ? 'chatWorking' : group ? 'previewSaveSettings' : 'previewApply',true,!canApply())) : ''}
          ${!choosing && !loading ? button('sync-preview-back','previewEdit',false,saving) : ''}
        </footer></section>`;
      if (choosing && receipt) filterControls();
      const list = document.getElementById('sync-preview-choices');
      if (list) list.scrollTop = scroll;
      const restored = id ? document.getElementById(id) : chatId && panel.querySelector(`[data-preview-id="${CSS.escape(chatId)}"]`);
      if (restored && previous) {
        restored.focus({preventScroll:true});
        if (caret) restored.setSelectionRange(...caret);
      }
    }
    function click(id) {
      if (saving) return;
      if (id === 'sync-preview-close') close();
      if (id === 'sync-preview') void load(true);
      if (id === 'sync-preview-back') void load(false);
      if (id === 'sync-preview-refresh') void load(phase === 'review');
      if (id === 'sync-preview-save-group') void saveReviewedGroup();
      if (id === 'sync-apply') void apply();
      if (id === 'sync-preview-more') { limit += pageSize; draw(); }
    }
    function change(el) {
      if (phase !== 'choose' || loading || saving) return;
      if (el.id === 'sync-preview-all') {
        for (const chat of matching()) {
          if (el.checked) selected.add(chat.id); else selected.delete(chat.id);
        }
        document.getElementById('sync-preview-choices').innerHTML = choices();
      } else if (el.dataset.previewId) {
        if (el.checked) selected.add(el.dataset.previewId); else selected.delete(el.dataset.previewId);
      } else return;
      filterControls();
    }
    function filter(value) {
      query = value; limit = pageSize;
      const list = document.getElementById('sync-preview-choices');
      list.innerHTML = choices(); list.scrollTop = 0;
      filterControls();
    }
    return {load,draw,click,change,filter};
  }
  return {create};
})();
