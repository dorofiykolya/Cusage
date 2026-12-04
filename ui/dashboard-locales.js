(() => {
  const strings = {
    en: ['Dashboard', 'Next quota reset', 'Quota remaining', 'No upcoming reset time reported', 'Connect an account to see its limits here.'],
    es: ['Panel general', 'Próximo reinicio de cuota', 'Cuota restante', 'Aún no hay una hora de reinicio prevista', 'Conecta una cuenta para ver sus límites aquí.'],
    pt: ['Painel', 'Próxima renovação da cota', 'Cota restante', 'Ainda não há um horário de renovação previsto', 'Conecte uma conta para ver os limites aqui.'],
    it: ['Panoramica', 'Prossimo ripristino della quota', 'Quota residua', 'Nessun orario di ripristino disponibile', 'Collega un account per vedere qui i suoi limiti.'],
    de: ['Dashboard', 'Nächstes Zurücksetzen des Kontingents', 'Verbleibendes Kontingent', 'Noch kein Zeitpunkt für das Zurücksetzen bekannt', 'Verbinde ein Konto, um hier seine Limits zu sehen.'],
    uk: ['Дашборд', 'Найближче скидання ліміту', 'Залишок квоти', 'Час наступного скидання поки невідомий', 'Підключіть акаунт, щоб бачити тут його ліміти.'],
    fr: ['Tableau de bord', 'Prochaine réinitialisation du quota', 'Quota restant', 'Aucune heure de réinitialisation disponible', 'Connectez un compte pour voir ses limites ici.']
  };
  for (const [locale, [dashboardHome, dashboardNext, dashboardRemaining, dashboardNoReset, dashboardEmpty]] of Object.entries(strings)) {
    Object.assign(window.CusageLocales[locale], {dashboardHome, dashboardNext, dashboardRemaining, dashboardNoReset, dashboardEmpty});
  }
})();
