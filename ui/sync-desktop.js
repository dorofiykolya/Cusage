// Open the same selected account profile from Sync and from the account overview.
const CusageDesktopLibrary = (() => {
  function markup(v, accounts) {
    if (document.getElementById('open-launchers').hidden || !accounts.length) return '';
    const target = accounts.find(account => account.id === v.desktop.target) || accounts[0];
    v.desktop.target = target.id;
    const choices = accounts.map(account => `<option value="${html(account.id)}" ${account === target ? 'selected' : ''}>${html(CusageChats.accountLabel(account,v.records))}</option>`).join('');
    return `<details id="sync-desktop" ${v.desktop.expanded ? 'open' : ''}><summary>${html(t('syncDesktopTitle'))}</summary>
      <p class="muted">${html(t('syncDesktopInfo'))}</p>
      <label for="sync-desktop-account">${html(t('chatTarget'))}</label>
      <select id="sync-desktop-account" ${v.busy ? 'disabled' : ''}>${choices}</select>
      <div class="ws-launch" id="sync-desktop-launch" data-ws-section="${html(target.id)}">
        <div class="actions">${CusageWorkspaces.openButton(v.busy)}</div>${CusageWorkspaces.switchNote(target)}
      </div>
    </details>`;
  }
  return {markup};
})();
