import assert from "node:assert/strict";
import * as H from "../web/heures.js";
const T = (j, hh, mm) => new Date(2026, 11, j, hh, mm).getTime();
const journee = (hash, jour, dep, ret, aller, retour, pause, lieuDep = "atelier", lieuRet = "atelier") => ({
  hash, auteur: "Q", ts: ret, type: "pointage.journee",
  corps: { canal: "A", jour, depart: { heure: dep, lieu: lieuDep }, retour: { heure: ret, lieu: lieuRet },
    trajet_aller_min: aller, trajet_retour_min: retour, pause_min: pause },
});
const evs = [
  // 7h30 → 17h15 depuis le dépôt : 585 min, 140 hors site, 445 sur site.
  journee("j1", "2026-12-10", T(10, 7, 30), T(10, 17, 15), 45, 50, 45),
  // Depuis le domicile, puis corrigée (trajet retour 55 → 40).
  journee("j2", "2026-12-11", T(11, 7, 0), T(11, 16, 45), 55, 55, 45, "domicile", "domicile"),
  // Saisie puis annulée.
  journee("j3", "2026-12-12", T(12, 8, 0), T(12, 12, 0), 30, 30, 0),
];
const remplace = { ...evs[1].corps, trajet_retour_min: 40 };
evs.push({ hash: "c1", auteur: "Q", ts: 0, type: "correction", corps: { ref: "j2", motif: "trajet surestimé", remplace } });
evs.push({ hash: "c2", auteur: "Q", ts: 0, type: "correction", corps: { ref: "j3", motif: "doublon", annule: true } });

const js = H.journeesEffectives(evs, "Q");
assert.ok(js.length === 2, "annulée retirée");
assert.ok(H.calculJournee(js[0]).site === 445, "sur site j1");
assert.ok(js[1].corrige && js[1].trajet_retour_min === 40, "correction appliquée");

const tot = {};
for (const s of js.flatMap(H.segmentsJournee)) tot[s.categorie] = (tot[s.categorie] || 0) + H.minutes(s);
console.log(tot);
assert.ok(tot.trajet_atelier === 95 && tot.trajet_domicile === 95, "trajets qualifiés par le lieu");
assert.ok(tot.travail === 445 + (585 - 55 - 40 - 45) && tot.pause === 90, "travail et pauses");

// Règles alignées sur l'admission du nœud.
const base = js[0];
assert.ok(H.erreurJournee({ ...base, hash: "x" }, js)?.includes("déjà saisie"), "doublon");
assert.ok(H.erreurJournee(base, js, base.hash) === null, "correction de soi-même");
assert.ok(H.erreurJournee({ ...base, jour: "2026-12-20", trajet_aller_min: 600 }, js)?.includes("amplitude"), "amplitude");
assert.ok(H.erreurJournee({ ...base, jour: "2026-12-20", depart: { ...base.depart, lieu: "lune" } }, js) === "Lieu requis.", "lieu");

// Mélange avec les boutons en direct : les deux sources s'additionnent.
const p = (evenement, t, lieu) => ({ hash: "p" + t, auteur: "Q", ts: t, type: "pointage", corps: { evenement, canal: "B", lieu } });
const direct = [p("depart", T(9, 8, 0), "atelier"), p("arrivee_site", T(9, 8, 30)), p("fin_travail", T(9, 12, 0)),
  p("depart_site", T(9, 12, 5), "atelier"), p("arrivee", T(9, 12, 35))];
const segs = [...H.rejouer(H.pointagesEffectifs(direct, "Q")).segments, ...H.journeesEffectives([...direct, ...evs], "Q").flatMap(H.segmentsJournee)];
const travail = segs.filter((s) => s.categorie === "travail").reduce((n, s) => n + H.minutes(s), 0);
assert.ok(travail === 210 + 445 + 445, "boutons + journées");
console.log("OK");
