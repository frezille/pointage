// Calculs purs de la console (sans DOM), testés par tests/outils.test.mjs.
// Les heures elles-mêmes viennent du nœud, calculées par le cœur Rust.

/** « 7h30 » ; vide pour 0. */
export const hmc = (min) => (min ? `${Math.floor(min / 60)}h${String(min % 60).padStart(2, "0")}` : "");
/** « 7 h 30 », comme dans l'appli. */
export const hesp = (min) => `${Math.floor(min / 60)} h ${String(min % 60).padStart(2, "0")}`;
/** Heure locale d'un instant, « 7 h 30 ». */
export const heure = (ms) => { const d = new Date(ms); return hesp(d.getHours() * 60 + d.getMinutes()); };

/** Date locale « AAAA-MM-JJ » (jamais toISOString, qui passe en UTC). */
export const iso = (d) =>
  `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
/** « AAAA-MM-JJ » vers une date locale à midi (à l'abri des changements d'heure). */
const JOURS_ABR = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
const MOIS_ABR = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
/** « mer. 8 déc. » depuis « 2026-12-08 » ; la chaîne telle quelle si elle n'est pas une date. */
export const jourLisible = (s) => {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(s || "")) return s || "";
  const d = date(s);
  return `${JOURS_ABR[d.getDay()]} ${d.getDate()} ${MOIS_ABR[d.getMonth()]}`;
};
export const date = (s) => { const [a, m, j] = s.split("-").map(Number); return new Date(a, m - 1, j, 12); };
export const plusJours = (d, n) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n, 12);
/** Lundi de la semaine d'une date. */
export const lundi = (d) => plusJours(d, -((d.getDay() + 6) % 7));

/** Colonnes d'une période : 7 jours, ou les semaines qui touchent le mois. */
export function colonnes(periode, decalage, auj = new Date()) {
  if (periode === "semaine") {
    const l = plusJours(lundi(auj), 7 * decalage);
    return Array.from({ length: 7 }, (_, i) => { const d = plusJours(l, i); return { du: iso(d), au: iso(d), d }; });
  }
  const premier = new Date(auj.getFullYear(), auj.getMonth() + decalage, 1, 12);
  const dernier = new Date(premier.getFullYear(), premier.getMonth() + 1, 0, 12);
  const cols = [];
  for (let l = lundi(premier); l <= dernier; l = plusJours(l, 7)) {
    const du = l < premier ? premier : l, fin = plusJours(l, 6), au = fin > dernier ? dernier : fin;
    cols.push({ du: iso(du), au: iso(au), d: du });
  }
  return cols;
}

/** Une cellule de tableur ne doit jamais être lue comme une formule. */
export function cellule(v) {
  let s = v == null ? "" : String(v);
  if (/^[=+\-@\t\r]/.test(s)) s = "'" + s;
  return /[";\n\r]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
}

const LIEUX = { atelier: "Dépôt", domicile: "Domicile", autre: "Autre chantier" };
export const lieu = (l) => LIEUX[l] || l;

/** Export CSV (séparateur « ; », lu tel quel par un tableur français). */
export function csv(journees, nom, chantier) {
  const t = ["Jour", "Membre", "Chantier", "Départ", "Retour", "Pause (min)", "Total (min)", "Sur site (min)",
    "Trajet aller (min)", "Trajet retour (min)", "Lieu de départ", "Lieu de retour", "Corrigé", "Motifs"];
  const lignes = journees.map((j) => [
    j.jour, nom(j.auteur), chantier(j.canal), heure(j.depart), heure(j.retour), j.pause_min, j.total_min, j.sur_site_min,
    j.trajet_aller_min, j.trajet_retour_min, lieu(j.lieu_depart), lieu(j.lieu_retour), j.corrige ? "oui" : "non", (j.motifs || []).join(" | "),
  ]);
  return [t, ...lignes].map((l) => l.map(cellule).join(";")).join("\r\n") + "\r\n";
}

/** Chantiers d'après le journal : création, corrections (ADR 0019, 0020), clôture, réouverture. */
export function chantiers(evs) {
  const m = new Map();
  for (const e of evs) {
    const c = e.corps || {};
    if (e.type === "canal.creation") {
      const eq = Array.isArray(c.equipements) ? c.equipements : [c.equipement].filter(Boolean);
      m.set(e.hash, { id: e.hash, client: c.client || "?", eq, motif: c.motif, site: c.site, clos: false, dernier: e.ts });
    } else if (c.canal && m.has(c.canal)) {
      const ch = m.get(c.canal);
      if (e.type === "canal.cloture") ch.clos = true;
      if (e.type === "canal.reouverture") ch.clos = false;
      if (e.type === "canal.modification") {
        if (typeof c.client === "string") ch.client = c.client;
        if (typeof c.motif === "string") ch.motif = c.motif;
      }
      if (e.type === "canal.equipement" && Array.isArray(c.ajoute))
        for (const n of c.ajoute) if (!ch.eq.some((x) => x.toLowerCase() === String(n).toLowerCase())) ch.eq.push(String(n));
      ch.dernier = Math.max(ch.dernier, e.ts);
    }
  }
  return [...m.values()]
    .map(({ eq, motif, site, ...ch }) => ({ ...ch, detail: [eq.join(", "), motif, site].filter(Boolean).join(" · ") }))
    .sort((a, b) => b.dernier - a.dernier);
}
