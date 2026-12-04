window.CusageLessons = (() => {
  const paths = {
    previous: '<path d="m14 5-7 7 7 7"/>',
    next: '<path d="m10 5 7 7-7 7"/>',
    play: '<path d="m7 4 12 8-12 8z"/>',
    pause: '<path d="M8 5v14M16 5v14"/>',
    close: '<path d="m6 6 12 12M18 6 6 18"/>',
    replay: '<path d="M4 10a8 8 0 1 1 1 7M4 4v6h6"/>'
  };
  const icon = name => `<svg aria-hidden="true" focusable="false" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${paths[name]}</svg>`;
  const instances = new WeakMap();

  function mount(container, id, {onTry, onClose, onBack} = {}) {
    const lesson = window.CusageLessonScenes.lessons[id];
    if (!lesson) throw new Error('Unknown lesson: ' + id);
    instances.get(container)?.destroy();
    const motion = matchMedia('(prefers-reduced-motion: reduce)');
    let index = 0;
    let playing = !motion.matches && !document.hidden;
    let timer;
    let destroyed = false;
    const root = document.createElement('section');
    root.className = 'lesson-player';
    root.innerHTML = `<header class="lp-head"><p class="lp-example"></p><h2 class="lp-title" tabindex="-1"></h2>
      ${onBack && onClose ? `<button type="button" data-lp="close" class="lp-close">${icon('close')}</button>` : ''}</header>
      <div class="lp-controls"><div class="lp-position"><span class="lp-count"></span><span class="lp-dots" aria-hidden="true"></span></div>
        <div class="lp-buttons"><button type="button" data-lp="previous">${icon('previous')}</button><button type="button" data-lp="play"></button><button type="button" data-lp="next">${icon('next')}</button></div></div>
      <div class="lp-frames"></div><span class="lp-announcement" role="status"></span>
      ${id === 'handoff' ? '<details class="lp-trouble"><summary></summary><ul><li></li><li></li></ul></details>' : ''}
      <footer class="lp-footer"><button type="button" class="btn" data-lp="exit"></button><button type="button" class="btn primary" data-lp="try"></button><p class="lp-mac-only" hidden></p></footer>`;
    container.replaceChildren(root);
    const find = selector => root.querySelector(selector);
    const command = name => find(`[data-lp="${name}"]`);
    const steps = lesson.steps;
    const last = steps.length - 1;
    const params = () => ({sessions:t('launcherReadPeers'), launchers:t('launcherTitle'), sync:t('syncMenu'), catalog:t('catalogOpen'), preview:t('syncPreview'), apply:t('previewApply'), signIn:t('authSignIn')});
    const stepLabel = () => t('lessonStep',{n:index+1,total:steps.length});
    function platform() {
      const launchers = document.getElementById('open-launchers');
      const unavailable = id === 'handoff' && (!launchers || launchers.hidden);
      command('try').hidden = unavailable || !onTry;
      find('.lp-mac-only').hidden = !unavailable;
    }
    function update() {
      clearTimeout(timer);
      root.dataset.playing = String(playing);
      root.dataset.step = String(index + 1);
      const playKey = playing ? 'lessonPause' : index === last ? 'lessonReplay' : 'lessonPlay';
      find('.lp-count').textContent = stepLabel();
      const play = command('play');
      play.setAttribute('aria-label',t(playKey));
      play.innerHTML = icon(playing ? 'pause' : index === last ? 'replay' : 'play') + '<span class="lp-play-labels" aria-hidden="true">' +
        ['lessonPlay','lessonPause','lessonReplay'].map(key => `<span class="${key === playKey ? 'lp-current' : ''}">${html(t(key))}</span>`).join('') + '</span>';
      command('previous').setAttribute('aria-disabled',String(index === 0));
      command('next').setAttribute('aria-disabled',String(index === last));
      find('.lp-dots').querySelectorAll('i').forEach((dot, i) => dot.classList.toggle('lp-current', i === index));
      find('.lp-frames').querySelectorAll('.lp-frame').forEach((frame,i) => {
        frame.classList.toggle('lp-current',i === index);
        frame.setAttribute('aria-hidden',String(i !== index));
      });
      if (playing) {
        const body = t(steps[index] + 'Body',params());
        // Allow enough time to read translated instructions and inspect the example.
        timer = setTimeout(() => {
          if (!root.isConnected || document.hidden) return pause();
          index++;
          if (index === last) playing = false;
          update();
        }, Math.max(7600, body.length * 65));
      }
    }
    function translate() {
      if (destroyed) return;
      find('.lp-title').textContent = t(lesson.title);
      find('.lp-example').textContent = t('lessonExample');
      const substitutions = params();
      find('.lp-frames').innerHTML = steps.map((key,i) =>
        `<div class="lp-frame"><div class="lp-visual" aria-hidden="true">${window.CusageLessonScenes.render(id,i)}</div>
          <div class="lp-caption"><h3>${html(t(key))}</h3><p>${html(t(key+'Body',substitutions))}</p>
          ${id === 'handoff' && i >= 3 ? `<span class="lp-spoken-example">${html(t(i === 3 ? 'lessonRequest' : 'lessonMessage'))}</span>` : ''}</div></div>`).join('');
      find('.lp-dots').innerHTML = steps.map(() => '<i></i>').join('');
      for (const [name,key] of [['previous','lessonPrevious'],['next','lessonNext']]) {
        command(name).setAttribute('aria-label',t(key));
        command(name).title = t(key);
      }
      if (command('close')) {
        command('close').setAttribute('aria-label',t('lessonClose'));
        command('close').title = t('lessonClose');
      }
      command('exit').textContent = t(onBack ? 'lessonBack' : 'lessonClose');
      command('try').textContent = t(lesson.destination);
      find('.lp-mac-only').textContent = t('lessonMacOnly');
      if (id === 'handoff') {
        find('.lp-trouble summary').textContent = t('lessonTrouble');
        find('.lp-trouble li').textContent = t('lessonTroubleLocal',substitutions);
        find('.lp-trouble li:last-child').textContent = t('lessonTroubleNative',substitutions);
      }
      platform();
      update();
    }
    function pause() {
      if (!playing || destroyed) return;
      playing = false;
      update();
    }
    function handleClick(event) {
      const summary = event.target.closest('.lp-trouble summary');
      if (summary) return pause();
      const control = event.target.closest('[data-lp]');
      if (!control || control.getAttribute('aria-disabled') === 'true') return;
      switch (control.dataset.lp) {
        case 'close': return onClose?.();
        case 'exit': return (onBack || onClose)?.();
        case 'try': return onTry?.(id);
        case 'play':
          playing = !playing;
          if (playing && index === last) index = 0;
          break;
        case 'previous': case 'next':
          index += control.dataset.lp === 'next' ? 1 : -1;
          playing = false;
          find('.lp-announcement').textContent = stepLabel() + '. ' + t(steps[index]) + '. ' + t(steps[index]+'Body',params());
          break;
      }
      update();
    }
    const limitMotion = () => { if (motion.matches) pause(); };
    const visibility = () => { if (document.hidden) pause(); };
    function destroy() {
      if (destroyed) return;
      destroyed = true;
      clearTimeout(timer);
      motion.removeEventListener('change',limitMotion);
      document.removeEventListener('visibilitychange',visibility);
      window.removeEventListener('cusage-desktop-support',platform);
      root.removeEventListener('click',handleClick);
      instances.delete(container);
      root.remove();
    }
    root.addEventListener('click',handleClick);
    motion.addEventListener('change',limitMotion);
    document.addEventListener('visibilitychange',visibility);
    window.addEventListener('cusage-desktop-support',platform);
    translate();
    find('.lp-title').focus({preventScroll:true});
    const player = {destroy,translate,pause};
    instances.set(container,player);
    return player;
  }
  return {mount};
})();
