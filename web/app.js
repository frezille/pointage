import * as S from "./stockage.js";
import * as H from "./heures.js";

const $ = (s) => document.querySelector(s);
const h = (tag, attrs = {}, ...enfants) => {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else if (v !== false && v != null) e.setAttribute(k, v === true ? "" : v);
  }
  for (const c of enfants.flat()) if (c != null && c !== false) e.append(c);
  return e;
};
const heure = (t) => new Date(t).toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
const date = (t) => new Date(t).toLocaleDateString("fr-FR", { weekday: "short", day: "numeric", month: "short" });
const LIEUX = { atelier: "Atelier", domicile: "Domicile", chantier: "Autre chantier", autre: "Autre" };
const RAPPEL_HEURES = 10;

let moi = null;
let evs = [];
let vue = "pointer";
let semaine = H.lundi(Date.now()).getTime();
let message = null;
let etranger = false; // cet appareil n'est pas membre du nœud joint

// ---------- état dérivé du journal ----------
function canaux() {
  const m = new Map();
  for (const e of evs) {
    if (e.type === "canal.creation") m.set(e.hash, { id: e.hash, ...e.corps, cree: e.ts, clos: false });
    if (e.type === "canal.cloture" && m.has(e.corps.canal)) m.get(e.corps.canal).clos = true;
    if (e.type === "canal.reouverture" && m.has(e.corps.canal)) m.get(e.corps.canal).clos = false;
  }
  return m;
}
const nomCanal = (id) => {
  const c = canaux().get(id);
  return c ? `${c.client}${c.site ? " · " + c.site : ""}` : "canal inconnu";
};
function entreprise() {
  return [...evs].reverse().find((e) => e.type === "entreprise")?.corps.nom;
}
function membres() {
  return evs.filter((e) => e.type === "membre").map((e) => e.corps);
}

async function recharger() {
  evs = await S.evenements();
  rendre();
}

async function synchro() {
  const r = await S.synchroniser();
  etranger = !!r.etranger;
  message = r.ok || r.horsLigne || r.etranger ? null : r.erreur;
  await recharger();
}

// ---------- pointage ----------
async function pointer(evenement, corps = {}) {
  await S.emettre("pointage", { evenement, ...corps });
  if (navigator.vibrate) navigator.vibrate(60);
  await recharger();
  synchro();
}

function choisir(titre, options) {
  return new Promise((ok) => {
    const fermer = (v) => { fond.remove(); ok(v); };
    const fond = h("div", { class: "fond", onclick: (e) => e.target === fond && fermer(null) },
      h("div", { class: "feuille" }, h("h2", {}, titre),
        options.length ? options.map(([v, lib]) => h("button", { class: "gros", onclick: () => fermer(v) }, lib))
          : h("p", {}, "Aucun choix disponible."),
        h("button", { class: "secondaire", onclick: () => fermer(null) }, "Annuler")));
    document.body.append(fond);
  });
}

const canauxOuverts = () => [...canaux().values()].filter((c) => !c.clos).map((c) => [c.id, nomCanal(c.id)]);

async function action(ev, etat) {
  if (ev === "depart") {
    const lieu = await choisir("Départ de…", Object.entries(LIEUX));
    if (!lieu) return;
    const canal = await choisir("Vers quel chantier ?", canauxOuverts());
    if (!canal) return;
    return pointer("depart", { lieu, canal });
  }
  if (ev === "depart_site") {
    const lieu = await choisir("Départ vers…", Object.entries(LIEUX));
    if (!lieu) return;
    return pointer("depart_site", { lieu, canal: etat.canal });
  }
  if (ev === "arrivee_site") {
    let canal = etat.canal;
    if (etat.dest === "chantier") {
      canal = await choisir("Arrivée sur quel chantier ?", canauxOuverts());
      if (!canal) return;
    }
    return pointer("arrivee_site", { canal });
  }
  return pointer(ev, { canal: etat?.canal });
}

function decrireEtat(etat) {
  if (!etat) return "Pas de pointage en cours.";
  const depuis = etat.debut ? ` depuis ${heure(etat.debut)}` : "";
  switch (etat.mode) {
    case "trajet":
      return etat.dest && etat.dest !== "chantier"
        ? `En trajet vers ${LIEUX[etat.dest].toLowerCase()}${depuis}`
        : `En trajet vers ${etat.dest === "chantier" ? "un autre chantier" : nomCanal(etat.canal)}${depuis}`;
    case "travail": return `Au travail · ${nomCanal(etat.canal)}${depuis}`;
    case "pause": return `En pause · ${nomCanal(etat.canal)}${depuis}`;
    case "site": return `Travail terminé · ${nomCanal(etat.canal)}`;
  }
}

function vuePointer() {
  const pts = H.pointagesEffectifs(evs, moi.cle);
  const { etat } = H.rejouer(pts);
  const boutons = H.prochains(etat);
  const pasDeCanal = !canauxOuverts().length;
  const ouvertDepuis = etat?.debut ? (Date.now() - etat.debut) / 3_600_000 : 0;
  const aujourdhui = pts.filter((p) => H.jourCle(p.heure) === H.jourCle(Date.now()));
  return h("section", {},
    h("p", { class: "etat" }, decrireEtat(etat)),
    ouvertDepuis > RAPPEL_HEURES && etat.mode !== "site"
      ? h("p", { class: "alerte" }, `Pointage ouvert depuis plus de ${RAPPEL_HEURES} h. Oubli ? Pointe maintenant puis corrige l'heure dans « Journal ».`) : null,
    pasDeCanal && !etat ? h("p", { class: "alerte" }, moi.role === "responsable"
      ? "Crée d'abord un chantier dans l'onglet « Chantiers »." : "Aucun chantier ouvert : demande au responsable d'en créer un.") : null,
    h("div", { class: "boutons" },
      boutons.map((b, i) => h("button", { class: i === 0 ? "principal" : "gros", disabled: pasDeCanal && b === "depart",
        onclick: () => action(b, etat) }, H.LIBELLES[b]))),
    aujourdhui.length ? h("div", {}, h("h3", {}, "Aujourd'hui"),
      h("ul", { class: "fil" }, aujourdhui.map((p) =>
        h("li", {}, h("b", {}, heure(p.heure)), " ", H.LIBELLES[p.evenement],
          p.lieu ? ` (${LIEUX[p.lieu].toLowerCase()})` : "", p.corrige ? h("span", { class: "tag" }, "corrigé") : null)))) : null);
}

// ---------- semaine ----------
function calculSemaine(cle) {
  const pts = H.pointagesEffectifs(evs, cle);
  const { segments, anomalies } = H.rejouer(pts);
  const debut = semaine, fin = semaine + 7 * 86_400_000;
  const segs = segments.filter((s) => s.debut >= debut && s.debut < fin);
  const ecarts = H.ecartsHorloge(evs, cle).filter((a) => a.heure >= debut && a.heure < fin);
  return { segs, anomalies: anomalies.filter((a) => a.heure >= debut && a.heure < fin), ecarts };
}

function vueSemaine() {
  const { segs, anomalies, ecarts } = calculSemaine(moi.cle);
  const jours = new Map();
  for (const s of segs) {
    const j = H.jourCle(s.debut);
    if (!jours.has(j)) jours.set(j, { t: s.debut, lignes: new Map() });
    const k = `${s.canal}|${s.categorie}`;
    const l = jours.get(j).lignes.get(k) || { canal: s.canal, categorie: s.categorie, min: 0, corrige: false };
    l.min += H.minutes(s);
    l.corrige ||= s.corrige;
    jours.get(j).lignes.set(k, l);
  }
  const totaux = {};
  for (const s of segs) totaux[s.categorie] = (totaux[s.categorie] || 0) + H.minutes(s);
  const nav = (d) => () => { semaine += d * 7 * 86_400_000; rendre(); };
  return h("section", {},
    h("div", { class: "nav" }, h("button", { onclick: nav(-1) }, "‹"),
      h("b", {}, `Semaine du ${date(semaine)}`), h("button", { onclick: nav(1) }, "›")),
    [...jours.entries()].sort().map(([, j]) => h("div", { class: "jour" }, h("h3", {}, date(j.t)),
      h("table", {}, [...j.lignes.values()].map((l) => h("tr", {},
        h("td", {}, H.CATEGORIES[l.categorie], l.corrige ? h("span", { class: "tag" }, "corrigé") : null),
        h("td", { class: "petit" }, nomCanal(l.canal)), h("td", { class: "num" }, H.hm(l.min))))))),
    !segs.length ? h("p", {}, "Rien de pointé cette semaine.") : null,
    segs.length ? h("div", { class: "jour" }, h("h3", {}, "Total semaine"),
      h("table", {}, Object.entries(totaux).map(([c, m]) => h("tr", {}, h("td", {}, H.CATEGORIES[c]), h("td", { class: "num" }, H.hm(m)))))) : null,
    [...anomalies, ...ecarts].length ? h("div", { class: "jour" }, h("h3", {}, "À vérifier"),
      h("ul", {}, [...anomalies, ...ecarts].map((a) => h("li", {}, `${date(a.heure)} ${heure(a.heure)} : ${a.msg}`)))) : null,
    h("button", { class: "gros", onclick: exporterCsv }, "Exporter la semaine (CSV)"),
    moi.role === "responsable" ? h("button", { class: "secondaire", onclick: () => exporterCsv(true) }, "Exporter toute l'équipe (CSV)") : null);
}

function exporterCsv(equipe = false) {
  const cles = equipe === true ? membres().map((m) => m.cle) : [moi.cle];
  const noms = Object.fromEntries(membres().map((m) => [m.cle, m.nom]));
  const cs = canaux();
  // Une cellule qui commence par = + - @ serait exécutée comme formule par le tableur.
  const neutre = (v) => (/^[=+\-@]/.test(v) ? `'${v}` : v);
  const q = (v) => `"${neutre(String(v ?? "")).replaceAll('"', '""')}"`;
  const lignes = [["date", "technicien", "client", "site", "equipement", "categorie", "debut", "fin", "duree_min", "corrige"].join(";")];
  for (const cle of cles) {
    for (const s of calculSemaine(cle).segs) {
      const c = cs.get(s.canal) || {};
      lignes.push([H.jourCle(s.debut), noms[cle], c.client, c.site, c.equipement, s.categorie,
        heure(s.debut), heure(s.fin), H.minutes(s), s.corrige ? "oui" : "non"].map(q).join(";"));
    }
  }
  const blob = new Blob(["﻿" + lignes.join("\r\n")], { type: "text/csv;charset=utf-8" });
  const a = h("a", { href: URL.createObjectURL(blob), download: `heures_${H.jourCle(semaine)}${equipe === true ? "_equipe" : ""}.csv` });
  document.body.append(a); a.click(); a.remove();
}

// ---------- journal & corrections ----------
function lireHeure(base, txt) {
  const m = /^(\d{1,2})[h:](\d{2})?$/.exec(txt.trim());
  if (!m) return null;
  const d = new Date(base);
  d.setHours(+m[1], +(m[2] || 0), 0, 0);
  return d.getTime();
}

function vueJournal() {
  const pts = H.pointagesEffectifs(evs, moi.cle).slice(-40).reverse();
  const corriger = (p) => async () => {
    const txt = prompt(`Heure réelle pour « ${H.LIBELLES[p.evenement]} » du ${date(p.heure)} (ex. 8h25) — laisser vide pour annuler ce pointage :`, "");
    if (txt === null) return;
    const motif = prompt("Motif (court, obligatoire) :", "oubli");
    if (!motif) return;
    if (txt.trim() === "") await S.emettre("correction", { ref: p.hash, annule: true, motif });
    else {
      const t = lireHeure(p.heure, txt);
      if (!t) return alert("Heure non comprise. Format : 8h25");
      await S.emettre("correction", { ref: p.hash, heure_reelle: t, motif });
    }
    await recharger(); synchro();
  };
  return h("section", {},
    h("button", { class: "gros", onclick: oubli }, "Déclarer un pointage oublié"),
    h("ul", { class: "fil" }, pts.map((p) => h("li", {},
      h("b", {}, `${date(p.heure)} ${heure(p.heure)}`), " ", H.LIBELLES[p.evenement],
      p.lieu ? ` (${LIEUX[p.lieu].toLowerCase()})` : "", h("span", { class: "petit" }, ` · ${nomCanal(p.canal)}`),
      p.corrige ? h("div", { class: "petit" }, `Corrigé : ${p.motifs.join(", ")}${p.oubli ? ` (saisi le ${date(p.heure_saisie)} à ${heure(p.heure_saisie)})` : ""}`) : null,
      h("button", { class: "lien", onclick: corriger(p) }, "Corriger")))));
}

async function oubli() {
  const ev = await choisir("Quel pointage as-tu oublié ?", Object.entries(H.LIBELLES));
  if (!ev) return;
  const jour = prompt("Quel jour ? (AAAA-MM-JJ, vide = aujourd'hui)", H.jourCle(Date.now()));
  if (jour === null) return;
  const txt = prompt("À quelle heure ? (ex. 8h25)");
  if (!txt) return;
  const t = lireHeure(new Date(`${jour || H.jourCle(Date.now())}T12:00`).getTime(), txt);
  if (!t) return alert("Heure non comprise. Format : 8h25");
  const canal = await choisir("Sur quel chantier ?", [...canaux().values()].map((c) => [c.id, nomCanal(c.id)]));
  if (!canal) return;
  let lieu;
  if (ev === "depart" || ev === "depart_site") {
    lieu = await choisir(ev === "depart" ? "Départ de…" : "Départ vers…", Object.entries(LIEUX));
    if (!lieu) return;
  }
  const motif = prompt("Motif (court, obligatoire) :", "oubli");
  if (!motif) return;
  await S.emettre("oubli", { evenement: ev, heure_reelle: t, canal, lieu, motif });
  await recharger(); synchro();
}

// ---------- chantiers ----------
function vueChantiers() {
  const resp = moi.role === "responsable";
  const form = resp ? h("form", { class: "carte", onsubmit: async (e) => {
    e.preventDefault();
    const f = new FormData(e.target);
    const corps = Object.fromEntries([...f.entries()].map(([k, v]) => [k, String(v).trim()]));
    if (!corps.client) return;
    await S.emettre("canal.creation", corps);
    e.target.reset(); await recharger(); synchro();
  } }, h("h3", {}, "Nouveau chantier"),
    h("input", { name: "client", placeholder: "Client *", required: true }),
    h("input", { name: "site", placeholder: "Adresse du site" }),
    h("input", { name: "equipement", placeholder: "Équipement concerné" }),
    h("select", { name: "motif" }, ["dépannage", "préventif", "travaux"].map((m) => h("option", { value: m }, m))),
    h("button", { class: "gros", type: "submit" }, "Créer")) : null;
  const liste = [...canaux().values()].sort((a, b) => a.clos - b.clos || b.cree - a.cree);
  return h("section", {}, form,
    h("ul", { class: "fil" }, liste.map((c) => h("li", { class: c.clos ? "clos" : "" },
      h("b", {}, c.client), c.site ? ` · ${c.site}` : "",
      h("div", { class: "petit" }, [c.equipement, c.motif, c.clos ? "clôturé" : "ouvert"].filter(Boolean).join(" · ")),
      resp ? h("button", { class: "lien", onclick: async () => {
        await S.emettre(c.clos ? "canal.reouverture" : "canal.cloture", { canal: c.id });
        await recharger(); synchro();
      } }, c.clos ? "Rouvrir" : "Clôturer") : null))));
}

// ---------- adhésion ----------
function vueAdhesion() {
  const code = new URLSearchParams(location.hash.slice(1)).get("rejoindre") || "";
  // Sans contexte sécurisé (HTTPS ou localhost), le navigateur masque crypto.subtle :
  // pas de clé de signature possible, donc pas d'adhésion.
  const securise = window.isSecureContext && !!crypto.subtle;
  return h("section", {}, h("form", { class: "carte", onsubmit: async (e) => {
    e.preventDefault();
    const f = new FormData(e.target);
    try {
      moi = await S.rejoindre(f.get("code"), String(f.get("nom")).trim());
      history.replaceState(null, "", location.pathname);
      await synchro();
    } catch (x) {
      message = x.name === "NotSupportedError" ? "Ce navigateur ne gère pas Ed25519 : mets Chrome à jour." : x.message;
      rendre();
    }
  } }, h("h2", {}, "Rejoindre l'entreprise"),
    h("p", { class: "petit" }, "Une clé de signature est créée sur ce téléphone. Elle ne le quitte jamais."),
    !securise ? h("p", { class: "alerte" }, `Connexion non sécurisée (${location.protocol}//${location.host}) : `
      + "le navigateur bloque la clé de signature. Ouvre l'appli en HTTPS.") : null,
    h("input", { name: "nom", placeholder: "Ton prénom", required: true }),
    h("input", { name: "code", placeholder: "Code d'invitation", value: code, required: true }),
    h("button", { class: "principal", type: "submit", disabled: !securise }, "Rejoindre")));
}

// Appareil inconnu du nœud : seule issue, repartir de zéro puis rejoindre.
function vueEtranger() {
  return h("p", { class: "alerte" }, "Appareil inconnu de ce nœud. ",
    h("button", { class: "lien", onclick: async () => {
      const n = await S.nbEnAttente();
      const perte = n ? ` ${n} pointage(s) non envoyé(s) seront perdus.` : "";
      if (!confirm(`Effacer les données de ce téléphone pour rejoindre à nouveau ?${perte}`)) return;
      await S.reinitialiser();
      location.reload(); // garde le #rejoindre=… éventuel
    } }, "Réinitialiser"));
}

// ---------- rendu ----------
async function rendre() {
  const app = $("#app");
  app.replaceChildren();
  $("#entreprise").textContent = entreprise() || "Pointage";
  const attente = await S.nbEnAttente();
  $("#synchro").textContent = attente ? `${attente} en attente d'envoi` : "à jour";
  $("#synchro").className = attente ? "attente" : "";
  if (message) app.append(h("p", { class: "alerte" }, message));
  if (etranger && moi) app.append(vueEtranger());
  if (!moi) return app.append(vueAdhesion());
  const onglets = { pointer: "Pointer", semaine: "Semaine", journal: "Journal", chantiers: "Chantiers" };
  $("nav").replaceChildren(...Object.entries(onglets).map(([k, l]) =>
    h("button", { class: vue === k ? "actif" : "", onclick: () => { vue = k; rendre(); } }, l)));
  app.append({ pointer: vuePointer, semaine: vueSemaine, journal: vueJournal, chantiers: vueChantiers }[vue]());
}

async function demarrer() {
  if ("serviceWorker" in navigator) navigator.serviceWorker.register("sw.js");
  moi = await S.identite();
  await recharger();
  if (moi) synchro();
  setInterval(() => moi && synchro(), 60_000);
  addEventListener("online", () => moi && synchro());
  document.addEventListener("visibilitychange", () => document.visibilityState === "visible" && moi && synchro());
}
demarrer();
