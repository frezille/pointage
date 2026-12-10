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

// Code lisible et saisissable à la main : XXXX-XXXX-XXXX, sans caractères ambigus.
const ALPHABET = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";
function genererCode() {
  return [...crypto.getRandomValues(new Uint8Array(12))]
    .map((b, i) => (i && i % 4 === 0 ? "-" : "") + ALPHABET[b % ALPHABET.length]).join("");
}
const normaliser = (code) => code.trim().toUpperCase();

async function nouvelleIdentite(nom, role) {
  const { cle, priv } = await creerIdentite();
  const id = { cle, nom, role, priv };
  await kvSet("identite", id);
  await kvSet("chaine", { seq: -1, prec: null });
  return id;
}

// Genèse (ADR 0002) : l'entreprise naît sur cet appareil, qui en devient le
// premier responsable. Aucun réseau requis ; le nœud la recevra une fois invité.
export async function creerEntreprise(entreprise, nom) {
  const id = await nouvelleIdentite(nom, "responsable");
  await emettre("entreprise", { nom: entreprise, responsable: nom });
  return id;
}

// Adhésion : l'appareil signe lui-même son entrée en révélant le code. Le nœud
// doit l'accepter tout de suite ; sinon on efface tout pour pouvoir réessayer.
export async function rejoindre(code, nom) {
  code = normaliser(code);
  const id = await nouvelleIdentite(nom, null);
  await emettre("membre", { code, nom });
  const r = await synchroniser();
  if (!r.ok) {
    await reinitialiser();
    throw new Error(r.erreur || "Nœud injoignable : réessaie avec du réseau.");
  }
  const h = await sha256(code);
  id.role = (await evenements()).find((e) => e.type === "invitation" && e.corps.code_hash === h)?.corps.role;
  await kvSet("identite", id);
  return id;
}

// Membres d'après le journal : l'auteur de la genèse, puis chaque adhésion avec
// le rôle de l'invitation dont elle révèle le code.
export async function membres(evs) {
  const roles = new Map(evs.filter((e) => e.type === "invitation").map((e) => [e.corps.code_hash, e.corps.role]));
  const genese = evs.find((e) => e.type === "entreprise");
  const liste = genese ? [{ cle: genese.auteur, nom: genese.corps.responsable, role: "responsable" }] : [];
  for (const e of evs.filter((e) => e.type === "membre"))
    liste.push({ cle: e.auteur, nom: e.corps.nom, role: roles.get(await sha256(normaliser(e.corps.code))) });
  return liste;
}

// Infos publiques du nœud, ou null s'il est injoignable.
export async function infoNoeud() {
  try {
    const r = await fetch("/api/info", { cache: "no-store" });
    return r.ok ? await r.json() : null;
  } catch {
    return null;
  }
}

// Invitation signée par un responsable : seul le hash du code entre dans le
// journal, le code ne circule que dans le lien ou le QR.
export async function creerInvitation(role, idEntreprise) {
  const code = genererCode();
  const valide_heures = 72;
  await emettre("invitation", { code_hash: await sha256(code), role, expire: Date.now() + valide_heures * 3_600_000 });
  const lien = `${location.origin}/#rejoindre=${code}&e=${idEntreprise}&v=2`;
  return { code, lien, valide_heures, qr_svg: role === "noeud" ? null : await qr(lien) };
}

// Le QR est dessiné par le nœud ; sans lui, le code et le lien suffisent.
async function qr(texte) {
  try {
    const id = await identite();
    const ts = Date.now();
    const sig = await signer(id.priv, `POST /api/qr ${ts}`);
    const r = await fetch("/api/qr", {
      method: "POST",
      headers: { "content-type": "application/json", "x-pointage-auth": `${id.cle}.${ts}.${sig}` },
      body: JSON.stringify({ texte }),
    });
    return r.ok ? (await r.json()).qr_svg : null;
  } catch {
    return null;
  }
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
// Le nœud a-t-il rejoint son entreprise ? (faux tant qu'il attend son invitation)
export let noeudRattache = true;

async function verifierNoeud() {
  const r = await fetch("/api/info", { redirect: "manual" });
  if (r.type === "opaqueredirect") return { ok: false, erreur: "Session expirée : recharge la page." };
  const info = await r.json();
  versionAppli = info.version_appli ?? null;
  noeudRattache = !!info.installe;
  const connu = await kvGet("noeud");
  if (connu && info.noeud !== connu) return { ok: false, etranger: true };
  return { ok: true, noeud: info.noeud, installe: !!info.installe };
}

// Crée, signe et met en file un événement. Fonctionne hors ligne.
export async function emettre(type, corps) {
  const id = await identite();
  const ch = (await kvGet("chaine")) || { seq: -1, prec: null };
  const ev = { v: 2, auteur: id.cle, seq: ch.seq + 1, prec: ch.prec, ts: Date.now(), type, corps };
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
    // Nœud vierge qui n'a pas pris l'envoi : rien à lire, et ce n'est pas « appareil inconnu ».
    if (!n.installe && (rejet || !attente.length)) return { ok: false, erreur: `Nœud pas encore rattaché${rejet ? ` : ${rejet}` : "."}` };
    const depuis = (await kvGet("rang")) || 0;
    const ts = Date.now();
    const sig = await signer(id.priv, `GET /api/evenements ${ts}`);
    const r = await fetch(`/api/evenements?depuis=${depuis}`, { headers: { "x-pointage-auth": `${id.cle}.${ts}.${sig}` } });
    const j = await r.json();
    // « pas membre » : le nœud ne connaît pas cette clé (nœud réinitialisé, par exemple).
    if (r.status === 401 && j.erreur === "pas membre")
      return { ok: false, etranger: true, erreur: rejet ? `Refusé par le nœud : ${rejet}` : null };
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
