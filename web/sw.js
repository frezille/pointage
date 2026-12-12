// L'ancienne PWA de test installait un service worker qui gardait l'appli en
// cache. La console du nœud n'en a pas besoin : celui-ci vide les caches et se
// désinstalle, pour que les navigateurs déjà passés par l'ancienne appli
// chargent la console.
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => {
  e.waitUntil(
    caches.keys().then((ks) => Promise.all(ks.map((k) => caches.delete(k))))
      .then(() => self.registration.unregister())
      .then(() => self.clients.matchAll())
      .then((cs) => cs.forEach((c) => c.navigate(c.url))),
  );
});
