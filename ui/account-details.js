'use strict';

// Read only the fields Cusage recognizes. Claude's custom names and IDs stay verbatim.
function profilePlan(value) {
  if (typeof value !== 'string' || !value.trim()) return '';
  const plans = ['Free','Pro','Max','Team','Enterprise'];
  return plans.find(name => name.toLowerCase() === value.trim().toLowerCase()) || value;
}

function factList(rows) {
  const fields = rows.filter(([,value]) => typeof value === 'string' && value.trim());
  return fields.length ? `<dl class="account-facts">${fields.map(([key,value]) =>
    `<div><dt>${html(t(key))}</dt><dd>${html(value)}</dd></div>`).join('')}</dl>` : '';
}

function onOff(value) {
  return typeof value === 'boolean' ? t(value ? 'onState' : 'offState') : '';
}

// Use the same explicit currency scales as the bundled CLI. Intl defaults
// unknown currency codes to two decimals even when their unit is unspecified.
const spendingCurrencies = [
  [0,'JPY KRW VND CLP PYG XAF XOF XPF'],
  [2,'USD EUR GBP CAD AUD NZD CHF CNY HKD SGD INR BRL MXN PLN UAH SEK NOK DKK CZK'],
  [3,'BHD IQD JOD KWD LYD OMR TND'], [4,'CLF UYW'],
].map(([digits,codes]) => [digits,new Set(codes.split(' '))]);

function spendAmount(amount, currency) {
  if (!Number.isFinite(amount)) return '';
  const code = typeof currency === 'string' ? currency.toUpperCase() : '';
  const scale = spendingCurrencies.find(([,codes]) => codes.has(code))?.[0];
  const [mantissa, exponent = '0'] = String(amount).split('e');
  const fraction = (mantissa.split('.')[1] || '').length;
  const digits = Math.max(0, fraction - Number(exponent));
  if (scale === undefined || digits + scale > 20) {
    const raw = new Intl.NumberFormat(lang(),{maximumSignificantDigits:21}).format(amount);
    return t('minorUnits', {value:[raw,code].filter(Boolean).join(' ')});
  }
  return new Intl.NumberFormat(lang(), {style:'currency', currency:code, currencyDisplay:'code',
    minimumFractionDigits:scale,maximumFractionDigits:scale + digits}).format(amount / 10 ** scale);
}

function profilePreferences(p = {}) {
  if (!p) return '';
  return factList([
    ['modelName',p.model], ['effort',p.effortLevel], ['language',p.language],
    ['outputStyle',p.outputStyle], ['permissionMode',p['permissions.defaultMode']],
    ['updateChannel',p.autoUpdatesChannel], ['alwaysThinking',onOff(p.alwaysThinkingEnabled)],
    ['autoMemory',onOff(p.autoMemoryEnabled)], ['fastMode',onOff(p.fastMode)],
    ['historyRetention',Number.isFinite(p.cleanupPeriodDays) ? unit(p.cleanupPeriodDays,'day','long') : ''],
  ]);
}

function extraUsageDetails(extra, profileAt) {
  if (!extra) return '';
  const spent = spendAmount(extra.used_credits,extra.currency);
  const limit = spendAmount(extra.monthly_limit,extra.currency);
  const facts = factList([
    ['extraUsage',onOff(extra.is_enabled)], ['extraSpent',spent], ['extraCap',limit],
    ['extraUtilization',Number.isFinite(extra.utilization) ? percent(extra.utilization) : ''],
    ['currency',!spent && !limit ? extra.currency : ''],
  ]);
  const sourceTime = extra.observed_at !== profileAt ? observed({source:'code',observed_at:extra.observed_at}) : '';
  return facts ? `<div class="account-fact-group">${facts}${sourceTime}</div>` : '';
}

function profileInfo(a) {
  const d = a.details || {};
  const facts = factList([
    ['plan',profilePlan(d.subscription_type)], ['verifiedEmail',d.email || a.verified_email],
    ['organization',d.organization_name],
  ]);
  const expires = Date.parse(d.login_expires_at);
  const expiry = !Number.isFinite(expires) ? '' : /^\d{4}-\d\d-\d\d$/.test(d.login_expires_at)
    ? new Intl.DateTimeFormat(lang(), {dateStyle:'medium',timeZone:'UTC'}).format(expires)
    : stamp(expires / 1000);
  const technical = factList([
    ['orgId',d.organization_id], ['authMethod',d.auth_method === 'claude.ai' ? t('claudeAccount') : d.auth_method],
    ['apiProvider',d.api_provider === 'firstParty' ? 'Anthropic' : d.api_provider],
    ['clientVersion',d.client_version], ['loginExpiry',expiry],
    ['analytics',typeof d.analytics_disabled === 'boolean' ? onOff(!d.analytics_disabled) : ''],
    ['configDirectory',d.config_directory], ['projectsDirectory',d.projects_directory],
  ]);
  const preferences = profilePreferences(d.preferences);
  const more = technical || preferences ? `<details id="claude-profile-details" class="account-details-more" data-keep-open>
    <summary id="profile-details-toggle">${t('profileDetails')}</summary>${technical}
    ${preferences ? `<div class="account-fact-group"><h3>${t('codePreferences')}</h3>${preferences}</div>` : ''}
  </details>` : '';
  const extra = extraUsageDetails(d.extra_usage,d.observed_at);
  if (!facts && !extra && !more) return '';
  return `<section id="account-info" class="section" aria-labelledby="account-info-heading">
    <h2 id="account-info-heading" class="section-title">${t('accountDetails')}</h2>
    <div class="box account-facts-box">
      ${facts ? `<div>${facts}</div>` : ''}
      ${extra}${more}
      ${observed({source:'code',observed_at:d.observed_at})}
    </div>
  </section>`;
}

function windowDetails(w) {
  const elapsed = w.elapsed_percent_at_observation;
  const facts = factList([
    ['usedQuota',Number.isFinite(w.used_percent) ? percent(w.used_percent) : ''],
    ['elapsedAtCheck',Number.isInteger(elapsed) && usable(w) ? percent(elapsed) : ''],
    ['limitKind',w.kind], ['limitGroup',w.group], ['modelName',w.model], ['surface',w.surface],
    ['severity',severityLabel(w.severity)], ['featuredLimit',typeof w.is_active === 'boolean' ? t(w.is_active ? 'yesState' : 'noState') : ''],
  ]);
  if (!facts) return '';
  const id = html(w.key);
  return `<details class="limit-details account-details-more" id="limit-detail-${id}" data-keep-open>
    <summary id="limit-toggle-${id}">${t('limitDetails')}</summary>${facts}
  </details>`;
}

function severityLabel(severity) {
  if (['normal','warning','critical'].includes(severity)) return t('severity_' + severity);
  return severity;
}
