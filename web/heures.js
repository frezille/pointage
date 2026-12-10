// Calcul des heures à partir du journal. Les faits seulement : la
// qualification paie (majorations, contrepartie trajet domicile) se fait à l'export.
//
// Catégories :
//   travail          temps sur site
//   pause            hors temps de travail effectif par défaut (L3121-2)
//   trajet_atelier   atelier↔chantier ou entre chantiers : travail effectif
//   trajet_domicile  domicile↔chantier : pas du travail effectif (L3121-4)
//   trajet_autre     départ ou destination « autre » : à qualifier

export const LIBELLES = {
  depart: "Départ",
  arrivee_site: "Arrivée sur site",
  debut_pause: "Début de pause",
  fin_pause: "Fin de pause",
  fin_travail: "Fin de travail",
  depart_site: "Départ du site",
  arrivee: "Arrivée",
};

export const CATEGORIES = {
  travail: "Travail",
  pause: "Pause",
  trajet_atelier: "Trajet atelier / inter-chantiers",
  trajet_domicile: "Trajet domicile",
  trajet_autre: "Trajet autre",
};

const categorieTrajet = (lieu) =>
  lieu === "domicile" ? "trajet_domicile" : lieu === "autre" ? "trajet_autre" : "trajet_atelier";

// evs : événements décodés {hash, auteur, seq, ts, type, corps, recu_le}
// Renvoie les pointages effectifs d'un auteur, corrections appliquées.
export function pointagesEffectifs(evs, auteur) {
  const parHash = new Map();
  const liste = [];
  for (const e of evs) {
    if ((e.type === "pointage" || e.type === "oubli") && e.auteur === auteur) {
      const oubli = e.type === "oubli";
      const p = {
        hash: e.hash, evenement: e.corps.evenement, canal: e.corps.canal, lieu: e.corps.lieu,
        heure: oubli ? e.corps.heure_reelle : e.ts, heure_saisie: e.ts,
        corrige: oubli, oubli, annule: false, motifs: oubli ? [e.corps.motif] : [],
      };
      parHash.set(e.hash, p);
      liste.push(p);
    } else if (e.type === "correction") {
      const p = parHash.get(e.corps.ref);
      if (!p) continue;
      p.corrige = true;
      p.motifs.push(e.corps.motif);
      if (e.corps.annule) p.annule = true;
      else {
        p.heure = e.corps.heure_reelle;
        if (e.corps.lieu) p.lieu = e.corps.lieu;
      }
    }
  }
  return liste.filter((p) => !p.annule).sort((a, b) => a.heure - b.heure);
}

// Rejoue les pointages : segments de temps, anomalies, état courant.
export function rejouer(pointages) {
  const segments = [];
  const anomalies = [];
  let etat = null; // {mode: trajet|travail|pause|site, debut, canal, origine, dest, corrige}
  const fermer = (fin, p) => {
    if (etat && (etat.mode === "travail" || etat.mode === "pause"))
      segments.push({ categorie: etat.mode, debut: etat.debut, fin, canal: etat.canal, corrige: etat.corrige || p.corrige });
  };
  const anomalie = (p, msg) => anomalies.push({ heure: p.heure, hash: p.hash, msg });

  for (const p of pointages) {
    const m = etat?.mode;
    switch (p.evenement) {
      case "depart":
        if (m === "trajet") anomalie(p, "Trajet précédent sans arrivée : non compté.");
        else if (m === "travail" || m === "pause") { anomalie(p, "Départ alors que le travail était ouvert : fermé ici."); fermer(p.heure, p); }
        etat = { mode: "trajet", debut: p.heure, origine: p.lieu, canal: p.canal, corrige: p.corrige };
        break;
      case "arrivee_site":
        if (m === "trajet") {
          // Aller : qualifié par le point de départ. Enchaînement (dest chantier) : inter-chantiers.
          const lieu = etat.dest ? (etat.dest === "chantier" ? "atelier" : etat.dest) : etat.origine;
          segments.push({ categorie: categorieTrajet(lieu), debut: etat.debut, fin: p.heure, canal: p.canal,
            corrige: etat.corrige || p.corrige });
        } else {
          anomalie(p, "Arrivée sur site sans départ pointé : trajet non compté.");
          fermer(p.heure, p);
        }
        etat = { mode: "travail", debut: p.heure, canal: p.canal, corrige: p.corrige };
        break;
      case "debut_pause":
        if (m !== "travail") { anomalie(p, "Pause sans travail en cours."); break; }
        fermer(p.heure, p);
        etat = { mode: "pause", debut: p.heure, canal: etat.canal, corrige: p.corrige };
        break;
      case "fin_pause":
        if (m !== "pause") { anomalie(p, "Fin de pause sans pause en cours."); break; }
        fermer(p.heure, p);
        etat = { mode: "travail", debut: p.heure, canal: etat.canal, corrige: p.corrige };
        break;
      case "fin_travail":
        if (m !== "travail" && m !== "pause") { anomalie(p, "Fin de travail sans travail en cours."); break; }
        fermer(p.heure, p);
        etat = { mode: "site", canal: etat.canal };
        break;
      case "depart_site":
        if (m === "travail" || m === "pause") { fermer(p.heure, p); anomalie(p, "Départ du site sans « Fin de travail » : travail fermé au départ."); }
        else if (m !== "site") anomalie(p, "Départ du site sans être sur site.");
        etat = { mode: "trajet", debut: p.heure, origine: "chantier", dest: p.lieu, canal: etat?.canal || p.canal, corrige: p.corrige };
        break;
      case "arrivee":
        if (m !== "trajet") { anomalie(p, "Arrivée sans trajet en cours."); etat = null; break; }
        segments.push({ categorie: categorieTrajet(etat.dest || etat.origine), debut: etat.debut, fin: p.heure,
          canal: etat.canal, corrige: etat.corrige || p.corrige });
        etat = null;
        break;
    }
  }
  return { segments, anomalies, etat };
}

// Boutons proposés selon l'état : le premier est le « suivant logique ».
export function prochains(etat) {
  if (!etat) return ["depart"];
  switch (etat.mode) {
    case "trajet": return etat.dest && etat.dest !== "chantier" ? ["arrivee"] : ["arrivee_site"];
    case "travail": return ["debut_pause", "fin_travail", "depart_site"];
    case "pause": return ["fin_pause"];
    case "site": return ["depart_site"];
  }
  return ["depart"];
}

// Écarts d'horloge : téléphone en avance sur la réception au nœud,
// ou saisie antérieure à la précédente (horloge reculée).
export function ecartsHorloge(evs, auteur) {
  const out = [];
  let precedent = null;
  for (const e of evs.filter((e) => e.auteur === auteur).sort((a, b) => a.seq - b.seq)) {
    if (e.recu_le && e.ts - e.recu_le > 2 * 60_000)
      out.push({ hash: e.hash, heure: e.ts, msg: `Heure du téléphone en avance de ${Math.round((e.ts - e.recu_le) / 60_000)} min sur le nœud.` });
    if (precedent && e.ts < precedent - 60_000)
      out.push({ hash: e.hash, heure: e.ts, msg: "Heure antérieure à la saisie précédente (horloge reculée ?)." });
    precedent = e.ts;
  }
  return out;
}

export const minutes = (s) => Math.round((s.fin - s.debut) / 60_000);

export function lundi(t) {
  const x = new Date(t);
  x.setHours(0, 0, 0, 0);
  x.setDate(x.getDate() - ((x.getDay() + 6) % 7));
  return x;
}

export const jourCle = (t) => {
  const d = new Date(t);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

export const hm = (min) => `${Math.floor(min / 60)}h${String(min % 60).padStart(2, "0")}`;

// ---------- journées saisies à la main (ADR 0003, type « pointage.journee ») ----------
// Une journée sur un chantier : départ et retour (heure + lieu), trajets et pause
// en minutes. Le temps sur site est calculé, jamais saisi.

export const LIEUX_JOURNEE = ["atelier", "domicile", "autre"];

// Journées effectives d'un auteur, corrections (remplace / annule) appliquées.
export function journeesEffectives(evs, auteur) {
  const parHash = new Map();
  for (const e of evs) {
    if (e.type === "pointage.journee" && e.auteur === auteur)
      parHash.set(e.hash, { hash: e.hash, ...e.corps, heure_saisie: e.ts, corrige: false, annule: false, motifs: [] });
    else if (e.type === "correction" && parHash.has(e.corps.ref)) {
      const j = parHash.get(e.corps.ref);
      j.corrige = true;
      j.motifs.push(e.corps.motif);
      if (e.corps.annule) j.annule = true;
      else if (e.corps.remplace) Object.assign(j, e.corps.remplace);
    }
  }
  return [...parHash.values()].filter((j) => !j.annule).sort((a, b) => a.depart.heure - b.depart.heure);
}

// Minutes d'amplitude (départ → retour) et de présence sur site.
export function calculJournee(j) {
  const amplitude = Math.round((j.retour.heure - j.depart.heure) / 60_000);
  return { amplitude, site: amplitude - j.trajet_aller_min - j.trajet_retour_min - j.pause_min };
}

// Mêmes règles que l'admission du nœud (core/src/journal.rs), pour refuser
// avant de signer : un événement refusé par le nœud bloquerait la chaîne.
export function erreurJournee(j, existantes = [], sauf = null) {
  if (!j.canal) return "Chantier requis.";
  if (!/^\d{4}-\d{2}-\d{2}$/.test(j.jour || "")) return "Jour invalide.";
  if (!LIEUX_JOURNEE.includes(j.depart?.lieu) || !LIEUX_JOURNEE.includes(j.retour?.lieu)) return "Lieu requis.";
  for (const k of ["trajet_aller_min", "trajet_retour_min", "pause_min"])
    if (!Number.isInteger(j[k]) || j[k] < 0 || j[k] > 1440) return "Durée entre 0 et 1440 min.";
  const { amplitude, site } = calculJournee(j);
  if (amplitude <= 0 || amplitude > 1440) return "Le retour doit suivre le départ, dans les 24 h.";
  if (site <= 0) return "Trajets et pause dépassent l'amplitude.";
  if (existantes.some((x) => x.hash !== sauf && x.jour === j.jour && x.canal === j.canal))
    return "Journée déjà saisie pour ce chantier : corrige-la dans « Journal ».";
  return null;
}

// Segments comparables à ceux de rejouer() : aller, travail, pause, retour,
// mis bout à bout. La place de la pause dans la journée n'est pas connue.
export function segmentsJournee(j) {
  const { site } = calculJournee(j);
  const t0 = j.depart.heure;
  const t1 = t0 + j.trajet_aller_min * 60_000;
  const t2 = t1 + site * 60_000;
  const t3 = t2 + j.pause_min * 60_000;
  const s = (categorie, debut, fin) => ({ categorie, debut, fin, canal: j.canal, corrige: j.corrige });
  return [
    s(categorieTrajet(j.depart.lieu), t0, t1),
    s("travail", t1, t2),
    s("pause", t2, t3),
    s(categorieTrajet(j.retour.lieu), t3, j.retour.heure),
  ].filter((x) => x.fin > x.debut);
}
