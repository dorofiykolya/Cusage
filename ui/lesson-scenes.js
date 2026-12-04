// The miniature views are read-only and never call the native bridge.
window.CusageLessonScenes = (() => {
  const lessons = {
    handoff: {title: 'lessonHandoff', destination: 'lessonTryHandoff', steps: ['lessonH1','lessonH2','lessonH3','lessonH4','lessonH5']},
    connect: {title: 'lessonConnect', destination: 'lessonTryConnect', steps: ['lessonC1','lessonC2','lessonC3']},
    continue: {title: 'lessonContinue', destination: 'lessonTrySync', steps: ['lessonS1','lessonS2','lessonS3','lessonS4']},
    menuBar: {title: 'welcomeMenuBarTitle', destination: 'welcomeMenuBarTry', steps: ['welcomeMenuBarEnable','welcomeMenuBarOpen']}
  };
  const label = key => html(t(key));
  const action = key => `<span class="ls-action">${label(key)}</span>`;
  const pick = (text, on = true) => `<div class="ls-pick"><i class="${on ? 'ls-checked' : ''}">${on ? '✓' : ''}</i>${text}</div>`;
  const route = (source, target) => `<div class="ls-route"><span>${source}</span><i>→</i><strong>${target}</strong></div>`;
  function pane(name, section, content, extra = '') {
    return `<div class="ls-pane ${extra}"><div class="ls-chrome"><i class="ls-lights"></i><b>${name}</b></div>
      <div class="ls-pane-body">${section ? `<div class="ls-section">${section}</div>` : ''}${content}</div></div>`;
  }
  function desktop(profile, chat, content, highlighted = false) {
    return pane(`Claude Desktop <span class="ls-owner">${profile}</span>`, '<span class="ls-code">Code</span>',
      `<div class="ls-desktop-body"><div class="ls-thread-list"><span>${label('chats')}</span><b>${chat}</b></div>
       <div class="ls-thread-view"><div class="ls-thread">${chat}</div>${content}</div></div>`, highlighted ? 'ls-highlight' : '');
  }
  const compactRow = (name, value, emphasized = false) => `<div class="ls-row ${emphasized ? 'ls-row-focus' : ''}"><strong>${name}</strong><span>${value}</span></div>`;
  function handoff(step) {
    const running = `<span class="ls-status"><i></i>${label('launcherRunning')}</span>`;
    const idle = `<span class="ls-status"><i></i>${label('launcherIdle')}</span>`;
    const started = step === 1 ? `<p class="ls-bubble ls-outgoing">${label('lessonFirstMessage')}</p>` : idle;
    const prompt = `<p class="ls-bubble ls-outgoing">${label('lessonRequest')}</p>`;
    const incoming = `<p class="ls-bubble ls-incoming">${label('lessonMessage')}</p>`;
    const openProfile = name => pane('Claude Desktop', '', `<strong class="ls-profile-name">${name}</strong>${running}`);
    const shell = step === 0
      ? openProfile('Atlas') + openProfile('Cedar')
      : desktop('Atlas', 'Draft', step >= 3 ? prompt : started, step === 3)
        + desktop('Cedar', 'Notes', step === 4 ? incoming : started, step === 4 || step === 2);
    let strip = '';
    if (step === 0) {
      strip = pane('Cusage', label('launcherTitle'), compactRow('Atlas', action('launcherOpen')) + compactRow('Cedar', action('launcherOpen')));
    } else if (step === 2) {
      strip = pane('Cusage', label('launcherPeers'),
        action('launcherReadPeers') + `<div class="ls-peers"><div><b>${label('launcherPeerSession')}</b><b>${label('launcherPeerAccount')}</b><b>${label('launcherPeerStatus')}</b></div>
        <div><strong>Draft</strong><span>Atlas</span>${idle}</div><div class="ls-row-focus"><strong>Notes</strong><span>Cedar</span>${idle}</div></div>`);
    }
    return `<div class="ls-pair">${shell}</div>${strip && `<div class="ls-cusage-strip">${strip}</div>`}`;
  }

  function connect(step) {
    if (step === 0) {
      return pane('Cusage', label('accounts'), `<div class="ls-add">+ <strong>${label('add')}</strong></div>${action('authSignIn')}`);
    }
    if (step === 1) {
      return pane(label('browser'), 'Claude', `<div class="ls-profile-name">Atlas</div><div class="ls-email">atlas@example.org</div>${action('authSignIn')}`);
    }
    const quota = (key, value) => `<div class="ls-quota"><div><b>${label(key)}</b><span>${html(percent(value))}</span></div><progress value="${value}" max="100"></progress><small>${html(t('resetIn',{time: key === 'five' ? unit(2,'hour') : unit(3,'day')}))}</small></div>`;
    return pane('Cusage', 'Atlas', `<div class="ls-section">${label('overview')}</div>${quota('five',80)}${quota('week',65)}`);
  }

  function resume(step) {
    if (step === 0) return pane('Cusage', label('catalogTitle'), pick('Draft · Atlas') + pick('Notes · Finder', false));
    if (step === 1) return pane('Cusage', label('catalogDestinations'), pick('Cedar') + pick('Finder', false) + action('syncPreview'));
    if (step === 2) return pane('Cusage', 'Draft', route('Atlas','Cedar') + compactRow('Draft', label('previewAdd'), true) + action('previewApply'));
    return pane('Claude Desktop <span class="ls-owner">Cedar</span>', '<span class="ls-code">Code</span>',
      `<div class="ls-history"><div class="ls-chat-list"><span>Notes</span><strong>Draft</strong></div><div><b>Draft</b><p class="ls-bubble ls-incoming">${label('lessonMessage')}</p></div></div>`);
  }
  function menuBar(step) {
    const glyph = '<svg class="ls-menu-bar-icon" viewBox="0 0 22 22" width="22" height="22" fill="currentColor"><rect x="3" y="4" width="16" height="3" rx="1.5"/><rect x="3" y="9" width="12" height="3" rx="1.5"/><rect x="3" y="14" width="8" height="3" rx="1.5"/></svg>';
    const strip = `<div class="ls-menu-bar"><b>Cusage</b><span class="${step === 1 ? 'ls-menu-bar-pressed' : ''}">${glyph}</span><time>9:41</time></div>`;
    const content = step === 0
      ? pane('Cusage', label('appMenu'), compactRow(label('menuBarLabel'), '<i class="ls-menu-bar-switch"></i>', true))
      : pane('Cusage', label('accounts'), compactRow('Atlas', html(percent(80))), 'ls-highlight');
    return strip + content;
  }
  const renders = {handoff, connect, continue: resume, menuBar};
  return {lessons, render: (id, step) => renders[id](step)};
})();
