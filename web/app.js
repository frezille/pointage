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
const LIEUX_JOURNEE = { atelier: "Dépôt", domicile: "Domicile", autre: "Autre chantier" };
// Types que cette version sait afficher ; les autres le sont par leur aperçu (ADR 0003).
const TYPES_CONNUS = ["entreprise", "invitation", "membre", "canal.creation", "canal.cloture", "canal.reouverture",
  "pointage", "correction", "oubli", "pointage.journee"];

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
let equipe = []; // membres d'après le journal (calcul asynchrone, voir S.membres)
const membres = () => equipe;

async function recharger() {
  evs = await S.evenements();
  equipe = await S.membres(evs);
  rendre();
}

async function synchro() {
  const r = await S.synchroniser();
  etranger = !!r.etranger;
  message = r.ok || r.horsLigne || r.etranger ? null : r.erreur;
  await recharger();
  rechargerSiNouvelleVersion();
}

// Nouvelle version de l'appli sur le nœud : on recharge, sauf si l'utilisateur
// est en train de saisir ou de choisir quelque chose.
let versionChargee = null;
function rechargerSiNouvelleVersion() {
  if (!S.versionAppli) return;
  versionChargee ??= S.versionAppli;
  const occupe = document.querySelector(".fond") || document.activeElement?.matches("input, select, textarea");
  if (S.versionAppli !== versionChargee && !occupe) location.reload();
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
    h("button", { class: "gros", disabled: pasDeCanal, onclick: () => formJournee() }, "Saisir une journée"),
    aujourdhui.length ? h("div", {}, h("h3", {}, "Aujourd'hui"),
      h("ul", { class: "fil" }, aujourdhui.map((p) =>
        h("li", {}, h("b", {}, heure(p.heure)), " ", H.LIBELLES[p.evenement],
          p.lieu ? ` (${LIEUX[p.lieu].toLowerCase()})` : "", p.corrige ? h("span", { class: "tag" }, "corrigé") : null)))) : null);
}

// ---------- semaine ----------
function calculSemaine(cle) {
  const pts = H.pointagesEffectifs(evs, cle);
  const { segments: direct, anomalies } = H.rejouer(pts);
  const segments = [...direct, ...H.journeesEffectives(evs, cle).flatMap(H.segmentsJournee)];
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
  const journees = H.journeesEffectives(evs, moi.cle).slice(-20).reverse();
  const annuler = (j) => async () => {
    const motif = prompt("Motif de l'annulation (court, obligatoire) :", "");
    if (!motif) return;
    await S.emettre("correction", { ref: j.hash, annule: true, motif });
    await recharger(); synchro();
  };
  const inconnus = evs.filter((e) => !TYPES_CONNUS.includes(e.type)).slice(-20).reverse();
  return h("section", {},
    journees.length ? h("div", {}, h("h3", {}, "Journées"), h("ul", { class: "fil" }, journees.map((j) => h("li", {},
      h("b", {}, date(j.depart.heure)), ` · ${H.hm(H.calculJournee(j).site)} sur site`,
      h("span", { class: "petit" }, ` · ${nomCanal(j.canal)}`),
      h("div", { class: "petit" }, `${LIEUX_JOURNEE[j.depart.lieu]} ${heure(j.depart.heure)} → ${LIEUX_JOURNEE[j.retour.lieu].toLowerCase()} ${heure(j.retour.heure)} · trajets ${j.trajet_aller_min + j.trajet_retour_min} min · pause ${j.pause_min} min`),
      j.corrige ? h("div", { class: "petit" }, `Corrigé : ${j.motifs.join(", ")}`) : null,
      h("button", { class: "lien", onclick: () => formJournee(j) }, "Corriger"), " ",
      h("button", { class: "lien", onclick: annuler(j) }, "Annuler"))))) : null,
    inconnus.length ? h("div", {}, h("h3", {}, "Autres contenus"), h("ul", { class: "fil" }, inconnus.map((e) => h("li", {},
      h("b", {}, `${date(e.ts)} ${heure(e.ts)}`), " ", String(e.corps?.apercu || e.type),
      h("div", { class: "petit" }, "Pas encore pris en charge par cette version."))))) : null,
    h("h3", {}, "Pointages"),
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

// ---------- journée saisie à la main (ADR 0003) ----------
const hhmm = (t) => { const d = new Date(t); return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`; };
const instant = (jour, hm) => new Date(`${jour}T${hm}`).getTime();

// Nouvelle journée, ou correction d'une journée existante (corps « remplace »).
function formJournee(existante = null) {
  const e = existante;
  const lieux = (nom, v) => h("select", { name: nom }, Object.entries(LIEUX_JOURNEE).map(([k, l]) =>
    h("option", { value: k, selected: k === v }, l)));
  const duree = (nom, lib, v) => h("label", { class: "petit" }, lib,
    h("input", { name: nom, type: "number", inputmode: "numeric", min: 0, max: 1440, step: 5, value: v }));
  const chantiers = e ? [[e.canal, nomCanal(e.canal)]] : canauxOuverts();
  const resume = h("p", { class: "etat" });
  const erreur = h("p", { class: "alerte", hidden: true });
  const lire = (f) => {
    const d = Object.fromEntries(new FormData(f));
    let retour = instant(d.jour, d.retour);
    const depart = instant(d.jour, d.depart);
    if (retour <= depart) retour += 86_400_000; // retour après minuit
    return { canal: d.canal, jour: d.jour,
      depart: { heure: depart, lieu: d.lieu_depart }, retour: { heure: retour, lieu: d.lieu_retour },
      trajet_aller_min: +d.trajet_aller_min, trajet_retour_min: +d.trajet_retour_min, pause_min: +d.pause_min };
  };
  const majResume = (f) => {
    const j = lire(f);
    const { site, amplitude } = H.calculJournee(j);
    resume.textContent = site > 0 ? `Sur site : ${H.hm(site)} · amplitude ${H.hm(amplitude)}` : "Sur site : —";
  };
  const form = h("form", { class: "carte", oninput: (ev) => majResume(ev.currentTarget), onsubmit: async (ev) => {
    ev.preventDefault();
    const j = lire(ev.target);
    const msg = H.erreurJournee(j, H.journeesEffectives(evs, moi.cle), e?.hash);
    if (msg) { erreur.textContent = msg; erreur.hidden = false; return; }
    const { site } = H.calculJournee(j);
    const corps = { ...j, apercu: `Pointage ${H.hm(site)} sur site, ${heure(j.depart.heure)} → ${heure(j.retour.heure)}` };
    if (e) {
      const motif = prompt("Motif de la correction (court, obligatoire) :", "");
      if (!motif) return;
      await S.emettre("correction", { ref: e.hash, motif, remplace: corps });
    } else await S.emettre("pointage.journee", corps);
    fond.remove();
    if (navigator.vibrate) navigator.vibrate(60);
    await recharger(); synchro();
  } },
    h("h2", {}, e ? "Corriger la journée" : "Journée"),
    h("select", { name: "canal", required: true }, chantiers.map(([v, l]) => h("option", { value: v }, l))),
    h("input", { name: "jour", type: "date", required: true, value: e?.jour || H.jourCle(Date.now()) }),
    h("label", { class: "petit" }, "Départ", h("input", { name: "depart", type: "time", required: true, value: e ? hhmm(e.depart.heure) : "07:30" })),
    lieux("lieu_depart", e?.depart.lieu || "atelier"),
    h("label", { class: "petit" }, "Retour", h("input", { name: "retour", type: "time", required: true, value: e ? hhmm(e.retour.heure) : "17:00" })),
    lieux("lieu_retour", e?.retour.lieu || "atelier"),
    duree("trajet_aller_min", "Trajet aller (min)", e?.trajet_aller_min ?? 30),
    duree("trajet_retour_min", "Trajet retour (min)", e?.trajet_retour_min ?? 30),
    duree("pause_min", "Pause (min)", e?.pause_min ?? 45),
    resume, erreur,
    h("button", { class: "principal", type: "submit" }, e ? "Corriger" : "Enregistrer"),
    h("button", { class: "secondaire", type: "button", onclick: () => fond.remove() }, "Annuler"));
  const fond = h("div", { class: "fond" }, h("div", { class: "feuille" }, form));
  document.body.append(fond);
  majResume(form);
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
// ---------- accueil : créer le nœud ou le rejoindre ----------
let noeud; // infos publiques du nœud ; null s'il est injoignable
let accueil = null; // null (choix) | "creer" | "rejoindre"

// Invitation v1 (ADR 0001) : {code, e: id d'entreprise, n: clé du nœud}, lue dans
// le fragment d'un lien. L'adresse du lien n'est qu'un moyen de joindre un pair.
function lireInvitation(fragment) {
  const p = new URLSearchParams(fragment);
  const code = p.get("rejoindre");
  return code ? { code, e: p.get("e"), n: p.get("n") } : null;
}
const invitationDuLien = () => lireInvitation(location.hash.slice(1));
const codeDuLien = () => invitationDuLien()?.code || "";

// Un QR d'invitation contient le lien complet ; on accepte aussi un code nu.
function invitationDepuisQr(texte) {
  try {
    const inv = lireInvitation(new URL(texte).hash.slice(1));
    if (inv) return inv;
  } catch { /* pas une URL */ }
  return /^[A-Z0-9]{4}-[A-Z0-9]{4}-[A-Z0-9]{4}$/i.test(texte.trim()) ? { code: texte.trim() } : null;
}

// Une invitation d'une autre entreprise ne doit pas inscrire l'appareil ici.
function verifierEntreprise(inv) {
  if (inv?.e && noeud?.id_entreprise && inv.e !== noeud.id_entreprise)
    throw new Error("Cette invitation est pour une autre entreprise que ce nœud.");
}

const scanPossible = () => "BarcodeDetector" in window && !!navigator.mediaDevices?.getUserMedia;

async function scannerQr() {
  const flux = await navigator.mediaDevices.getUserMedia({ video: { facingMode: "environment" } });
  const video = h("video", { autoplay: true, playsinline: true, muted: true, class: "camera" });
  video.srcObject = flux;
  return new Promise((ok) => {
    let fini = false;
    const fermer = (v) => { fini = true; flux.getTracks().forEach((t) => t.stop()); fond.remove(); ok(v); };
    const fond = h("div", { class: "fond" }, h("div", { class: "feuille" }, h("h2", {}, "Scanner l'invitation"),
      video, h("button", { class: "secondaire", onclick: () => fermer(null) }, "Annuler")));
    document.body.append(fond);
    const detecteur = new BarcodeDetector({ formats: ["qr_code"] });
    const boucle = async () => {
      if (fini) return;
      try {
        for (const r of await detecteur.detect(video)) {
          const inv = invitationDepuisQr(r.rawValue);
          if (inv) return fermer(inv);
        }
      } catch { /* image pas encore prête */ }
      setTimeout(boucle, 300);
    };
    video.addEventListener("loadeddata", boucle, { once: true });
  });
}

// L'erreur s'affiche dans le formulaire, sans le redessiner : la saisie est gardée.
async function inscrire(form, f) {
  form.querySelector(".alerte")?.remove();
  try {
    moi = await f();
    history.replaceState(null, "", location.pathname);
    message = null;
    await synchro();
  } catch (x) {
    const texte = x.name === "NotSupportedError" ? "Ce navigateur ne gère pas Ed25519 : mets Chrome à jour." : x.message;
    form.querySelector("h2").after(h("p", { class: "alerte" }, texte));
  }
}

function formRejoindre() {
  let scannee = null;
  const champCode = h("input", { name: "code", placeholder: "Code d'invitation", value: codeDuLien(), required: true });
  return h("form", { class: "carte", onsubmit: (e) => {
    e.preventDefault();
    const f = new FormData(e.target);
    inscrire(e.target, () => {
      const code = String(f.get("code")).trim();
      verifierEntreprise([scannee, invitationDuLien()].find((i) => i?.code === code));
      return S.rejoindre(code, String(f.get("nom")).trim());
    });
  } }, h("h2", {}, `Rejoindre ${noeud.entreprise}`),
    h("input", { name: "nom", placeholder: "Ton prénom", required: true }),
    champCode,
    scanPossible() ? h("button", { class: "gros", type: "button", onclick: async () => {
      try {
        scannee = await scannerQr();
        if (scannee) champCode.value = scannee.code;
      } catch {
        message = "Caméra inaccessible : saisis le code à la main.";
        rendre();
      }
    } }, "Scanner un QR") : null,
    h("button", { class: "principal", type: "submit" }, "Rejoindre"));
}

function formCreer() {
  return h("form", { class: "carte", onsubmit: (e) => {
    e.preventDefault();
    const f = new FormData(e.target);
    inscrire(e.target, () => S.creerEntreprise(String(f.get("entreprise")).trim(), String(f.get("nom")).trim()));
  } }, h("h2", {}, "Créer l'entreprise"),
    h("p", { class: "petit" }, "Elle naît sur cet appareil. Invite ensuite le nœud depuis l'onglet Équipe."),
    h("input", { name: "entreprise", placeholder: "Nom de l'entreprise", required: true }),
    h("input", { name: "nom", placeholder: "Ton prénom", required: true }),
    h("button", { class: "principal", type: "submit" }, "Créer"));
}

function vueAccueil() {
  // Sans contexte sécurisé (HTTPS ou localhost), le navigateur masque crypto.subtle :
  // pas de clé de signature possible, donc ni création ni adhésion.
  if (!(window.isSecureContext && crypto.subtle))
    return h("p", { class: "alerte" }, `Connexion non sécurisée (${location.protocol}//${location.host}) : `
      + "le navigateur bloque la clé de signature. Ouvre l'appli en HTTPS.");
  if (noeud === undefined) return h("p", {}, "Connexion au nœud…");
  if (noeud === null)
    return h("div", {}, h("p", { class: "alerte" }, "Nœud injoignable."),
      h("button", { class: "gros", onclick: async () => { noeud = await S.infoNoeud(); rendre(); } }, "Réessayer"));
  const choix = accueil || (codeDuLien() ? "rejoindre" : null);
  const retour = h("button", { class: "secondaire", onclick: () => { accueil = null; history.replaceState(null, "", location.pathname); rendre(); } }, "Retour");
  if (choix === "creer") return h("section", {}, formCreer(), retour);
  if (choix === "rejoindre") return h("section", {}, formRejoindre(), retour);
  return h("section", {},
    h("p", { class: "petit" }, "Une clé de signature est créée sur cet appareil. Elle ne le quitte jamais."),
    h("button", { class: "principal", disabled: noeud.installe, onclick: () => { accueil = "creer"; rendre(); } }, "Créer l'entreprise"),
    noeud.installe ? h("p", { class: "petit" }, `Déjà créé : ${noeud.entreprise}.`) : null,
    h("button", { class: "gros", disabled: !noeud.installe, onclick: () => { accueil = "rejoindre"; rendre(); } }, "Rejoindre"),
    !noeud.installe ? h("p", { class: "petit" }, "Ce nœud n'a pas encore d'entreprise.") : null);
}

// ---------- équipe et invitations ----------
let invitation = null;

function vueEquipe() {
  const resp = moi.role === "responsable";
  const carteInvitation = invitation ? h("div", { class: "carte invitation" },
    h("h3", {}, `Invitation ${invitation.role}`),
    invitation.qr_svg ? h("img", { src: `data:image/svg+xml;base64,${btoa(invitation.qr_svg)}`, alt: "QR de l'invitation" }) : null,
    h("p", { class: "code" }, invitation.code),
    h("p", { class: "petit" }, `Usage unique, valable ${invitation.valide_heures} h.`),
    invitation.role === "noeud" ? h("p", { class: "petit" },
      `Dans le .env du nœud : POINTAGE_INVITATION=${invitation.code}, puis docker compose up -d.`)
    : navigator.share ? h("button", { class: "gros", onclick: () => navigator.share({ title: "Invitation Pointage", url: invitation.lien }).catch(() => {}) }, "Partager le lien")
      : h("button", { class: "gros", onclick: () => navigator.clipboard?.writeText(invitation.lien) }, "Copier le lien"),
    h("button", { class: "secondaire", onclick: () => { invitation = null; rendre(); } }, "Fermer")) : null;
  const inviter = (role) => async () => {
    try {
      const genese = evs.find((e) => e.type === "entreprise");
      invitation = { role, ...(await S.creerInvitation(role, genese?.hash)) };
      message = null;
      synchro();
    } catch (x) {
      message = `Invitation impossible : ${x.message}`;
    }
    rendre();
  };
  return h("section", {},
    carteInvitation,
    resp && !invitation ? h("div", { class: "carte" }, h("h3", {}, "Inviter"),
      h("button", { class: "gros", onclick: inviter("technicien") }, "Un technicien"),
      h("button", { class: "gros", onclick: inviter("responsable") }, "Un responsable"),
      !S.noeudRattache ? h("button", { class: "gros", onclick: inviter("noeud") }, "Le nœud") : null) : null,
    h("ul", { class: "fil" }, membres().map((m) => h("li", {}, h("b", {}, m.nom), ` · ${m.role}`,
      m.cle === moi.cle ? h("span", { class: "petit" }, " (cet appareil)") : null))));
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
  if (!moi) {
    $("nav").replaceChildren();
    return app.append(vueAccueil());
  }
  const onglets = { pointer: "Pointer", semaine: "Semaine", journal: "Journal", chantiers: "Chantiers", equipe: "Équipe" };
  $("nav").replaceChildren(...Object.entries(onglets).map(([k, l]) =>
    h("button", { class: vue === k ? "actif" : "", onclick: () => { vue = k; rendre(); } }, l)));
  app.append({ pointer: vuePointer, semaine: vueSemaine, journal: vueJournal, chantiers: vueChantiers, equipe: vueEquipe }[vue]());
}

async function demarrer() {
  if ("serviceWorker" in navigator) navigator.serviceWorker.register("sw.js");
  moi = await S.identite();
  if (!moi) noeud = await S.infoNoeud();
  await recharger();
  if (moi) synchro();
  setInterval(() => moi && synchro(), 60_000);
  addEventListener("online", () => moi && synchro());
  document.addEventListener("visibilitychange", () => document.visibilityState === "visible" && moi && synchro());
}
demarrer();
