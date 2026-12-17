// Console web du nœud (ADR 0009) : lecture et export, rien ne s'écrit d'ici.
// Le navigateur ne garde aucune clé : la session est un cookie HttpOnly posé
// par le nœud après qu'un responsable a signé le défi avec son téléphone.
import * as O from "./outils.js";

const app = document.getElementById("app");
const S = (d, w = 2) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`;
const P = {
  chat: S('<path d="M4 5h16v11H9l-5 4z"/>'),
  heures: S('<circle cx="12" cy="12" r="8.5"/><path d="M12 7v5l3.5 2"/>'),
  equipe: S('<circle cx="9" cy="9" r="3.2"/><path d="M3.5 19c.6-3 2.8-4.5 5.5-4.5s4.9 1.5 5.5 4.5"/><circle cx="17" cy="8" r="2.5"/><path d="M16 13.6c2.3 0 4 1.3 4.5 3.9"/>'),
  noeud: S('<rect x="4" y="4" width="16" height="6.5" rx="1.5"/><rect x="4" y="13.5" width="16" height="6.5" rx="1.5"/><path d="M8 7.2h.01M8 16.8h.01"/>', 2.2),
  fermer: S('<path d="M6 6l12 12M18 6L6 18"/>', 2.2),
  retour: S('<path d="M15 5l-7 7 7 7"/>', 2.4),
  gauche: S('<path d="M15 5l-7 7 7 7"/>', 2.4),
  droite: S('<path d="M9 5l7 7-7 7"/>', 2.4),
};
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const JOURS = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
const MOIS = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
const jourCourt = (d) => `${JOURS[d.getDay()]} ${d.getDate()}`;
const dateCourte = (ms) => { const d = new Date(ms); return `${d.getDate()} ${MOIS[d.getMonth()]}`; };
const hhmm = (ms) => new Date(ms).toLocaleTimeString("fr-FR", { hour: "numeric", minute: "2-digit" });
function ilYa(ms) {
  if (!ms) return "jamais";
  const min = Math.max(0, Math.round((Date.now() - ms) / 60000));
  if (min < 1) return "à l'instant";
  if (min < 60) return `il y a ${min} min`;
  if (min < 1440) return `il y a ${Math.round(min / 60)} h`;
  return `il y a ${Math.round(min / 1440)} j`;
}
const octets = (n) => (n > 1e9 ? `${(n / 1e9).toFixed(1)} Go` : n > 1e6 ? `${Math.round(n / 1e6)} Mo` : `${Math.round(n / 1e3)} ko`);

let D = null; // données du nœud (/api/console/donnees)
let E = null; // état du nœud (/api/console/etat)
let st = { vue: "heures", canal: null, membre: null, per: "semaine", dec: 0, ch: "tous", sel: null, ouvert: false, rech: "" };
let connexion = null; // { defi, secret, qr, expire, erreur }

// ---------- accès au nœud ----------
async function api(chemin, options = {}) {
  const r = await fetch("/api/console/" + chemin, { credentials: "same-origin", ...options });
  if (r.status === 401 || r.status === 403) {
    D = null;
    throw new Error("session");
  }
  const corps = await r.json().catch(() => ({}));
  if (!r.ok && r.status !== 202) throw new Error(corps.erreur || "nœud injoignable");
  return { statut: r.status, corps };
}

async function charger() {
  try {
    D = (await api("donnees")).corps;
    if (st.vue === "noeud") E = (await api("etat")).corps;
  } catch (e) {
    if (e.message !== "session") return toast(e.message);
  }
  rendre();
}

async function nouveauDefi() {
  try {
    const r = await fetch("/api/console/defi", { method: "POST" });
    if (r.status === 409) return vierge();
    const c = await r.json();
    if (!r.ok) throw new Error(c.erreur || "nœud injoignable");
    connexion = { defi: c.defi, secret: c.secret, qr: c.qr_svg, expire: Date.now() + c.valable_ms - 5000, entreprise: c.entreprise };
  } catch (e) {
    connexion = { erreur: e.message };
  }
  rendre();
}

/** Code de rattachement saisi, lu dans les logs du nœud (ADR 0010). */
let codeNoeud = "";

/** Nœud vierge (ADR 0010) : QR de rattachement, valable 10 min après le démarrage, une fois le code saisi. */
async function vierge() {
  try {
    const code = codeNoeud ? "&code=" + encodeURIComponent(codeNoeud) : "";
    const r = await fetch("/api/console/rattachement?origine=" + encodeURIComponent(location.origin) + code);
    const c = await r.json();
    if (r.status === 409) { connexion = null; codeNoeud = ""; return; }
    if (r.status === 403 && codeNoeud) {
      codeNoeud = "";
      connexion = { vierge: true, ouvert: true, attendCode: true, erreurCode: c.erreur, reste: connexion?.reste || 0 };
      return rendre();
    }
    if (!r.ok) throw new Error(c.erreur || "nœud injoignable");
    connexion = { vierge: true, ouvert: c.ouvert, attendCode: !!c.code_requis, qr: c.qr_svg, reste: c.reste_ms, expire: 0 };
  } catch (e) {
    connexion = { erreur: e.message };
  }
  rendre();
}

/** Codes affichés d'affilée sans scan ; au-delà, on attend un clic pour ne pas interroger le nœud sans fin. */
const CODES_MAX = 5;
/** Des données sont arrivées pendant la lecture d'un détail : à recharger en le fermant. */
let aRecharger = false;
let codesAffiches = 0;

/** Attend le scan : le nœud répond 202 tant que le téléphone n'a pas signé. Rien quand l'onglet est caché. */
async function attendreScan() {
  if (D || document.visibilityState !== "visible" || connexion?.enPause || connexion?.attendCode) return;
  const perime = !connexion || connexion.erreur || connexion.vierge || Date.now() > connexion.expire;
  if (perime && connexion?.defi && ++codesAffiches >= CODES_MAX) {
    connexion = { enPause: true, entreprise: connexion.entreprise };
    return rendre();
  }
  if (perime) await nouveauDefi();
  else if (connexion.defi) {
    try {
      const r = await fetch("/api/console/session", {
        method: "POST", headers: { "content-type": "application/json" },
        body: JSON.stringify({ defi: connexion.defi, secret: connexion.secret }),
      });
      if (r.status === 200) { connexion = null; codesAffiches = 0; return charger(); }
      if (r.status === 410) await nouveauDefi();
    } catch { /* réseau coupé : on réessaie au prochain tour */ }
  }
}

// ---------- données dérivées ----------
/** Le nœud, même retiré (ADR 0013), n'est pas une personne. */
const estNoeud = (m) => m.role === "noeud" || m.retrait?.role_avant === "noeud";
const membres = () => D.membres.filter((m) => !estNoeud(m));
/** Membres en place d'abord, retirés à la fin. */
const parRetrait = (l) => [...l].sort((a, b) => !!a.retrait - !!b.retrait);
const ROLES = { responsable: "Responsable", technicien: "Technicien", noeud: "Nœud", retire: "Retiré" };
const nom = (cle) => D.membres.find((m) => m.cle === cle)?.nom || "?";
const lesChantiers = () => O.chantiers(D.evenements);
const chantier = (id) => lesChantiers().find((c) => c.id === id);
const journeesEffectives = () => new Map(D.journees.map((j) => [j.hash, j]));

/** Événements d'un fil : ceux du canal, et les corrections de ses pointages. */
function fil(id) {
  const du = D.evenements.filter((e) => e.hash === id || e.corps?.canal === id);
  const hashes = new Set(du.map((e) => e.hash));
  return D.evenements.filter((e) => du.includes(e) || (e.type === "correction" && hashes.has(e.corps?.ref)));
}

function apercu(e) {
  const c = e.corps || {}, qui = nom(e.auteur);
  switch (e.type) {
    case "canal.creation": return `Chantier créé par ${qui}`;
    case "canal.cloture": return `Clôturé par ${qui}`;
    case "canal.reouverture": return `Rouvert par ${qui}`;
    case "correction": return `${qui} : correction (${c.motif || ""})`;
    case "pointage.journee": return `${qui} : pointage du ${O.jourLisible(c.jour)}`;
    case "message.texte": return `${qui} : ${c.texte}`;
    case "message.photo": return `${qui} : Photo${c.legende ? " · " + c.legende : ""}`;
    default: return `${qui} : ${c.apercu || "contenu à mettre à jour"}`;
  }
}

// ---------- rendu ----------
function rendre() {
  if (!D) return (app.innerHTML = ecranConnexion());
  app.innerHTML = rail() + gauche() + droite() + panneau();
  app.classList.toggle("ouvert", st.ouvert || !["chantiers", "equipe"].includes(st.vue));
  const f = app.querySelector(".fil");
  if (f) f.scrollTop = f.scrollHeight;
}

function ecranRattachement(c) {
  if (!c.ouvert)
    return `<div class="connex"><div class="bloc"><div><h2>Nœud vierge</h2>
      <p>Le rattachement par QR n'est possible que dans les 10 min après le démarrage du nœud.</p>
      <ol><li>Redémarre le nœud</li><li>Recharge cette page</li><li>Scanne le code depuis l'appli</li></ol>
      <small>Autre voie : un code d'invitation « nœud » dans POINTAGE_INVITATION.</small></div></div></div>`;
  const min = Math.max(1, Math.ceil(c.reste / 60000));
  if (c.attendCode)
    return `<div class="connex"><div class="bloc"><div><h2>Rattacher ce nœud</h2>
      <ol><li>Saisis le code du nœud</li><li>Scanne le QR depuis l'appli</li></ol>
      <form class="code" data-form="code-noeud"><input class="champ" id="code-noeud" placeholder="Code du nœud" maxlength="6" autocomplete="off" spellcheck="false" autofocus><button class="btn3 or">Continuer</button></form>
      <small>${c.erreurCode ? esc(c.erreurCode[0].toUpperCase() + c.erreurCode.slice(1)) + ". " : ""}Le code est dans les logs du nœud : docker logs pointage. Valable encore ${min} min.</small></div></div></div>`;
  return `<div class="connex"><div class="bloc"><div><h2>Rattacher ce nœud</h2>
    <ol><li>Ouvre Pointage sur le téléphone d'un responsable</li><li>Réglages, puis <b>Scanner le code du nœud</b></li><li>Vérifie l'adresse affichée, puis confirme</li></ol>
    <small>Le nœud recevra tout le journal de l'entreprise. Code valable encore ${min} min.</small></div>
    <div class="qr">${c.qr}</div></div></div>`;
}

function ecranConnexion() {
  const c = connexion || {};
  if (c.vierge) return ecranRattachement(c);
  return `<div class="connex"><div class="bloc"><div><h2>${esc(c.entreprise || "Pointage")}</h2>
    <ol><li>Ouvre Pointage sur ton téléphone</li><li>Réglages, puis <b>Scanner le code du nœud</b></li><li>Confirme sur le téléphone</li></ol>
    <small>Réservé aux responsables. Rien n'est enregistré dans ce navigateur, à part un cookie de session de 12 h.</small>
    ${c.erreur ? `<p class="erreur">${esc(c.erreur)}</p>` : ""}</div>
    <div class="qr">${c.enPause ? `<button class="btn2" data-act="nouveau-code">Afficher un code</button>` : c.qr || ""}</div></div></div>`;
}

const rail = () => `<nav class="rail">${[["chantiers", "Chantiers", P.chat], ["heures", "Heures", P.heures], ["equipe", "Équipe", P.equipe]]
  .map(([v, n, i]) => `<button data-vue="${v}" class="${st.vue === v ? "actif" : ""}">${i}${n}</button>`).join("")}
  <button class="bas ${st.vue === "noeud" ? "actif" : ""}" data-vue="noeud">${P.noeud}Nœud</button></nav>`;

const cob = (t, s, actions = "", ret = true) =>
  `<div class="cob">${ret ? `<button class="ib ret" data-act="retour" aria-label="Retour">${P.retour}</button>` : ""}<div class="t"><b>${t}</b>${s ? `<small>${s}</small>` : ""}</div>${actions}</div>`;
const qui = () => `<span class="moi-co">${esc(nom(D.moi))} · responsable</span><button class="btn3" data-act="deco">Déconnecter</button>`;

function gauche() {
  if (st.vue === "chantiers") {
    const q = st.rech.toLowerCase();
    const l = lesChantiers().filter((c) => (c.client + " " + c.detail).toLowerCase().includes(q));
    return `<section class="liste">${cob("Chantiers", esc(D.entreprise), "", false)}
      <div class="recherche"><input class="champ" id="rech" placeholder="Rechercher un chantier" value="${esc(st.rech)}"></div>
      <div class="defile">${l.map((c) => {
        const f = fil(c.id), e = f[f.length - 1];
        return `<button class="ligne ${c.clos ? "clos" : ""} ${st.canal === c.id ? "sel" : ""}" data-canal="${esc(c.id)}"><span class="av">${esc(c.client[0] || "?")}</span>
          <span class="cc"><span class="l1"><span>${esc(c.client)}</span><span class="hr">${e ? dateCourte(e.ts) : ""}</span></span>
          <span class="l2"><span>${esc(c.clos ? "Chantier clôturé" : e ? apercu(e) : c.detail)}</span></span></span></button>`;
      }).join("") || '<p class="sect">Aucun chantier.</p>'}</div></section>`;
  }
  if (st.vue === "equipe")
    return `<section class="liste">${cob("Équipe", esc(D.entreprise), "", false)}<div class="defile"><div class="sect">Membres</div>
      ${parRetrait(D.membres).map((m) => `<button class="ligne ${m.retrait ? "clos" : ""} ${st.membre === m.cle ? "sel" : ""}" data-membre="${esc(m.cle)}">
        <span class="av ${m.role === "noeud" ? "neutre" : ""}">${esc((m.nom || "?")[0])}</span><span class="cc"><span class="l1"><span>${esc(estNoeud(m) ? "Nœud de l'entreprise" : m.nom)}</span>
        <span class="role ${m.role === "responsable" ? "resp" : ""}">${ROLES[m.role] || esc(m.role)}</span></span>
        <span class="l2"><span>${m.retrait ? "retiré le " + dateCourte(m.retrait.le) : m.role === "noeud" ? "Archive et relais" : "vu " + ilYa(m.dernier)}</span></span></span></button>`).join("")}
      <p class="note note-bloc">Inviter, changer un rôle et retirer un membre se font depuis un téléphone de responsable : ce sont des actes signés.</p></div></section>`;
  return "";
}

function bulle(e, i, jm) {
  const c = e.corps || {};
  let corps;
  if (e.type === "pointage.journee") {
    const j = jm.get(e.hash);
    corps = j
      ? `<div class="hh">${O.heure(j.depart)} – ${O.heure(j.retour)}</div><div class="ss">${O.hesp(j.sur_site_min)} sur site${j.corrige ? " · corrigé" : ""}</div>
         <div class="d">Départ ${esc(O.lieu(j.lieu_depart).toLowerCase())}, retour ${esc(O.lieu(j.lieu_retour).toLowerCase())} · trajets ${O.hmc(j.trajet_aller_min + j.trajet_retour_min) || "0"} · pause ${j.pause_min} min${j.motifs.length ? " · " + esc(j.motifs.join(", ")) : ""}</div>`
      : `<div class="hh annule">Pointage du ${esc(O.jourLisible(c.jour))}</div><div class="ss">annulé</div>`;
    return `<div class="b lui pt" data-i="${i}">${corps}</div><div class="h g" id="h${i}">${hhmm(e.ts)}</div>`;
  }
  if (e.type === "message.photo")
    corps = `<img alt="" loading="lazy" src="/api/console/fichiers/${esc(c.fichier)}">${c.legende ? `<div class="lg">${esc(c.legende)}</div>` : ""}`;
  else corps = esc(e.type === "message.texte" ? c.texte : c.apercu || "Contenu pas encore pris en charge.");
  return `<div class="b lui ${e.type === "message.photo" ? "ph" : ""}" data-i="${i}">${corps}</div><div class="h g" id="h${i}">${hhmm(e.ts)}</div>`;
}

function rendreFil(id) {
  const jm = journeesEffectives();
  let x = "", prec = "", jourPrec = "";
  fil(id).forEach((e, i) => {
    const j = new Date(e.ts).toDateString();
    if (j !== jourPrec) { x += `<div class="jour">${jourCourt(new Date(e.ts))} ${MOIS[new Date(e.ts).getMonth()]}</div>`; jourPrec = j; prec = ""; }
    if (["canal.creation", "canal.cloture", "canal.reouverture", "correction"].includes(e.type)) {
      x += `<div class="sys">${esc(apercu(e))}</div>`; prec = ""; return;
    }
    if (e.auteur !== prec) x += `<div class="nom">${esc(nom(e.auteur))}</div>`;
    prec = e.auteur;
    x += bulle(e, i, jm);
  });
  return x;
}

function droite() {
  if (st.vue === "chantiers") {
    const c = chantier(st.canal);
    if (!c) return `<section class="main"><div class="vide">Choisis un chantier.</div></section>`;
    const total = D.journees.filter((j) => j.canal === c.id).reduce((s, j) => s + j.sur_site_min, 0);
    return `<section class="main">${cob(esc(c.client), `${esc(c.detail)}${c.detail ? " · " : ""}${O.hesp(total)} pointées`, `<button class="btn3" data-act="rapport">Rapport</button>`)}
      <div class="fil">${rendreFil(c.id)}</div>
      <div class="lect"><span>Lecture seule. On écrit et on pointe depuis le téléphone.</span><button class="btn3" data-act="csv-chantier">Exporter les heures</button></div></section>`;
  }
  if (st.vue === "heures") return heures();
  if (st.vue === "equipe") return fiche();
  return noeud();
}

/** Journées d'une période, filtrées par chantier. */
function journeesPeriode(du, au) {
  return D.journees.filter((j) => j.jour >= du && j.jour <= au && (st.ch === "tous" || j.canal === st.ch));
}

function heures() {
  const cols = O.colonnes(st.per, st.dec);
  const du = cols[0].du, au = cols[cols.length - 1].au;
  const ms = membres();
  const somme = (cle, c) => journeesPeriode(c.du, c.au).filter((j) => j.auteur === cle);
  const titre = st.per === "semaine"
    ? `${cols[0].d.getDate()} – ${dateCourte(cols[6].d.getTime())}`
    : `${MOIS[cols[0].d.getMonth()]} ${cols[0].d.getFullYear()}`;
  const ent = cols.map((c) => `<th>${st.per === "semaine" ? jourCourt(c.d) : `${c.d.getDate()}–${O.date(c.au).getDate()}`}</th>`).join("");
  const lignes = ms.map((m) => {
    let t = 0;
    const tds = cols.map((c, i) => {
      const js = somme(m.cle, c), min = js.reduce((s, j) => s + j.sur_site_min, 0);
      t += min;
      const k = m.cle + ":" + i;
      return `<td class="${min ? "c" : "v"} ${st.sel === k ? "sel" : ""}" ${min ? `data-cel="${esc(k)}"` : ""}>${min ? O.hmc(min) + (js.some((j) => j.corrige) ? '<span class="cor" title="corrigé"></span>' : "") : "–"}</td>`;
    }).join("");
    return `<tr><td>${esc(m.nom)}</td>${tds}<td class="tt">${O.hmc(t) || "–"}</td></tr>`;
  }).join("");
  const tot = cols.map((c) => journeesPeriode(c.du, c.au).reduce((s, j) => s + j.sur_site_min, 0));
  return `<section class="main">${cob("Heures sur site", esc(D.entreprise), qui(), false)}<div class="grille">
    <div class="barreh"><div class="seg"><button class="${st.per === "semaine" ? "on" : ""}" data-per="semaine">Semaine</button><button class="${st.per === "mois" ? "on" : ""}" data-per="mois">Mois</button></div>
      <button class="pas" data-dec="-1" aria-label="Précédent">${P.gauche}</button><h2>${titre}</h2><button class="pas" data-dec="1" aria-label="Suivant">${P.droite}</button>
      <select id="fch"><option value="tous">Tous les chantiers</option>${lesChantiers().map((c) => `<option value="${esc(c.id)}" ${st.ch === c.id ? "selected" : ""}>${esc(c.client)}${c.detail ? " · " + esc(c.detail) : ""}</option>`).join("")}</select>
      <span class="esp"></span><button class="btn3 or" data-act="csv" data-du="${du}" data-au="${au}">Exporter CSV</button></div>
    <div class="scroll"><table><thead><tr><th>Membre</th>${ent}<th class="tt">Total</th></tr></thead><tbody>${lignes}
      <tr><td>Équipe</td>${tot.map((t) => `<td>${O.hmc(t) || "–"}</td>`).join("")}<td class="tt">${O.hmc(tot.reduce((a, b) => a + b, 0)) || "–"}</td></tr></tbody></table></div>
    <p class="note note-sous">Temps sur site calculé par le nœud depuis les pointages signés. <span class="cor"></span> pointage corrigé, l'original reste dans le journal. Trajets et pauses dans l'export.</p></div></section>`;
}

function panneau() {
  if (st.vue !== "heures" || !st.sel) return "";
  const [cle, i] = st.sel.split(":");
  const c = O.colonnes(st.per, st.dec)[+i];
  if (!c) return "";
  const js = journeesPeriode(c.du, c.au).filter((j) => j.auteur === cle);
  const quand = st.per === "semaine" ? `${jourCourt(c.d)} ${MOIS[c.d.getMonth()]}` : `du ${c.d.getDate()} au ${O.date(c.au).getDate()} ${MOIS[c.d.getMonth()]}`;
  return `<aside class="pan"><div class="cob"><button class="ib" data-act="fermer" aria-label="Fermer">${P.fermer}</button>
    <div class="t"><b>${esc(nom(cle))} · ${quand}</b><small class="discret">${js.length} pointage${js.length > 1 ? "s" : ""}</small></div></div>
    <div class="form">${js.map((j) => {
      const ch = chantier(j.canal), ev = D.evenements.find((e) => e.hash === j.hash);
      return `<div class="lab">${esc(O.jourLisible(j.jour))} · ${esc(j.brouillon ? "À rattacher" : ch?.client || "?")}</div>
      <div class="total"><div><small>Temps sur site</small><span class="gr">${O.hmc(j.sur_site_min) || "0h00"}</span></div><div><small>Amplitude</small><span class="pt2">${O.hmc(j.amplitude_min)}</span></div></div>
      <div class="carte"><div class="kv"><span>Départ</span><span>${O.heure(j.depart)} · ${esc(O.lieu(j.lieu_depart).toLowerCase())}</span></div>
        <div class="kv"><span>Retour</span><span>${O.heure(j.retour)} · ${esc(O.lieu(j.lieu_retour).toLowerCase())}</span></div>
        <div class="kv"><span>Trajets</span><span>${j.trajet_aller_min} + ${j.trajet_retour_min} min</span></div><div class="kv"><span>Pause</span><span>${j.pause_min} min</span></div></div>
      ${j.corrige ? `<div class="carte"><div class="kv"><span>Corrigé</span><span>${esc(j.motifs.join(", "))}</span></div></div>` : ""}
      <div class="carte"><div class="kv"><span>Signé par</span><span>${esc(nom(j.auteur))}</span></div><div class="kv"><span>Reçu par le nœud</span><span>${ev ? dateCourte(ev.recu_le) + " " + hhmm(ev.recu_le) : "?"}</span></div></div>
      ${j.note ? `<div class="carte"><div class="kv"><span>Note</span><span>${esc(j.note)}</span></div></div>` : ""}
      ${j.brouillon ? "" : `<button class="btn2" data-act="voirfil" data-c="${esc(j.canal)}">Voir dans le fil</button>`}`;
    }).join("")}</div></aside>`;
}

function fiche() {
  const m = D.membres.find((x) => x.cle === st.membre) || membres()[0];
  if (!m) return `<section class="main"><div class="vide">Aucun membre.</div></section>`;
  const c = O.colonnes("semaine", 0);
  const js = D.journees.filter((j) => j.auteur === m.cle && j.jour >= c[0].du && j.jour <= c[6].au);
  const role = ROLES[m.role] || m.role;
  const r = m.retrait;
  return `<section class="main">${cob(esc(m.nom), r ? "retiré le " + dateCourte(r.le) : "vu " + ilYa(m.dernier), qui())}<div class="fiche">
    <span class="av gros ${m.role === "noeud" ? "neutre" : ""}">${esc((m.nom || "?")[0])}</span><h2>${esc(estNoeud(m) ? "Nœud de l'entreprise" : m.nom)}</h2>
    <div class="c">${r ? `Retiré le ${dateCourte(r.le)} par ${esc(nom(r.par))} · membre du ${dateCourte(m.depuis)} au ${dateCourte(r.le)}` : `${esc(role)} · membre depuis le ${dateCourte(m.depuis)}`}</div>
    ${r ? '<div class="carte"><div class="kv"><span>Heures</span><span>restent dans les exports</span></div></div>' : m.role === "noeud" ? '<p class="note">Pair muet : il archive, vérifie et relaie. Il ne crée rien et ne signe pour personne.</p>' : `
    <div class="etatn"><div><b>${O.hmc(js.reduce((s, j) => s + j.sur_site_min, 0)) || "0h00"}</b><small>sur site cette semaine</small></div>
      <div><b>${new Set(js.map((j) => j.jour)).size}</b><small>jours pointés</small></div><div><b>${ilYa(m.dernier)}</b><small>dernier envoi reçu</small></div></div>`}
    <div class="lab">Clé de l'appareil</div><div class="carte"><div class="kv"><span>Empreinte</span><span>${esc(m.cle.slice(0, 4))} · ${esc(m.cle.slice(4, 8))} · ${esc(m.cle.slice(8, 12))}</span></div></div></div></section>`;
}

function noeud() {
  if (!E) return `<section class="main">${cob("Nœud", esc(D.entreprise), qui(), false)}<div class="vide">Chargement…</div></section>`;
  const i = E.integrite;
  return `<section class="main">${cob("Nœud", esc(D.entreprise), qui(), false)}<div class="fiche">
    <div class="etatn"><div><b class="${i.ok ? "integre" : "incoherent"}">${i.ok ? "Intègre" : "Incohérent"}</b><small>${i.ok ? "journal revérifié à l'instant" : esc(i.erreur)}</small></div>
      <div><b>${D.evenements.length}</b><small>événements</small></div><div><b>${octets(E.journal_octets)}</b><small>journal</small></div>
      <div><b>${octets(E.fichiers.octets)}</b><small>${E.fichiers.nombre} photo${E.fichiers.nombre > 1 ? "s" : ""}</small></div></div>
    <div class="lab">Appareils</div><div class="carte">${membres().filter((m) => !m.retrait).map((m) => `<div class="kv"><span>${esc(m.nom)}</span><span>${ilYa(m.dernier)}</span></div>`).join("")}</div>
    <div class="lab">Sessions de la console</div><div class="carte">${E.sessions.map((s) => `<div class="kv"><span>${esc(s.nom || "?")}${s.courante ? " · ce navigateur" : ""}</span>
      ${s.courante ? `<span>jusqu'au ${dateCourte(s.expire)} ${hhmm(s.expire)}</span>` : `<button class="btn3" data-fermer="${esc(s.id)}">Fermer</button>`}</div>`).join("")}</div>
    <div class="lab">Version</div><div class="carte"><div class="kv"><span>Nœud</span><span>${esc(E.version)}</span></div></div>
    <p class="note">Le nœud archive, vérifie et relaie. Il ne crée rien et ne signe pour personne.</p></div></section>`;
}

// ---------- exports ----------
function telecharger(nomFichier, texte) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob(["﻿" + texte], { type: "text/csv;charset=utf-8" }));
  a.download = nomFichier;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}
// Un brouillon (ADR 0018) n'a pas encore de chantier.
const libelleChantier = (id) => { if (!id) return "À rattacher"; const c = chantier(id); return c ? c.client + (c.detail ? " · " + c.detail : "") : "?"; };

function rapport() {
  const c = chantier(st.canal);
  const js = D.journees.filter((j) => j.canal === c.id);
  const msgs = fil(c.id).filter((e) => e.type.startsWith("message."));
  document.getElementById("rapport").innerHTML = `<h1>${esc(c.client)}</h1><div>${esc(c.detail)}</div><div>${esc(D.entreprise)} · édité le ${new Date().toLocaleDateString("fr-FR")}</div>
    <h2>Heures</h2><table><thead><tr><th>Jour</th><th>Membre</th><th>Horaires</th><th>Trajets</th><th>Pause</th><th>Sur site</th></tr></thead><tbody>
    ${js.map((j) => `<tr><td>${esc(O.jourLisible(j.jour))}</td><td>${esc(nom(j.auteur))}</td><td>${O.heure(j.depart)} – ${O.heure(j.retour)}</td><td>${j.trajet_aller_min + j.trajet_retour_min} min</td><td>${j.pause_min} min</td><td>${O.hesp(j.sur_site_min)}${j.corrige ? " (corrigé)" : ""}</td></tr>`).join("")}
    <tr><td colspan="5"><b>Total</b></td><td><b>${O.hesp(js.reduce((s, j) => s + j.sur_site_min, 0))}</b></td></tr></tbody></table>
    <h2>Fil</h2>${msgs.map((e) => `<div class="msg"><b>${esc(nom(e.auteur))}</b>, ${dateCourte(e.ts)} ${hhmm(e.ts)} : ${e.type === "message.texte" ? esc(e.corps.texte) : e.type === "message.photo" ? `photo${e.corps.legende ? " · " + esc(e.corps.legende) : ""}<br><img alt="" src="/api/console/fichiers/${esc(e.corps.fichier)}">` : esc(e.corps.apercu || "")}</div>`).join("")}`;
  const imgs = [...document.querySelectorAll("#rapport img")];
  Promise.all(imgs.map((i) => (i.complete ? 0 : new Promise((r) => { i.onload = i.onerror = r; })))).then(() => window.print());
}

// ---------- interactions ----------
function toast(t) {
  const d = document.createElement("div");
  d.className = "toast";
  d.textContent = t;
  app.append(d);
  setTimeout(() => d.remove(), 2200);
}

app.addEventListener("click", async (ev) => {
  const q = (s) => ev.target.closest(s);
  let b;
  if ((b = q("[data-vue]"))) {
    st = { ...st, vue: b.dataset.vue, sel: null, ouvert: false };
    if (st.vue === "noeud") { E = null; rendre(); return charger(); }
    return rendre();
  }
  if ((b = q("[data-canal]"))) { st.canal = b.dataset.canal; st.ouvert = true; return rendre(); }
  if ((b = q("[data-membre]"))) { st.membre = b.dataset.membre; st.ouvert = true; return rendre(); }
  if ((b = q("[data-per]"))) { st.per = b.dataset.per; st.dec = 0; st.sel = null; return rendre(); }
  if ((b = q("[data-dec]"))) { st.dec += +b.dataset.dec; st.sel = null; return rendre(); }
  if ((b = q("[data-cel]"))) { st.sel = b.dataset.cel; return rendre(); }
  if ((b = q("[data-i]"))) { document.getElementById("h" + b.dataset.i)?.classList.toggle("vu"); b.classList.toggle("ouv"); return; }
  if ((b = q("[data-fermer]"))) {
    try { await api(`sessions/${encodeURIComponent(b.dataset.fermer)}/fermer`, { method: "POST" }); toast("Session fermée"); } catch (e) { toast(e.message); }
    return charger();
  }
  if (!(b = q("[data-act]"))) return;
  const a = b.dataset.act;
  if (a === "retour") { st.ouvert = false; rendre(); }
  if (a === "nouveau-code") { connexion = null; codesAffiches = 0; attendreScan(); }
  if (a === "fermer") fermerDetail();
  if (a === "voirfil") { st = { ...st, vue: "chantiers", canal: b.dataset.c, sel: null, ouvert: true }; rendre(); }
  if (a === "deco") { await fetch("/api/console/deconnexion", { method: "POST" }).catch(() => {}); D = null; connexion = null; attendreScan(); rendre(); }
  if (a === "csv") telecharger(`heures-${b.dataset.du}-${b.dataset.au}.csv`, O.csv(journeesPeriode(b.dataset.du, b.dataset.au), nom, libelleChantier));
  if (a === "csv-chantier") {
    const c = chantier(st.canal);
    telecharger(`heures-${c.client.replace(/[^\p{L}\p{N}]+/gu, "-")}.csv`, O.csv(D.journees.filter((j) => j.canal === c.id), nom, libelleChantier));
  }
  if (a === "rapport") rapport();
});
app.addEventListener("input", (ev) => {
  if (ev.target.id !== "rech") return;
  st.rech = ev.target.value;
  const p = ev.target.selectionStart;
  rendre();
  const n = document.getElementById("rech");
  n.focus();
  n.setSelectionRange(p, p);
});
app.addEventListener("submit", (ev) => {
  if (ev.target.dataset.form !== "code-noeud") return;
  ev.preventDefault();
  codeNoeud = document.getElementById("code-noeud").value.trim().toUpperCase();
  if (codeNoeud) vierge();
});
app.addEventListener("change", (ev) => { if (ev.target.id === "fch") { st.ch = ev.target.value; st.sel = null; rendre(); } });
document.addEventListener("keydown", (ev) => { if (ev.key === "Escape" && st.sel) fermerDetail(); });

function fermerDetail() {
  st.sel = null;
  rendre();
  if (aRecharger) { aRecharger = false; charger(); }
}

// L'ancienne PWA de test a pu laisser un service worker : sw.js le désinstalle.
navigator.serviceWorker?.getRegistrations().then((rs) => rs.forEach((r) => r.update()));

// Connexion : on essaie la session existante, sinon on affiche le QR.
charger().then(() => { if (!D) attendreScan(); });
setInterval(() => (D ? null : attendreScan()), 2000);
ecouter();

/**
 * Attente longue : le nœud répond dès qu'il admet un événement (ou au bout de 25 s), et la
 * console recharge aussitôt. Pendant la lecture d'un détail, le rechargement attend sa fermeture.
 */
async function ecouter() {
  const pause = (ms) => new Promise((ok) => setTimeout(ok, ms));
  let version = null;
  for (;;) {
    if (!D || document.visibilityState !== "visible") { await pause(2000); continue; }
    try {
      const { corps } = await api("attendre" + (version === null ? "" : "?depuis=" + version));
      if (version !== null && corps.version !== version) {
        if (st.sel) aRecharger = true;
        else await charger();
      }
      version = corps.version;
    } catch (e) {
      if (e.message === "session") rendre();
      await pause(5000);
    }
  }
}
