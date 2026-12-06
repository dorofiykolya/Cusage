// The overview uses the same local snapshots and quota readings as the sidebar.
window.CusageDashboard = (() => {
  const body = document.getElementById("dashboard-body");
  const clock = '<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="8.5"/><path d="M12 7v5l3.5 2"/></svg>';
  const chevron = '<svg class="dash-chevron" viewBox="0 0 16 16" aria-hidden="true"><path d="m6 3 5 5-5 5"/></svg>';
  let previous = "";

  function resetNote(limit, current) {
    const label = html(resetDescription(limit, current));
    const reset = limit?.reset_at;
    if (!validTime(reset) || reset <= current) return label;
    return `<time datetime="${new Date(reset * 1000).toISOString()}" title="${html(stamp(reset))}">${label}</time>`;
  }

  function reading(account, key, label, current) {
    const limit = account.windows?.find(window => window.key === key);
    const {left, status} = quotaReading(limit, current);
    const bar = left === null ? "" : `<span class="dash-track" aria-hidden="true">
      <i data-level="${quotaLevel(left)}" style="width:${left}%"></i></span>`;
    return `<span class="dash-reading"><small>${html(label)}</small>
      <span class="${left === null ? "dash-unknown" : "dash-value"}">${html(status)}</span>${bar}
      <span class="dash-reading-reset">${resetNote(limit, current)}</span></span>`;
  }

  function accountRow(account, next, current) {
    const plan = profilePlan(account.details?.subscription_type) || profilePlan(account.billing?.plan);
    const observed = lastSeen(account);
    const detail = [plan, observed ? t("lastData", {time:age(observed)}) : ""].filter(Boolean).join(" · ");
    const extra = next && next.key !== "five_hour" && next.key !== "seven_day"
      ? `<span class="dash-extra-reset">${html(limitTitle(next))} · ${resetNote(next, current)}</span>` : "";
    return `<li><button type="button" class="dash-row" data-dashboard-account="${html(account.id)}">
      <span class="dash-who"><strong>${html(account.name)}</strong>${detail ? `<small>${html(detail)}</small>` : ""}${extra}</span>
      ${reading(account, "five_hour", t("five"), current)}${reading(account, "seven_day", t("week"), current)}${chevron}
    </button></li>`;
  }

  function resetCard(next, current) {
    const reset = next?.limit.reset_at;
    const value = next ? relative(reset - current) : t("dashboardNoReset");
    const context = next ? `<span class="dash-reset-meta">${html(next.account.name)} · ${html(limitTitle(next.limit))}
      <br><time datetime="${new Date(reset * 1000).toISOString()}">${html(stamp(reset))}</time></span>` : "";
    return `<section class="dash-reset"><span class="dash-clock">${clock}</span>
      <div><h2>${html(t("dashboardNext"))}</h2><p class="${next ? "dash-reset-value" : "dash-no-reset"}">${html(value)}</p></div>
      ${context}</section>`;
  }

  function render(records) {
    const current = now();
    let nearest;
    const rows = records.map(account => {
      let next;
      for (const limit of visibleWindows(account)) {
        if (validTime(limit.reset_at) && limit.reset_at > current && (!next || limit.reset_at < next.reset_at)) next = limit;
      }
      if (next && (!nearest || next.reset_at < nearest.limit.reset_at)) nearest = {account, limit:next};
      return accountRow(account, next, current);
    });
    const markup = records.length ? `${resetCard(nearest, current)}
      <section class="dash-accounts"><h2>${html(t("dashboardRemaining"))}<span class="dash-count">${records.length.toLocaleString(lang())}</span></h2>
        <div class="dash-group"><div class="dash-column-head" aria-hidden="true">
          <span>${html(t("accounts"))}</span><span>${html(t("five"))}</span><span>${html(t("week"))}</span>
        </div><ul>${rows.join("")}</ul></div></section>` :
      `<div class="dash-empty"><p>${html(t("dashboardEmpty"))}</p>
        <button class="btn primary" type="button" data-dashboard-add>${html(t("add"))}</button></div>`;
    if (markup === previous) return;
    previous = markup;
    const active = body.contains(document.activeElement) ? document.activeElement.closest("[data-dashboard-account]") : null;
    body.innerHTML = markup;
    if (active) {
      const row = body.querySelector(`[data-dashboard-account="${CSS.escape(active.dataset.dashboardAccount)}"]`);
      (row || document.getElementById("dashboard-heading")).focus({preventScroll:true});
    }
  }
  return {render};
})();
