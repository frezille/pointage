// Stockage local (IndexedDB), identité de l'appareil, signature et synchro.

const DB = "pointage";
let dbp = null;

function db() {
  if (!dbp)
    dbp = new Promise((ok, ko) => {
      const r = indexedDB.open(DB, 1);
      r.onupgradeneeded = () => {
        const d = r.result;
        d.createObjectStore("kv");
        d.createObjectStore("attente", { keyPath: "hash" }); // signés, pas encore acquittés
        d.createObjectStore("journal", { keyPath: "hash" }); // reçus du nœud
      };
      r.onsuccess = () => ok(r.result);
      r.onerror = () => ko(r.error);
    });
  return dbp;
}

async function tx(store, mode, f) {
  const d = await db();
  return new Promise((ok, ko) => {
    const t = d.transaction(store, mode);
    const s = t.objectStore(store);
    let res;
    const r = f(s);
    if (r) r.onsuccess = () => (res = r.result);
    t.oncomplete = () => ok(res);
    t.onerror = () => ko(t.error);
  });
}

export const kvGet = (k) => tx("kv", "readonly", (s) => s.get(k));
export const kvSet = (k, v) => tx("kv", "readwrite", (s) => s.put(v, k));
const tous = (store) => tx(store, "readonly", (s) => s.getAll());

const hex = (buf) => [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, "0")).join("");
const enc = new TextEncoder();
export const sha256 = async (txt) => hex(await crypto.subtle.digest("SHA-256", enc.encode(txt)));

export async function identite() {
  return kvGet("identite"); // {cle, nom, role, priv: CryptoKey non exportable}
}

async function signer(priv, txt) {
  return hex(await crypto.subtle.sign({ name: "Ed25519" }, priv, enc.encode(txt)));
}

export async function creerIdentite() {
  // Clé privée non exportable : elle ne quitte jamais le téléphone.
  const paire = await crypto.subtle.generateKey({ name: "Ed25519" }, false, ["sign", "verify"]);
  const cle = hex(await crypto.subtle.exportKey("raw", paire.publicKey));
  return { cle, priv: paire.privateKey };
}

// Inscription d'un nouvel appareil : la clé est créée ici, la route du nœud
// reçoit la preuve de possession (signature de « <prefixe>:<code> »).
async function inscrire(route, prefixe, code, champs) {
  const { cle, priv } = await creerIdentite();
  code = code.trim().toUpperCase();
  const sig = await signer(priv, `${prefixe}:${code}`);
  const r = await fetch(route, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ ...champs, code, cle, sig }),
  });
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(j.erreur || `refusé (${r.status})`);
  const id = { cle, nom: champs.nom, role: j.role, priv };
  await kvSet("identite", id);
  await kvSet("chaine", { seq: -1, prec: null });
  const info = await infoNoeud();
  if (info?.noeud) await kvSet("noeud", info.noeud);
  return id;
}

export const rejoindre = (code, nom) => inscrire("/api/adhesion", "adhesion", code, { nom });
export const installer = (code, entreprise, nom) =>
  inscrire("/api/installation", "installation", code, { entreprise, nom });

// Infos publiques du nœud, ou null s'il est injoignable.
export async function infoNoeud() {
  try {
    const r = await fetch("/api/info", { cache: "no-store" });
    return r.ok ? await r.json() : null;
  } catch {
    return null;
  }
}

// Invitation créée par un responsable : {code, lien, valide_heures, qr_svg}.
export async function creerInvitation(role) {
  const id = await identite();
  const ts = Date.now();
  const sig = await signer(id.priv, `POST /api/invitations ${role} ${ts}`);
  const r = await fetch("/api/invitations", {
    method: "POST",
    headers: { "content-type": "application/json", "x-pointage-auth": `${id.cle}.${ts}.${sig}` },
    body: JSON.stringify({ role, url: location.origin }),
  });
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(j.erreur || `refusé (${r.status})`);
  return j;
}

// Efface tout ce que l'appli garde sur ce téléphone (identité, file, journal).
export async function reinitialiser() {
  if (dbp) (await dbp).close();
  dbp = null;
  await new Promise((ok, ko) => {
    const r = indexedDB.deleteDatabase(DB);
    r.onsuccess = ok;
    r.onerror = () => ko(r.error);
    r.onblocked = ok; // une autre fenêtre ouverte : la base sera supprimée à sa fermeture
  });
}

// Vérifie que le nœud joint est celui que cet appareil a rejoint.
// Un proxy d'authentification devant le nœud répond par une redirection quand
// sa session a expiré : sans redirect "manual", fetch la suivrait et échouerait
// comme une simple coupure réseau.
// Version de l'appli annoncée par le nœud à la dernière synchro.
export let versionAppli = null;

async function verifierNoeud() {
  const r = await fetch("/api/info", { redirect: "manual" });
  if (r.type === "opaqueredirect") return { ok: false, erreur: "Session expirée : recharge la page." };
  const info = await r.json();
  versionAppli = info.version_appli ?? null;
  const connu = await kvGet("noeud");
  if (connu && info.noeud !== connu) return { ok: false, etranger: true };
  return { ok: true, noeud: info.noeud };
}

// Crée, signe et met en file un événement. Fonctionne hors ligne.
export async function emettre(type, corps) {
  const id = await identite();
  const ch = (await kvGet("chaine")) || { seq: -1, prec: null };
  const ev = { v: 1, auteur: id.cle, seq: ch.seq + 1, prec: ch.prec, ts: Date.now(), type, corps };
  const charge = JSON.stringify(ev);
  const sig = await signer(id.priv, charge);
  const hash = await sha256(charge);
  await tx("attente", "readwrite", (s) => s.put({ hash, charge, sig }));
  await kvSet("chaine", { seq: ev.seq, prec: hash });
  return { ...ev, hash };
}

export async function evenements() {
  const [j, a] = await Promise.all([tous("journal"), tous("attente")]);
  const vus = new Set(j.map((e) => e.hash));
  const tout = [
    ...j.map((e) => ({ ...JSON.parse(e.charge), hash: e.hash, recu_le: e.recu_le, rang: e.rang })),
    ...a.filter((e) => !vus.has(e.hash)).map((e) => ({ ...JSON.parse(e.charge), hash: e.hash, enAttente: true })),
  ];
  // Ordre : rang du nœud, puis chaîne de l'auteur pour ce qui attend.
  return tout.sort((x, y) => (x.rang ?? 1e15) - (y.rang ?? 1e15) || x.seq - y.seq);
}

export const nbEnAttente = async () => (await tous("attente")).length;

// Synchro : pousse la file, puis tire le journal. Renvoie {ok, erreur?}.
export async function synchroniser() {
  const id = await identite();
  if (!id) return { ok: false };
  try {
    const n = await verifierNoeud();
    if (!n.ok) return n;
    const attente = (await tous("attente")).map((e) => ({ ...e, seq: JSON.parse(e.charge).seq })).sort((a, b) => a.seq - b.seq);
    let rejet = null;
    if (attente.length) {
      const r = await fetch("/api/evenements", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(attente.map(({ charge, sig }) => ({ charge, sig }))),
      });
      const j = await r.json();
      if (!r.ok) throw new Error(j.erreur || r.status);
      rejet = j.rejet || null;
      // Les acquittés restent en file jusqu'à leur arrivée dans le journal (tiré juste après).
    }
    const depuis = (await kvGet("rang")) || 0;
    const ts = Date.now();
    const sig = await signer(id.priv, `GET /api/evenements ${ts}`);
    const r = await fetch(`/api/evenements?depuis=${depuis}`, { headers: { "x-pointage-auth": `${id.cle}.${ts}.${sig}` } });
    const j = await r.json();
    // « pas membre » : le nœud ne connaît pas cette clé (nœud réinitialisé, par exemple).
    if (r.status === 401 && j.erreur === "pas membre") return { ok: false, etranger: true };
    if (!r.ok) throw new Error(j.erreur || r.status);
    // Lecture acceptée : ce nœud est bien le nôtre (appareils inscrits avant ce contrôle).
    if (!(await kvGet("noeud"))) await kvSet("noeud", n.noeud);
    let max = depuis;
    await tx("journal", "readwrite", (s) => {
      for (const e of j.evenements) { s.put(e); max = Math.max(max, e.rang); }
    });
    await tx("attente", "readwrite", (s) => { for (const e of j.evenements) s.delete(e.hash); });
    await kvSet("rang", max);
    await kvSet("derniereSynchro", Date.now());
    await kvSet("decalage", j.heure_noeud - Date.now());
    return rejet ? { ok: false, erreur: `Refusé par le nœud : ${rejet}` } : { ok: true };
  } catch (e) {
    return { ok: false, horsLigne: e instanceof TypeError, erreur: e.message };
  }
}
