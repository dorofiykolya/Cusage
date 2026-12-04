// Per-account controls for the project directory used by the bundled CLI.
(() => {
  const languages = ['en', 'es', 'pt', 'it', 'de', 'uk', 'fr'];
  const labels = {
    workspace: ['Workspace', 'Espacio de trabajo', 'Espaço de trabalho', 'Area di lavoro', 'Arbeitsbereich', 'Робочий простір', 'Espace de travail'],
    folder: ['Project folder', 'Carpeta del proyecto', 'Pasta do projeto', 'Cartella del progetto', 'Projektordner', 'Папка проєкту', 'Dossier du projet'],
    choose: ['Choose folder…', 'Elegir carpeta…', 'Escolher pasta…', 'Scegli cartella…', 'Ordner wählen…', 'Вибрати папку…', 'Choisir un dossier…'],
    save: ['Save folder', 'Guardar carpeta', 'Guardar pasta', 'Salva cartella', 'Ordner speichern', 'Зберегти папку', 'Enregistrer le dossier'],
    clear: ['Clear folder', 'Quitar carpeta', 'Remover pasta', 'Rimuovi cartella', 'Zuordnung aufheben', 'Відв’язати папку', 'Dissocier le dossier'],
    saved: ['Project folder saved', 'Carpeta del proyecto guardada', 'Pasta do projeto guardada', 'Cartella del progetto salvata', 'Projektordner gespeichert', 'Папку проєкту збережено', 'Dossier du projet enregistré'],
    cleared: ['Project folder cleared', 'Carpeta del proyecto desvinculada', 'Pasta do projeto removida do perfil', 'Cartella del progetto scollegata', 'Zuordnung zum Projektordner aufgehoben', 'Папку проєкту відв’язано', 'Dossier du projet dissocié'],
    unset: ["Choose a project folder when you open an editor or terminal.", "Elige una carpeta de proyecto al abrir el editor o la terminal.", "Escolha uma pasta de projeto ao abrir o editor ou o terminal.", "Scegli una cartella di progetto quando apri l’editor o il terminale.", "Wähle beim Öffnen von Editor oder Terminal einen Projektordner.", "Виберіть папку проєкту під час відкриття редактора або термінала.", "Choisissez un dossier de projet à l’ouverture de l’éditeur ou du terminal."],
    shared: ['You can use the same project folder for several accounts. Each Claude Code profile keeps its own sign-in and conversation history.', 'Puedes usar la misma carpeta del proyecto con varias cuentas. Cada perfil de Claude Code conserva su sesión y su historial de conversaciones.', 'Pode usar a mesma pasta de projeto com várias contas. Cada perfil do Claude Code mantém a sua própria sessão e o seu histórico de conversas.', 'Puoi usare la stessa cartella di progetto con più account. Ogni profilo Claude Code conserva il proprio accesso e la propria cronologia delle conversazioni.', 'Mehrere Konten können denselben Projektordner öffnen. Jedes Claude-Code-Profil hat eine eigene Anmeldung und einen eigenen Gesprächsverlauf.', 'Кілька акаунтів можуть відкривати ту саму папку проєкту. Кожен профіль Claude Code має окремий вхід та історію розмов.', 'Plusieurs comptes peuvent utiliser le même dossier de projet. Chaque profil Claude Code conserve sa propre session et son historique de conversations.'],
    session: ["On first use, sign in as {account} in the new Claude window.", "La primera vez, inicia sesión como {account} en la nueva ventana de Claude.", "Na primeira utilização, entre como {account} na nova janela do Claude.", "Al primo avvio, accedi come {account} nella nuova finestra di Claude.", "Melde dich beim ersten Öffnen im neuen Claude-Fenster als {account} an.", "Під час першого запуску увійдіть як {account} у новому вікні Claude.", "À la première ouverture, connectez-vous avec {account} dans la nouvelle fenêtre de Claude."],
    emailHelp: ["Sign in while other Desktop windows are open", "Iniciar sesión con otras ventanas de Desktop abiertas", "Entrar com outras janelas do Desktop abertas", "Accedere con altre finestre di Desktop aperte", "Anmelden, während andere Desktop-Fenster geöffnet sind", "Як увійти, коли відкриті інші вікна Desktop", "Se connecter avec d’autres fenêtres Desktop ouvertes"],
    emailSteps: ["Enter your email and choose “Continue with email”. Open the link in Claude’s email on your phone. Enter the code shown on your phone on the computer screen where you requested the email.", "Introduce tu dirección y elige «Continuar con correo electrónico». Abre en tu móvil el enlace del mensaje de Claude. Introduce el código que aparece en el móvil en la pantalla del ordenador donde solicitaste el correo.", "Introduza o seu endereço e escolha «Continuar com e-mail». Abra no telemóvel a ligação do e-mail do Claude. Introduza o código que aparece no telemóvel no ecrã do computador onde pediu o e-mail.", "Inserisci il tuo indirizzo e scegli «Continua con email». Apri sul telefono il link nell’email di Claude. Inserisci il codice mostrato sul telefono nella schermata del computer da cui hai richiesto l’email.", "Gib deine E-Mail-Adresse ein und wähle „Mit E-Mail fortfahren“. Öffne den Link aus Claudes E-Mail auf deinem Smartphone. Gib den angezeigten Code am Computer auf der Seite ein, von der du die E-Mail angefordert hast.", "Введіть свою адресу й виберіть «Продовжити з електронною поштою». Відкрийте посилання з листа від Claude на телефоні. Код, який з’явиться на телефоні, введіть на тому екрані комп’ютера, з якого ви запитували лист.", "Saisissez votre adresse et choisissez « Continuer avec un e-mail ». Ouvrez le lien du message de Claude sur votre téléphone. Saisissez le code affiché sur le téléphone à l’endroit où vous avez demandé l’e-mail sur votre ordinateur."],
    emailReturn: ["If Claude opens a browser for sign-in, finish there and check the account in the intended Desktop window. If your organization requires SSO, use its sign-in.", "Si Claude abre el navegador para iniciar sesión, termina allí y comprueba la cuenta en la ventana de Desktop que querías usar. Si tu organización exige SSO, usa ese método.", "Se o Claude abrir um navegador para iniciar sessão, conclua o processo aí e confira a conta na janela do Desktop que pretende usar. Se a sua organização exigir SSO, use esse método.", "Se Claude apre il browser per l’accesso, completa la procedura lì e verifica l’account nella finestra di Desktop che volevi usare. Se la tua organizzazione richiede SSO, usa quel metodo.", "Öffnet Claude zur Anmeldung den Browser, schließe sie dort ab und prüfe das Konto im gewünschten Desktop-Fenster. Verlangt deine Organisation SSO, nutze deren Anmeldung.", "Якщо Claude відкриє браузер для входу, завершіть вхід там і перевірте акаунт у потрібному вікні Desktop. Якщо ваша організація вимагає SSO, скористайтеся її способом входу.", "Si Claude ouvre un navigateur pour la connexion, terminez-y la procédure et vérifiez le compte dans la fenêtre Desktop voulue. Si votre organisation impose le SSO, utilisez son mode de connexion."],
    open: ['Open Claude', 'Abrir Claude', 'Abrir Claude', 'Apri Claude', 'Claude öffnen', 'Відкрити Claude', 'Ouvrir Claude'],
    code: ['Open Claude Code workspace', 'Abrir espacio de Claude Code', 'Abrir espaço do Claude Code', 'Apri area di Claude Code', 'Claude-Code-Arbeitsbereich öffnen', 'Відкрити простір Claude Code', 'Ouvrir l’espace Claude Code'],
    login: ['Sign in to this Claude Code profile', 'Iniciar sesión en este perfil de Claude Code', 'Iniciar sessão neste perfil do Claude Code', 'Accedi a questo profilo Claude Code', 'Bei diesem Claude-Code-Profil anmelden', 'Увійти в цей профіль Claude Code', 'Se connecter à ce profil Claude Code'],
    web: ["Browser profile", "Perfil del navegador", "Perfil do navegador", "Profilo del browser", "Browserprofil", "Профіль браузера", "Profil du navigateur"],
    openWeb: ["Open in browser", "Abrir en el navegador", "Abrir no navegador", "Apri nel browser", "Im Browser öffnen", "Відкрити в браузері", "Ouvrir dans le navigateur"],
    editor: ["Open in VS Code", "Abrir en VS Code", "Abrir no VS Code", "Apri in VS Code", "In VS Code öffnen", "Відкрити у VS Code", "Ouvrir dans VS Code"],
    desktop: ["Claude Desktop", "Claude Desktop", "Claude Desktop", "Claude Desktop", "Claude Desktop", "Claude Desktop", "Claude Desktop"],
    terminal: ['Opened a terminal for this profile', 'Terminal abierta para este perfil', 'Terminal aberto para este perfil', 'Terminale aperto per questo profilo', 'Terminal für dieses Profil geöffnet', 'Термінал для цього профілю відкрито', 'Terminal ouvert pour ce profil'],
  };

  function label(key) {
    return labels[key][Math.max(0, languages.indexOf(window.CusageI18n.language))];
  }
  function button(action, text, primary = false, disabled = false) {
    return `<button type="button" class="btn${primary ? ' primary' : ''}" data-ws-action="${action}"${disabled ? ' disabled' : ''}>${label(text)}</button>`;
  }
  const outcomes = new Map();
  function switchDetails(account, result) {
    const notes = [];
    if (result?.sidebar_status === 'needs_identity') {
      notes.push(account.id === '@finder' ? t('syncFinderIdentity') : t('switchSignIn', {account:account.verified_email || account.name}));
    }
    if (result?.skipped_count > 0) notes.push(t('switchSkipped', {n:result.skipped_count}));
    return notes.join(' ');
  }
  function switchNote(account) {
    const result = outcomes.get(account.id);
    if (result?.error) return `<p class="error" role="alert" data-switch-note>${html(t('failed', {error:result.error}))}</p>`;
    const detail = switchDetails(account, result);
    return `<p class="muted" role="status" data-switch-note${detail ? '' : ' hidden'}>${html(detail)}</p>`;
  }
  function visibleSection(section) {
    return [...document.querySelectorAll('[data-ws-section]')].find(el =>
      el.id === section.id && el.dataset.wsSection === section.dataset.wsSection && el.getClientRects().length);
  }
  function setSwitchOutcome(account, result) {
    outcomes.set(account.id, result);
    for (const note of document.querySelectorAll('[data-switch-note]')) {
      if (note.closest('[data-ws-section]')?.dataset.wsSection === account.id) note.outerHTML = switchNote(account);
    }
  }
  async function confirmRestart(account, section, {pending_count:count,migration}) {
    const dialog = document.getElementById('desktop-restart');
    // Each close event must authorize only the account named in that dialog.
    while (dialog.open) await new Promise(resolve => dialog.addEventListener('close', resolve, {once:true}));
    if (!visibleSection(section)) return false;
    const values = {account:account.verified_email || account.name, n:count};
    const reasons = [];
    if (count > 0) reasons.push(t('switchRestartDetail',values));
    if (migration) reasons.push(t('switchFinderMigration',values));
    document.getElementById('desktop-restart-detail').textContent = reasons.join(' ');
    dialog.returnValue = '';
    dialog.showModal();
    return new Promise(resolve => dialog.addEventListener('close', () => resolve(dialog.returnValue === 'restart'), {once:true}));
  }
  async function openAccount(account, section, desktopOnly) {
    const id = account.id;
    const command = desktopOnly ? 'workspace_open_desktop' : id === '@finder' ? 'code_chat_sync_open_finder' : 'workspace_open_default';
    const params = id === '@finder' ? {} : {id};
    let result = await dispatch(command, params);
    while (result?.mode === 'restart_required') {
      if (!result.receipt || !Number.isInteger(result.pending_count) || result.pending_count < 0 ||
          (!result.pending_count && result.migration !== true)) throw new Error(t('badResponse'));
      if (!await confirmRestart(account, section, result)) return;
      result = await dispatch(command, {...params, receipt:result.receipt});
    }
    if (result?.mode !== 'opened' || !(result.target === 'desktop' || (!desktopOnly && result.target === 'web'))) throw new Error(t('badResponse'));
    setSwitchOutcome(account, result);
    const opened = `${label(result.target === 'web' ? 'web' : 'desktop')} · ${account.verified_email || account.name}`;
    toast([opened, desktopOnly && switchDetails(account, result)].filter(Boolean).join(' · '));
    window.dispatchEvent(new Event('cusage-desktop-opened'));
  }
  async function linkWindow(account, section) {
    const id = account.id;
    const rows = await dispatch('workspace_binding_candidates', {id});
    if (!Array.isArray(rows) || rows.some(row => !row?.owner_id || !row.owner_name || !row.receipt)) {
      throw new Error(t('badResponse'));
    }
    if (!visibleSection(section)) return;
    const dialog = document.getElementById('desktop-binding');
    const picker = document.getElementById('binding-window');
    const name = account.verified_email || account.name;
    picker.replaceChildren(...rows.map((row,index) => new Option(`${row.owner_name} (${row.owner_id})`, String(index))));
    document.getElementById('binding-picker').hidden = rows.length < 2;
    document.getElementById('binding-apply').hidden = rows.length === 0;
    const detail = () => {
      const row = rows[picker.selectedIndex];
      document.getElementById('binding-detail').textContent = row
        ? t('bindDetail', {account:name,owner:row.owner_name})
        : t('bindEmpty', {account:name});
    };
    picker.onchange = detail;
    detail();
    dialog.returnValue = '';
    dialog.showModal();
    await new Promise(resolve => dialog.addEventListener('close', resolve, {once:true}));
    picker.onchange = null;
    const choice = rows[picker.selectedIndex];
    if (dialog.returnValue !== 'bind' || !choice || !visibleSection(section)) return;
    await dispatch('workspace_bind_window', {id, receipt:choice.receipt});
    setSwitchOutcome(account, {});
    toast(t('bindDone', {account:name}));
    window.dispatchEvent(new Event('cusage-desktop-opened'));
  }
  function chatActions(account) {
    const expected = account.verified_email || account.name;
    const note = label('session').replace('{account}', () => expected);
    return `<div class="ws-launch"><p class="muted">${html(note)}</p>
      <div class="actions">${button('open', 'open', true)}${button('web', 'openWeb')}</div>${switchNote(account)}
      ${account.code_paired ? `<button type="button" class="btn ws-binding-action" data-ws-action="bind-window" aria-haspopup="dialog" aria-controls="desktop-binding">${html(t('bindWindow'))}</button>` : ''}
      <details class="ws-signin-help" id="ws-signin-help" data-keep-open><summary id="ws-signin-summary">${html(label('emailHelp'))}</summary>
        <p>${html(label('emailSteps'))}</p><p>${html(label('emailReturn'))}</p>
      </details></div>`;
  }
  function projectActions(account) {
    return `<div class="actions">${button('code', 'code')}${account.code_paired ? button('editor', 'editor') : ''}</div>`;
  }
  window.CusageWorkspaces = {
    openButton(disabled) { return button('open', 'open', false, disabled); },
    sidebarButton(account) {
      const name = html(t('sidebarOpenDesktop', {name: account.name}));
      const busy = pending.get(account.id) === 'desktop' ? ' aria-disabled="true" aria-busy="true"' : '';
      return `<button type="button" class="account-launch" data-ws-action="desktop" aria-label="${name}" title="${name}"${busy}>
        <svg aria-hidden="true" focusable="false" viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M13 4H5a1 1 0 0 0-1 1v14a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-8M15 4h5v5m0-5-9 9"/></svg>
      </button>`;
    },
    switchNote,
    openCodeButton() { return button('code', 'code'); },
    loginButton() { return button('login', 'login'); },
    projectActions,
    overview(account) {
      const preview = account.workspace_dir ? `<code class="path">${html(account.workspace_dir)}</code>` : label('unset');
      return `<section class="section" data-ws-section="${html(account.id)}"><h2 class="section-title">${label('workspace')}</h2>
        <div class="box ws-panel">${chatActions(account)}<div class="ws-launch ws-project"><p class="ws-path">${preview}</p>${projectActions(account)}</div></div>${guideLink('workspace')}</section>`;
    },
    settings(account) {
      return `<section class="section" data-ws-section="${html(account.id)}"><h2 class="section-title">${label('workspace')}</h2>
        <div class="box ws-panel"><div class="form ws-directory"><label for="workspace-directory">${label('folder')}</label><div class="field-row">
          <input type="text" id="workspace-directory" data-ws-directory autocomplete="off" spellcheck="false" value="${html(account.workspace_dir || '')}">
          ${button('choose', 'choose')}</div><div class="actions">${button('save', 'save')}<button type="button" class="btn" data-ws-action="clear"${account.workspace_dir ? '' : ' disabled'}>${label('clear')}</button></div>
          <p class="muted">${label('shared')}</p></div>
          <div class="ws-launch">${projectActions(account)}${button('login', 'login')}</div>${chatActions(account)}
        </div>${guideLink('workspace')}</section>`;
    },
  };

  async function save(id, path, input) {
    const before = input?.value;
    await dispatch('workspace_save', {id, directory: path || null});
    if (input?.isConnected) {
      // A user can continue typing while the native request is running.
      if (input.value === before) input.value = path || '';
      input.defaultValue = path || '';
    }
    if (refreshRunning) await refreshRunning;
    await refresh();
  }
  const pending = new Map();
  document.addEventListener('click', async event => {
    const trigger = event.target.closest?.('[data-ws-action]');
    if (!trigger || trigger.disabled) return;
    const section = trigger.closest('[data-ws-section]');
    const id = section.dataset.wsSection;
    if (pending.has(id)) return;
    const action = trigger.dataset.wsAction;
    pending.set(id, action);
    document.body.dataset.wsBusy = '';
    const focusWasInput = document.activeElement?.matches('[data-ws-directory]');
    const fromSettings = !!section.querySelector('[data-ws-directory]');
    trigger.setAttribute('aria-busy', 'true');
    trigger.setAttribute('aria-disabled', 'true');
    const input = section.querySelector('[data-ws-directory]');
    const account = id === '@finder' && section.dataset.finderName
      ? {id,name:section.dataset.finderName} : accounts.find(item => item.id === id);
    clearError();
    try {
      if (action === 'choose') {
        const picked = await dispatch('workspace_pick', {id});
        const field = document.querySelector('[data-ws-directory]');
        if (picked !== null && field?.closest('[data-ws-section]').dataset.wsSection === id) field.value = picked;
      } else if (action === 'save' || action === 'clear') {
        const path = action === 'clear' ? '' : input.value;
        await save(id, path, input);
        toast(label(path ? 'saved' : 'cleared'));
      } else if (action === 'open' || action === 'desktop') {
        if (account) await openAccount(account, section, action === 'desktop');
      } else if (action === 'bind-window') {
        if (account) await linkWindow(account, section);
      } else if (action === 'web') {
        await dispatch('workspace_open_web', {id});
        toast(`${label('web')} · ${account?.verified_email || account?.name || id}`);
      } else {
        if (action === 'code' || action === 'editor') {
          if (!account) return;
          let path = input?.value ?? account.workspace_dir;
          if (!path) {
            path = await dispatch('workspace_pick', {id});
            if (path === null) return;
          }
          if (path !== account.workspace_dir) await save(id, path, input);
        }
        const command = {login:'workspace_login', code:'workspace_open_code', editor:'workspace_open_editor'}[action];
        await dispatch(command, {id});
        toast(action === 'editor' ? `VS Code · ${account?.name || id}` : label('terminal'));
      }
    } catch (error) {
      if ((action === 'open' || action === 'desktop') && account) setSwitchOutcome(account, {error:error?.message || String(error)});
      if (action !== 'open' || !account) showError(error);
    } finally {
      pending.delete(id);
      if (!pending.size) delete document.body.dataset.wsBusy;
      trigger.removeAttribute('aria-disabled');
      trigger.removeAttribute('aria-busy');
      if (action === 'desktop' && !trigger.isConnected) renderAccounts();
      if (document.activeElement === document.body) {
        const current = visibleSection(section);
        if (current?.dataset.wsSection === id && !!current.querySelector('[data-ws-directory]') === fromSettings) {
          const replacement = current.querySelector(`[data-ws-action="${action}"]:not(:disabled)`);
          const target = focusWasInput || !replacement ? current.querySelector('[data-ws-directory]') : replacement;
          target?.focus({preventScroll: true});
        }
      }
    }
  });
  document.addEventListener('keydown', event => {
    if (event.key === 'Enter' && !event.isComposing && event.target.matches?.('[data-ws-directory]')) {
      event.preventDefault();
      event.target.closest('[data-ws-section]').querySelector('[data-ws-action="save"]').click();
    }
  });
})();
