import * as H from "../web/heures.js";
const T = (hh, mm) => new Date(2026, 11, 9, hh, mm).getTime();
let seq = 0;
const p = (evenement, t, canal, lieu) => ({ hash: "h" + seq, auteur: "Q", seq: seq++, ts: t, type: "pointage", corps: { evenement, canal, lieu } });
const evs = [
  p("depart", T(7, 30), "A", "domicile"),
  p("arrivee_site", T(8, 25), "A"),
  p("debut_pause", T(12, 0), "A"),
  p("fin_pause", T(12, 45), "A"),
  p("fin_travail", T(14, 0), "A"),
  p("depart_site", T(14, 5), "A", "chantier"),
  p("arrivee_site", T(14, 50), "B"),
  p("depart_site", T(17, 0), "B", "atelier"),   // sans fin_travail -> anomalie
  p("arrivee", T(17, 40), "B"),
];
// correction : arrivée sur A en réalité à 8h15
evs.push({ hash: "c1", auteur: "Q", seq: seq++, ts: T(18, 0), type: "correction", corps: { ref: "h1", heure_reelle: T(8, 15), motif: "oubli" } });
const pts = H.pointagesEffectifs(evs, "Q");
const r = H.rejouer(pts);
const out = {};
for (const s of r.segments) out[`${s.canal}:${s.categorie}`] = (out[`${s.canal}:${s.categorie}`] || 0) + H.minutes(s);
console.log(out, r.anomalies.map(a => a.msg), r.etat, H.prochains(r.etat));
const attendu = { "A:trajet_domicile": 45, "A:travail": 3*60+45+75, "A:pause": 45, "B:trajet_atelier": 45, "B:travail": 130, "B:trajet_atelier_retour": 0 };
console.assert(out["A:trajet_domicile"] === 45, "trajet aller corrigé");
console.assert(out["A:travail"] === 225 + 75, "travail A");
console.assert(out["B:trajet_atelier"] === 45 + 40, "inter-chantiers + retour atelier");
console.assert(out["B:travail"] === 130, "travail B");
console.assert(r.anomalies.length === 1 && r.etat === null, "anomalie et état");
console.log("OK");
