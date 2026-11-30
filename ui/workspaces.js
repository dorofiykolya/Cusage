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
    unset: ['Choose a folder when you first open Claude Code.', 'Elige una carpeta la primera vez que abras Claude Code.', 'Escolha uma pasta ao abrir o Claude Code pela primeira vez.', 'Scegli una cartella al primo avvio di Claude Code.', 'Wähle beim ersten Öffnen von Claude Code einen Ordner.', 'Під час першого запуску Claude Code виберіть папку.', 'Choisissez un dossier à la première ouverture de Claude Code.'],
    shared: ['You can use the same project folder for several accounts. Each Claude Code profile keeps its own sign-in and conversation history.', 'Puedes usar la misma carpeta del proyecto con varias cuentas. Cada perfil de Claude Code conserva su sesión y su historial de conversaciones.', 'Pode usar a mesma pasta de projeto com várias contas. Cada perfil do Claude Code mantém a sua própria sessão e o seu histórico de conversas.', 'Puoi usare la stessa cartella di progetto con più account. Ogni profilo Claude Code conserva il proprio accesso e la propria cronologia delle conversazioni.', 'Mehrere Konten können denselben Projektordner öffnen. Jedes Claude-Code-Profil hat eine eigene Anmeldung und einen eigenen Gesprächsverlauf.', 'Кілька акаунтів можуть відкривати ту саму папку проєкту. Кожен профіль Claude Code має окремий вхід та історію розмов.', 'Plusieurs comptes peuvent utiliser le même dossier de projet. Chaque profil Claude Code conserve sa propre session et son historique de conversations.'],
    session: ['Claude opens with the account active in Desktop or your default browser. Claude Code opens in a terminal with this profile.', 'Claude se abre con la cuenta activa en Desktop o en tu navegador predeterminado. Claude Code se abre en una terminal con este perfil.', 'O Claude abre com a conta ativa no Desktop ou no navegador predefinido. O Claude Code abre num terminal com este perfil.', 'Claude si apre con l’account attivo in Desktop o nel browser predefinito. Claude Code si apre in un terminale con questo profilo.', 'Claude öffnet sich mit dem aktiven Konto in Desktop oder im Standardbrowser. Claude Code öffnet sich mit diesem Profil im Terminal.', 'Claude відкриється з активним акаунтом Desktop або стандартного браузера. Claude Code відкриється в терміналі з цим профілем.', 'Claude s’ouvre avec le compte actif dans Desktop ou le navigateur par défaut. Claude Code s’ouvre dans un terminal avec ce profil.'],
    open: ['Open Claude', 'Abrir Claude', 'Abrir Claude', 'Apri Claude', 'Claude öffnen', 'Відкрити Claude', 'Ouvrir Claude'],
    code: ['Open Claude Code workspace', 'Abrir espacio de Claude Code', 'Abrir espaço do Claude Code', 'Apri area di Claude Code', 'Claude-Code-Arbeitsbereich öffnen', 'Відкрити простір Claude Code', 'Ouvrir l’espace Claude Code'],
    login: ['Sign in to this Claude Code profile', 'Iniciar sesión en este perfil de Claude Code', 'Iniciar sessão neste perfil do Claude Code', 'Accedi a questo profilo Claude Code', 'Bei diesem Claude-Code-Profil anmelden', 'Увійти в цей профіль Claude Code', 'Se connecter à ce profil Claude Code'],
    web: ['Opened Claude in your default browser', 'Claude se ha abierto en tu navegador predeterminado', 'O Claude abriu no navegador predefinido', 'Claude aperto nel browser predefinito', 'Claude im Standardbrowser geöffnet', 'Claude відкрито у стандартному браузері', 'Claude ouvert dans le navigateur par défaut'],
    desktop: ['Opened Claude Desktop', 'Claude Desktop abierto', 'Claude Desktop aberto', 'Claude Desktop aperto', 'Claude Desktop geöffnet', 'Claude Desktop відкрито', 'Claude Desktop ouvert'],
    terminal: ['Opened a terminal for this profile', 'Terminal abierta para este perfil', 'Terminal aberto para este perfil', 'Terminale aperto per questo profilo', 'Terminal für dieses Profil geöffnet', 'Термінал для цього профілю відкрито', 'Terminal ouvert pour ce profil'],
  };

  function label(key) {
    return labels[key][Math.max(0, languages.indexOf(window.CusageI18n.language))];
  }
  function button(action, text, primary = false) {
    return `<button type="button" class="btn${primary ? ' primary' : ''}" data-ws-action="${action}">${label(text)}</button>`;
  }
  function actions() {
    return `<p class="muted">${label('session')}</p><div class="actions">${button('open', 'open')}${button('code', 'code', true)}</div>`;
  }
  window.CusageWorkspaces = {
    overview(account) {
      const preview = account.workspace_dir ? `<code class="path">${html(account.workspace_dir)}</code>` : label('unset');
      return `<section class="section" data-ws-section="${html(account.id)}"><h2 class="section-title">${label('workspace')}</h2>
        <div class="box"><p class="timestamp">${preview}</p>${actions()}</div></section>`;
    },
    settings(account) {
      return `<section class="section" data-ws-section="${html(account.id)}"><h2 class="section-title">${label('workspace')}</h2>
        <div class="box"><div class="form"><label for="workspace-directory">${label('folder')}</label><div class="field-row">
          <input type="text" id="workspace-directory" data-ws-directory autocomplete="off" spellcheck="false" value="${html(account.workspace_dir || '')}">
          ${button('choose', 'choose')}</div><div class="actions">${button('save', 'save')}${account.workspace_dir ? button('clear', 'clear') : ''}</div></div>
          <p class="muted">${label('shared')}</p>${actions()}<div class="actions">${button('login', 'login')}</div>
        </div></section>`;
    },
  };

  async function save(id, path) {
    await dispatch('workspace_save', {id, directory: path || null});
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
    trigger.disabled = true;
    const input = section.querySelector('[data-ws-directory]');
    const action = trigger.dataset.wsAction;
    clearError();
    try {
      if (action === 'choose') {
        const picked = await dispatch('workspace_pick', {id});
        if (picked !== null) { input.value = picked; input.focus(); }
      } else if (action === 'save' || action === 'clear') {
        const path = action === 'clear' ? '' : input.value;
        await save(id, path);
        toast(label(path ? 'saved' : 'cleared'));
      } else if (action === 'open') {
        const opened = await dispatch('workspace_open_default', {id});
        toast(label(opened.target === 'web' ? 'web' : 'desktop'));
      } else {
        if (action === 'code') {
          const account = accounts.find(account => account.id === id);
          if (!account) return;
          let path = input?.value ?? account.workspace_dir;
          if (!path) {
            path = await dispatch('workspace_pick', {id});
            if (path === null) return;
          }
          if (path !== account.workspace_dir) await save(id, path);
        }
        await dispatch(action === 'login' ? 'workspace_login' : 'workspace_open_code', {id});
        toast(label('terminal'));
      }
    } catch (error) {
      showError(error);
    } finally {
      pending.delete(id);
      if (!pending.size) delete document.body.dataset.wsBusy;
      trigger.disabled = false;
    }
  });
  document.addEventListener('keydown', event => {
    if (event.key === 'Enter' && !event.isComposing && event.target.matches?.('[data-ws-directory]')) {
      event.preventDefault();
      event.target.closest('[data-ws-section]').querySelector('[data-ws-action="save"]').click();
    }
  });
})();
