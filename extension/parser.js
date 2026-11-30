// Runs in Chromium's isolated world, solely on the two official settings pages.
(() => {
  const emailPattern = /[A-Z0-9._%+\-]+@[A-Z0-9.\-]+\.[A-Z]{2,}/gi;
  const compact = value => String(value || "").replace(/\s+/g, " ").trim();
  const rendered = n => n instanceof Element && n.getClientRects().length > 0 &&
    getComputedStyle(n).visibility === "visible" && !n.closest('[hidden],[aria-hidden="true"]');
  const lines = n => (n?.innerText || "").split(/\n/).map(compact).filter(Boolean);
  const singleEmail = s => {
    const emails = new Set((s.match(emailPattern) || []).map(v => v.toLowerCase()));
    return emails.size === 1 ? [...emails][0] : null;
  };
  const hint = n => [n.innerText, n.getAttribute("aria-label"), n.title].filter(Boolean).join(" ");
  const pause = ms => new Promise(resolve => setTimeout(resolve, ms));

  async function accountEmail() {
    const selectors = [
      '[data-testid="user-menu-button"]', '[data-testid="account-menu-button"]',
      '[data-testid="user-menu-trigger"]', '[data-testid="profile-menu-trigger"]',
      'button[aria-label="Profile" i]', 'button[aria-label="Account" i]',
      '[aria-label^="Signed in as " i]', '[aria-label^="Logged in as " i]',
      'button[aria-label*="account menu" i]', 'button[aria-label*="user menu" i]',
      'button[aria-label*="profile menu" i]', 'button[aria-label*="account switcher" i]'
    ];
    const buttons = [...document.querySelectorAll(selectors.join(","))].filter(rendered);
    const headerEmail = singleEmail(buttons.map(hint).join(" "));
    // Open only the explicitly identified account menu. Never interact with its items.
    const button = buttons.find(n => n.matches('button,[role="button"]'));
    if (!button) return headerEmail;
    const hasMenu = button.hasAttribute("aria-haspopup") || button.hasAttribute("aria-controls") ||
      button.hasAttribute("aria-expanded") || button.hasAttribute("data-state");
    if (!hasMenu && (headerEmail || !/menu|switcher/i.test([button.getAttribute("aria-label"),button.dataset.testid].join(" ")))) return headerEmail;
    const openedHere = button.getAttribute("aria-expanded") !== "true" &&
      button.getAttribute("data-state") !== "open";
    if (openedHere) button.click();
    let openMenu;
    try {
      for (let attempt = 0; attempt < 5; attempt++) {
        if (attempt) await pause(120);
        const controlled = document.getElementById(button.getAttribute("aria-controls") || "");
        let menu = controlled && rendered(controlled) ? controlled : undefined;
        if (!menu && (button.getAttribute("aria-expanded") === "true" || button.getAttribute("data-state") === "open")) {
          const menus = [...document.querySelectorAll('[role="menu"]')].filter(rendered);
          if (menus.length === 1) menu = menus[0];
        }
        if (!menu && openedHere && attempt === 1) {
          // Some accessible menu triggers respond to ArrowDown instead of click.
          button.dispatchEvent(new KeyboardEvent("keydown",{key:"ArrowDown",code:"ArrowDown",bubbles:true,cancelable:true}));
        }
        if (!menu) continue;
        openMenu = menu;
        const checked = [...menu.querySelectorAll('[aria-current="true"],[role="menuitemradio"][aria-checked="true"],[data-testid="current-account"]')].filter(rendered);
        const accountRows = [...menu.querySelectorAll('[role="menuitemradio"],[role="option"],[data-testid*="workspace-item"],[data-testid*="organization-item"]')].filter(rendered);
        const switcher = accountRows.length > 1 || lines(menu).some(line =>
          /^(?:personal(?: (?:account|workspace))?|switch (?:workspace|organization)s?)$/i.test(line));
        if (switcher && !(checked.length === 1 && lines(checked[0]).some(line =>
          /^personal(?: (?:account|workspace))?$/i.test(line)))) return "ambiguous_workspace";
        if (checked.length === 1) {
          const email = singleEmail(hint(checked[0]));
          if (email) return email;
        }
        if (headerEmail) return headerEmail;
        // A switcher can list alternate accounts. An email that only appears in an action
        // cannot identify the active account. Accept an unambiguous, displayed menu header.
        const only = singleEmail(menu.innerText);
        if (!only) return null;
        const walker = document.createTreeWalker(menu,NodeFilter.SHOW_TEXT);
        while (walker.nextNode()) {
          const parent = walker.currentNode.parentElement;
          if (rendered(parent) && singleEmail(walker.currentNode.textContent) === only &&
            !parent.closest('button,a,input,[role^="menuitem"],[role="option"]')) return only;
        }
        return null;
      }
    } finally {
      const stillOpen = () => button.isConnected &&
        (button.getAttribute("aria-expanded") === "true" || button.getAttribute("data-state") === "open");
      if (openedHere && stillOpen()) {
        openMenu?.dispatchEvent(new KeyboardEvent("keydown",{key:"Escape",code:"Escape",bubbles:true,cancelable:true}));
        await pause(25);
        if (stillOpen()) button.click();
        await pause(25);
      }
    }
    return null;
  }

  function labels(scope) {
    return [...scope.querySelectorAll('h1,h2,h3,h4,h5,legend,p,span,strong,b,div,dt,label')]
      .filter(n => rendered(n) && compact(n.innerText).length <= 85 &&
        ![...n.children].some(child => rendered(child) && compact(child.innerText) === compact(n.innerText)));
  }

  function isoSeconds(value) {
    if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}/.test(value || "")) return undefined;
    const ms = Date.parse(value);
    return Number.isFinite(ms) ? Math.floor(ms / 1000) : undefined;
  }

  function timeFromText(text, now, windowKey) {
    const relative = text.match(/\bin\s+((?:\d+\s*(?:days?|d|hours?|hrs?|h|minutes?|mins?|m)(?:[,\s]+|$))+)/i);
    if (relative) {
      let seconds = 0;
      for (const part of relative[1].matchAll(/(\d+)\s*(d(?:ays?)?|h(?:ours?|rs?)?|m(?:inutes?|ins?)?)/gi)) {
        seconds += Number(part[1]) * ({d:86400,h:3600,m:60})[part[2][0].toLowerCase()];
      }
      return Math.floor(now / 1000) + seconds;
    }
    const rawIso = text.match(/\d{4}-\d{2}-\d{2}T\d{2}:\d{2}[^\s,]*/);
    if (rawIso) return isoSeconds(rawIso[0]);
    // Keep dates without a year/time, or ambiguous date formats, as the original display text.
    let date = text.match(/\b(?:Jan(?:uary)?|Feb(?:ruary)?|Mar(?:ch)?|Apr(?:il)?|May|Jun(?:e)?|Jul(?:y)?|Aug(?:ust)?|Sep(?:tember)?|Oct(?:ober)?|Nov(?:ember)?|Dec(?:ember)?)\s+\d{1,2},?\s+20\d{2}(?:\s+(?:at\s+)?\d{1,2}:\d{2}(?:\s*[AP]M)?(?:\s+(?:UTC|GMT))?)/i);
    if (date) {
      const ms = Date.parse(date[0].replace(/\bat\s+/i, ""));
      if (Number.isFinite(ms)) return Math.floor(ms / 1000);
    }
    if (windowKey) {
      const clock = text.match(/\bresets?\s+(?:(?:on|at)\s+)?(?:(mon(?:day)?|tue(?:sday)?|wed(?:nesday)?|thu(?:rsday)?|fri(?:day)?|sat(?:urday)?|sun(?:day)?|today|tomorrow)[,\s]+(?:at\s+)?)?(\d{1,2}):(\d{2})\s*(am|pm)?(?:\s+\(?([a-z_/+:0-9-]+)\)?)?\s*$/i);
      if (!clock) return undefined;
      const [,day,hour,minute,meridiem,zone] = clock;
      const localZone = Intl.DateTimeFormat().resolvedOptions().timeZone;
      const localShort = new Intl.DateTimeFormat("en",{timeZoneName:"short"}).formatToParts(now).find(p => p.type === "timeZoneName")?.value;
      const utc = zone && /^(UTC|GMT|Z)$/i.test(zone);
      if (zone && !utc && ![localZone,localShort].some(z => z?.toLowerCase() === zone.toLowerCase())) return undefined;
      let hours = Number(hour);
      if (+minute > 59 || (meridiem ? hours < 1 || hours > 12 : hours > 23)) return undefined;
      if (meridiem) hours = hours % 12 + (meridiem.toLowerCase() === "pm" ? 12 : 0);
      const target = new Date(now);
      const weekday = utc ? target.getUTCDay() : target.getDay();
      const named = ["sun","mon","tue","wed","thu","fri","sat"].indexOf(day?.toLowerCase().slice(0,3));
      if (!day && windowKey !== "five_hour") return undefined;
      const plus = named >= 0 ? (named - weekday + 7) % 7 : Number(day?.toLowerCase() === "tomorrow");
      if (utc) { target.setUTCDate(target.getUTCDate() + plus); target.setUTCHours(hours,+minute,0,0); }
      else { target.setDate(target.getDate() + plus); target.setHours(hours,+minute,0,0); }
      if (+target < now) {
        if (day?.toLowerCase() === "today") return undefined;
        const next = named >= 0 ? 7 : 1;
        if (utc) target.setUTCDate(target.getUTCDate() + next);
        else target.setDate(target.getDate() + next);
      }
      return Math.floor(target / 1000);
    }
    return undefined;
  }

  function percentage(n) {
    const content = compact(n.innerText);
    const percentages = [...content.matchAll(/(\d+(?:[.,]\d+)?)\s*%\s*(used|remaining|left)?/gi)];
    if (percentages.length !== 1) {
      if (percentages.length) return undefined;
      const bars = [...n.querySelectorAll('[role="progressbar"][aria-valuenow],progress[value]')].filter(rendered);
      if (bars.length !== 1) return undefined;
      const bar = bars[0], isProgress = bar.tagName === "PROGRESS";
      const max = isProgress ? bar.max : Number(bar.getAttribute("aria-valuemax") ?? 100);
      const min = isProgress ? 0 : Number(bar.getAttribute("aria-valuemin") ?? 0);
      const val = isProgress ? bar.value : Number(bar.getAttribute("aria-valuenow"));
      if (!(max > min && min <= val && val <= max)) return undefined;
      const p = (val - min) / (max - min) * 100;
      return /remaining|left/i.test(hint(bar)) ? 100 - p : p;
    }
    const p = Number(percentages[0][1].replace(",", "."));
    return (p <= 100) ? (/remaining|left/i.test(percentages[0][2] || "") ? 100 - p : p) : undefined;
  }

  function windowKey(label) {
    if (/^(current session|five[- ]hour(?: (?:session )?limit)?|5[- ]hour(?: (?:session )?limit)?)$/i.test(label)) return "five_hour";
    if (/^(all models|weekly limits?\s*\(all models\)|all[- ]model(?: weekly)? limit)$/i.test(label)) return "seven_day";
    const model = label.match(/^(?:weekly(?: limit)?\s*[-–(]?\s*)?(?:all\s+)?(Fable|Opus|Sonnet|Haiku)(?:\s+(?:models?|only|limit))?\)?$/i);
    return model ? "seven_day_" + model[1].toLowerCase() : undefined;
  }

  function parseUsage(root, now) {
    const anchors = labels(root);
    const recognized = anchors.filter(n => windowKey(compact(n.innerText)));
    if (!recognized.some(n => windowKey(compact(n.innerText)) === "seven_day")) {
      const fallback = anchors.find(n => /^weekly limit[s]?$/i.test(compact(n.innerText)));
      if (fallback) recognized.push(fallback);
    }
    const windows = [];
    for (const label of recognized) {
      const title = compact(label.innerText);
      const key = windowKey(title) || "seven_day";
      if (windows.some(w => w.key === key)) continue;
      let row = label;
      while (row && row !== root && !recognized.some(other => other !== label && row.contains(other))) {
        const used = percentage(row);
        if (used !== undefined) {
          // A percentage may share a small wrapper with the title but not the reset text.
          let shell = row;
          while (shell.parentElement && shell.parentElement !== root &&
            !recognized.some(other => other !== label && shell.parentElement.contains(other)) &&
            compact(shell.parentElement.innerText).length < 380 &&
            percentage(shell.parentElement) === used) shell = shell.parentElement;
          const reset = lines(shell).find(s => /\bresets?\s+(in|on|at|today|tomorrow|Mon|Tue|Wed|Thu|Fri|Sat|Sun|\d{1,2}:)/i.test(s));
          const stamp = [...shell.querySelectorAll('time[datetime]')].filter(rendered);
          const resetAt = (reset && stamp.length === 1 ? isoSeconds(stamp[0].dateTime) : undefined) ??
            (reset ? timeFromText(reset, now, key) : undefined);
          windows.push({key, label:title, used_percent:used, ...(reset ? {reset_text:reset.slice(0,140)} : {}),
            ...(resetAt !== undefined ? {reset_at:resetAt} : {})});
          break;
        }
        row = row.parentElement;
      }
    }
    let bonus;
    const heading = anchors.find(n => /^(limit resets?|one[- ]time resets?|free resets?)$/i.test(compact(n.innerText)));
    for (let section = heading?.parentElement; section && section !== root; section = section.parentElement) {
      if (recognized.some(n => section.contains(n))) break;
      const detail = compact(section.innerText);
      if (detail.length > 1350) break;
      const buttons = [...section.querySelectorAll('button,[role="button"]')].filter(rendered);
      const active = buttons.find(n => /^reset for free$/i.test(compact(n.innerText)) &&
        !n.matches(':disabled,[aria-disabled="true"]'));
      const positive = /\b[1-9]\d*\s+(?:(?:free|limit|weekly|five-hour|fable)\s+)*resets?\s+(?:is\s+)?available\b/i.test(detail);
      const negative = /\b(?:no|0)\s+(?:(?:free|limit|weekly|five-hour|fable)\s+)*resets?\s+(?:are\s+)?(?:available|remaining|left)|\b(?:already (?:used|redeemed)|reset (?:has )?expired)\b/i.test(detail);
      if (!active && !positive && !negative) continue;
      const expiry = lines(section).find(s => /\bexpir(?:es?|y|ation)\b/i.test(s));
      let expiresAt;
      if (expiry) {
        const times = [...section.querySelectorAll('time[datetime]')].filter(rendered);
        expiresAt = (times.length === 1 ? isoSeconds(times[0].dateTime) : undefined) ?? timeFromText(expiry, now);
      }
      // Conflicting page state can occur during a rerender, so omit it.
      if ((active || positive) && negative) break;
      bonus = {available:Boolean(active || positive), detail:detail.slice(0,240), ...(expiresAt === undefined ? {} : {expires_at:expiresAt})};
      break;
    }
    return {windows, ...(bonus ? {bonus} : {})};
  }

  function parseBilling(root, now) {
    const anchors = labels(root);
    const currency = /(?:(?:US\$|[$€£¥]|USD|EUR|GBP|CAD|AUD|UAH)\s*\d[\d., ]*|\d[\d., ]*\s*(?:USD|EUR|GBP|CAD|AUD|UAH|€|£))/i;
    const periods = /(?:\/\s*|\b(?:per|each|every)\s+)(?:mo(?:nth)?|yr|year)|\b(?:monthly|annual(?:ly)?|yearly)\b/i;
    const planPattern = /\b(?:Claude\s+)?(Pro|Max(?:\s+(?:5|20)x)?|Ultra|Free|Team|Enterprise)\b/i;
    const renewalPattern = /\b(?:next (?:billing|bill(?:ing)? date|payment|invoice|charge|renewal)|renew(?:s|al)(?:\s+(?:date|on|at))?)\b/i;
    const result = {};
    for (const anchor of anchors) {
      const label = compact(anchor.innerText);
      if (anchor.closest('table,[role="table"],[data-testid*="invoice"],[aria-label*="invoice history" i]')) continue;
      const heading = /^(?:(?:(?:your|current|subscription) )?plan|(?:your )?subscription|subscription details|plan details|subscription price|plan price|recurring price|next (?:billing date|payment|renewal|charge)|renewal date)$/i.test(label);
      const namedPlan = /^Claude (?:Pro|Max(?: (?:5|20)x)?|Ultra|Free|Team|Enterprise)(?: plan)?$/i.test(label) &&
        /manage subscription|renews on|next billing date/i.test(anchor.parentElement?.innerText || "");
      if (!heading && !namedPlan) continue;
      let section = anchor.parentElement;
      while (section && section !== root) {
        const parts = lines(section);
        const text = compact(section.innerText);
        if (text.length > 420 || /\binvoices?\s+(?:history|number)|payment method|upgrade to|switch plan|compare plans/i.test(text)) break;
        const planLine = parts.find(s => planPattern.test(s) && !/upgrade|switch|add[- ]on|usage credits/i.test(s));
        const prices = parts.flatMap((s,i) => {
          if (!currency.test(s) || /usage credit|extra usage|balance|past due/i.test(s)) return [];
          if (periods.test(s)) return [s];
          const cadence = parts[i+1];
          return cadence && /^(?:(?:billed|charged) )?(?:monthly|annually|yearly)$/i.test(cadence) ? [s + " · " + cadence] : [];
        });
        const amount = prices.length === 1 ? prices[0] : undefined;
        const renewalIndex = parts.findIndex(s => renewalPattern.test(s));
        const renew = parts[renewalIndex];
        let informative = false;
        if (planLine) { result.plan ||= planLine.match(planPattern)[0]; informative = true; }
        if (amount) { result.price ||= amount.slice(0,80); informative = true; }
        if (renew && !result.renewal_text) {
          const combined = /\d/.test(renew) ? renew : [renew,parts[renewalIndex+1]].filter(Boolean).join(" ");
          if (/\d/.test(combined) && !currency.test(combined)) {
            result.renewal_text = combined.slice(0,115);
            const times = [...section.querySelectorAll("time[datetime]")].filter(rendered);
            const at = (times.length === 1 ? isoSeconds(times[0].dateTime) : undefined) ?? timeFromText(combined,now);
            if (at !== undefined) result.renewal_at = at;
            informative = true;
          }
        }
        if (informative && (result.price && result.renewal_text)) break;
        section = section.parentElement;
      }
    }
    return Object.keys(result).length ? {windows:[], billing:{...result,detail:[result.plan,result.price,result.renewal_text].filter(Boolean).join(" · ")}} : null;
  }

  globalThis.claudeUseReadSettings = async function(page) {
    if (!["usage","billing"].includes(page) || location.origin !== "https://claude.ai" ||
      location.pathname.replace(/\/$/,"") !== "/settings/" + page) return {problem:"wrong_page"};
    const email = await accountEmail();
    if (email === "ambiguous_workspace") return {problem:"workspace"};
    if (!email) return {problem:"identity"};
    const root = [...document.querySelectorAll('main,[role="main"]')].find(rendered) || document.body;
    const data = page === "usage" ? parseUsage(root, Date.now()) : parseBilling(root, Date.now());
    if (!data || (!data.windows.length && !data.bonus && !data.billing)) return {email, problem:"layout"};
    return {email, data};
  };
})();
