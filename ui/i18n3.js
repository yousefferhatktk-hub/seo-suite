// UI strings for v1.8: table filters, retry, CSV, Android.
(function () {
  const add = {
    tr: {
      qfTop10: "İlk 10", qfNear: "11–20. sıra", qfUp: "Yükselenler", qfDown: "Düşenler", qfNone: "Sırada yok", qfFailed: "Hatalı taramalar",
      retryFailed: "Hatalıları tekrar tara ({n})", csvPrev: "önceki",
      updatingMobile: "Tarayıcıda indiriliyor. İnince APK'ya dokunup kur.",
      mobileNote: "Telefonda sıralama taraması API ile çalışır (DataForSEO / Yandex). Ücretsiz tarayıcı taraması bilgisayar sürümünde. Zamanlama ve izleme yalnızca uygulama açıkken çalışır.",
    },
    en: {
      qfTop10: "Top 10", qfNear: "Position 11–20", qfUp: "Moved up", qfDown: "Moved down", qfNone: "Not ranking", qfFailed: "Failed scans",
      retryFailed: "Retry failed ({n})", csvPrev: "previous",
      updatingMobile: "Downloading in the browser. Tap the APK when it finishes to install.",
      mobileNote: "On phones, rank scans use the APIs (DataForSEO / Yandex). Free browser scanning is in the desktop version. Schedules and monitoring run only while the app is open.",
    },
    ru: {
      qfTop10: "Топ-10", qfNear: "Позиции 11–20", qfUp: "Выросли", qfDown: "Упали", qfNone: "Не в выдаче", qfFailed: "Ошибки сканирования",
      retryFailed: "Повторить ошибочные ({n})", csvPrev: "ранее",
      updatingMobile: "Загрузка в браузере. После загрузки нажмите на APK, чтобы установить.",
      mobileNote: "На телефоне позиции проверяются через API (DataForSEO / Яндекс). Бесплатная проверка браузером есть в версии для ПК. Расписание и мониторинг работают, только пока приложение открыто.",
    },
  };
  for (const l of Object.keys(add)) Object.assign(window.I18N[l], add[l]);
})();
