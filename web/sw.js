// Coquille de l'app en cache : l'app s'ouvre et pointe sans réseau.
// Les appels /api/ ne passent jamais par le cache.
const VERSION = "pointage-v1";
const COQUILLE = ["./", "index.html", "app.js", "stockage.js", "heures.js", "style.css", "manifest.json", "icone.svg"];

self.addEventListener("install", (e) => {
  e.waitUntil(caches.open(VERSION).then((c) => c.addAll(COQUILLE)).then(() => self.skipWaiting()));
});
self.addEventListener("activate", (e) => {
  e.waitUntil(caches.keys().then((ks) => Promise.all(ks.filter((k) => k !== VERSION).map((k) => caches.delete(k))))
    .then(() => self.clients.claim()));
});
// Réseau d'abord (pour recevoir les mises à jour), cache si hors ligne.
self.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== "GET" || url.pathname.startsWith("/api/")) return;
  e.respondWith(
    // no-cache : revalide auprès du nœud, jamais de copie périmée du cache HTTP.
    fetch(e.request, { cache: "no-cache" }).then((r) => {
      const copie = r.clone();
      caches.open(VERSION).then((c) => c.put(e.request, copie));
      return r;
    }).catch(() => caches.match(e.request, { ignoreSearch: true }).then((r) => r || caches.match("index.html")))
  );
});
