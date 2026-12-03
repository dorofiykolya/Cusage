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
    session: ["On first use, sign in as {account} in the new window. In Desktop, enter the code from your email. For Google or SSO, choose the browser.", "La primera vez, inicia sesión como {account} en la nueva ventana. En Desktop, introduce el código del correo. Para Google o SSO, elige el navegador.", "Na primeira vez, entre como {account} na nova janela. No Desktop, introduza o código recebido por e-mail. Para o Google ou SSO, escolha o navegador.", "Al primo avvio, accedi come {account} nella nuova finestra. In Desktop, inserisci il codice ricevuto via email. Per Google o SSO, usa il browser.", "Melde dich beim ersten Öffnen im neuen Fenster als {account} an. Gib in Desktop den Code aus der E-Mail ein. Für Google oder SSO wähle den Browser.", "Під час першого запуску увійдіть у новому вікні як {account}. У Desktop введіть код із листа. Для Google або SSO виберіть браузер.", "À la première ouverture, connectez-vous avec {account} dans la nouvelle fenêtre. Dans Desktop, saisissez le code reçu par e-mail. Pour Google ou le SSO, choisissez le navigateur."],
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
  function switchNote(account) {
    const result = outcomes.get(account.id);
    if (result?.error) return `<p class="error" role="alert" data-switch-note>${html(t('failed', {error:result.error}))}</p>`;
    const notes = [];
    if (result?.sidebar_status === 'needs_identity') {
      notes.push(account.id === '@finder' ? t('syncFinderIdentity') : t('switchSignIn', {account:account.verified_email || account.name}));
    }
    if (result?.skipped_count > 0) notes.push(t('switchSkipped', {n:result.skipped_count}));
    return `<p class="muted" role="status" data-switch-note${notes.length ? '' : ' hidden'}>${html(notes.join(' '))}</p>`;
  }
  function visibleSection(section) {
    return [...document.querySelectorAll('[data-ws-section]')].find(el =>
      el.id === section.id && el.dataset.wsSection === section.dataset.wsSection && el.getClientRects().length);
  }
  function setSwitchOutcome(account, section, result) {
    outcomes.set(account.id, result);
    const note = visibleSection(section)?.querySelector('[data-switch-note]');
    if (note) note.outerHTML = switchNote(account);
  }
  function confirmRestart(account, {pending_count:count,migration}) {
    const dialog = document.getElementById('desktop-restart');
    const values = {account:account.verified_email || account.name, n:count};
    const reasons = [];
    if (count > 0) reasons.push(t('switchRestartDetail',values));
    if (migration) reasons.push(t('switchFinderMigration',values));
    document.getElementById('desktop-restart-detail').textContent = reasons.join(' ');
    dialog.returnValue = '';
    dialog.showModal();
    return new Promise(resolve => dialog.addEventListener('close', () => resolve(dialog.returnValue === 'restart'), {once:true}));
  }
  async function openAccount(account, section) {
    const id = account.id;
    const command = id === '@finder' ? 'code_chat_sync_open_finder' : 'workspace_open_default';
    const params = id === '@finder' ? {} : {id};
    let result = await dispatch(command, params);
    while (result?.mode === 'restart_required') {
      if (!result.receipt || !Number.isInteger(result.pending_count) || result.pending_count < 0 ||
          (!result.pending_count && result.migration !== true)) throw new Error(t('badResponse'));
      if (!visibleSection(section) || !await confirmRestart(account, result)) return;
      result = await dispatch(command, {...params, receipt:result.receipt});
    }
    if (result?.mode !== 'opened' || !['desktop','web'].includes(result.target)) throw new Error(t('badResponse'));
    setSwitchOutcome(account, section, result);
    toast(`${label(result.target === 'web' ? 'web' : 'desktop')} · ${account.verified_email || account.name}`);
    window.dispatchEvent(new Event('cusage-desktop-opened'));
  }
  function chatActions(account) {
    const expected = account.verified_email || account.name;
    const note = label('session').replace('{account}', () => expected);
    return `<div class="ws-launch"><p class="muted">${html(note)}</p><div class="actions">${button('open', 'open', true)}${button('web', 'openWeb')}</div>${switchNote(account)}</div>`;
  }
  function projectActions(account) {
    return `<div class="actions">${button('code', 'code')}${account.code_paired ? button('editor', 'editor') : ''}</div>`;
  }
  window.CusageWorkspaces = {
    openButton(disabled) { return button('open', 'open', false, disabled); },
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
  const pending = new Set();
  document.addEventListener('click', async event => {
    const trigger = event.target.closest?.('[data-ws-action]');
    if (!trigger || trigger.disabled) return;
    const section = trigger.closest('[data-ws-section]');
    const id = section.dataset.wsSection;
    if (pending.has(id)) return;
    pending.add(id);
    document.body.dataset.wsBusy = '';
    const focusWasInput = document.activeElement?.matches('[data-ws-directory]');
    const fromSettings = !!section.querySelector('[data-ws-directory]');
    trigger.setAttribute('aria-busy', 'true');
    trigger.setAttribute('aria-disabled', 'true');
    const input = section.querySelector('[data-ws-directory]');
    const action = trigger.dataset.wsAction;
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
      } else if (action === 'open') {
        if (account) await openAccount(account, section);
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
      if (action === 'open' && account) setSwitchOutcome(account, section, {error:error?.message || String(error)});
      else showError(error);
    } finally {
      pending.delete(id);
      if (!pending.size) delete document.body.dataset.wsBusy;
      trigger.removeAttribute('aria-disabled');
      trigger.removeAttribute('aria-busy');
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
