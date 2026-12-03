// Open the same selected account profile from Sync and from the account overview.
const CusageDesktopLibrary = (() => {
  function finderLabel(finder) {
    return [t('syncFinder'), finder?.email].filter(Boolean).join(' · ');
  }
  function pending(v) {
    if (!v.status.finder?.available) return '';
    const changes = v.status.pending_restarts || [];
    const rows = changes.map(({target,pending_count,migration}) => {
      const finder = target === '@finder';
      const record = finder ? {id:target,name:finderLabel(v.status.finder)} : v.records.find(a => a.id === target);
      if (!record || !Number.isInteger(pending_count) || pending_count < 0 || (!pending_count && !migration)) return '';
      const name = finder ? record.name : CusageChats.accountLabel(record,v.records);
      return `<li data-ws-section="${html(target)}" id="sync-restart-${html(target)}" ${finder ? 'data-finder-name="' + html(name) + '"' : ''}>
        <div class="sync-pending-row"><span><strong>${html(name)}</strong>
        ${pending_count ? '<small>' + html(t('syncSidebarCount',{n:pending_count})) + '</small>' : ''}
        ${migration ? '<small>' + html(t('syncFinderMigration')) + '</small>' : ''}</span>
        <button type="button" class="btn" id="sync-review-${html(target)}" data-ws-action="open" aria-label="${html(t('syncReviewRestart') + ' · ' + name)}" ${v.busy ? 'disabled' : ''}>${html(t('syncReviewRestart'))}</button></div>
        ${CusageWorkspaces.switchNote(record)}</li>`;
    }).join('');
    return rows ? `<section id="sync-pending" aria-labelledby="sync-pending-title"><h3 id="sync-pending-title">${html(t('syncPendingWindows'))}</h3>
      <ul>${rows}</ul></section>` : '';
  }
  function markup(v, accounts) {
    if (document.getElementById('open-launchers').hidden) return '';
    const profiles = accounts.map(account => ({account, name:CusageChats.accountLabel(account,v.records)}));
    if (v.status.finder?.available && v.status.finder.enabled) {
      const name = finderLabel(v.status.finder);
      profiles.push({account:{id:'@finder',name},name});
    }
    if (!profiles.length) return '';
    const {account:target,name} = profiles.find(p => p.account.id === v.desktop.target) || profiles[0];
    v.desktop.target = target.id;
    const choices = profiles.map(p => `<option value="${html(p.account.id)}" ${p.account === target ? 'selected' : ''}>${html(p.name)}</option>`).join('');
    return `<details id="sync-desktop" ${v.desktop.expanded ? 'open' : ''}><summary>${html(t('syncDesktopTitle'))}</summary>
      <p class="muted">${html(t('syncDesktopInfo'))}</p>
      <label for="sync-desktop-account">${html(t('chatTarget'))}</label>
      <select id="sync-desktop-account" ${v.busy ? 'disabled' : ''}>${choices}</select>
      <div class="ws-launch" id="sync-desktop-launch" data-ws-section="${html(target.id)}" ${target.id === '@finder' ? 'data-finder-name="' + html(name) + '"' : ''}>
        <div class="actions">${CusageWorkspaces.openButton(v.busy)}</div>${CusageWorkspaces.switchNote(target)}
      </div>
    </details>`;
  }
  return {markup,pending};
})();
