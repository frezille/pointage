import assert from "node:assert/strict";
import * as O from "../web/outils.js";

// Neutralisation des formules (CLAUDE.md, section 6.9).
for (const v of ["=1+1", "+33", "-2", "@SOMME(A1)"]) assert.equal(O.cellule(v)[0], "'", v);
assert.equal(O.cellule("a;b"), '"a;b"');
assert.equal(O.cellule('dit "oui"'), '"dit ""oui"""');
assert.equal(O.cellule(null), "");

const j = {
  jour: "2026-12-10", auteur: "k", canal: "c", depart: new Date(2026, 11, 10, 7, 30).getTime(),
  retour: new Date(2026, 11, 10, 16, 45).getTime(), lieu_depart: "atelier", lieu_retour: "domicile",
  trajet_aller_min: 30, trajet_retour_min: 30, pause_min: 45, total_min: 510, sur_site_min: 450, corrige: true, motifs: ["=oubli"],
};
const lignes = O.csv([j], () => "Marc", () => "=Client").trim().split("\r\n");
assert.equal(lignes.length, 2);
// Colonnes dans l'ordre du calcul : total = retour − départ − pause = sur site + trajets (510 = 450 + 30 + 30).
assert.equal(lignes[1], "2026-12-10;Marc;'=Client;7 h 30;16 h 45;45;510;450;30;30;Dépôt;Domicile;oui;'=oubli");
assert.equal(510, 450 + 30 + 30);

// Périodes : semaine du lundi au dimanche, mois découpé en semaines.
const auj = new Date(2026, 11, 12, 9);
const s = O.colonnes("semaine", 0, auj);
assert.deepEqual([s[0].du, s[6].au], ["2026-12-07", "2026-12-13"]);
assert.equal(O.colonnes("semaine", -1, auj)[0].du, "2026-11-30");
const m = O.colonnes("mois", 0, auj);
assert.deepEqual(m.map((c) => [c.du, c.au]), [["2026-12-01", "2026-12-06"], ["2026-12-07", "2026-12-13"],
  ["2026-12-14", "2026-12-20"], ["2026-12-21", "2026-12-27"], ["2026-12-28", "2026-12-31"]]);
assert.equal(O.colonnes("mois", 1, auj)[0].du, "2027-01-01");

// Chantiers : clôture puis réouverture, plus récent d'abord.
const evs = [
  { type: "canal.creation", hash: "a", ts: 1, corps: { client: "A", equipement: "Pompe" } },
  { type: "canal.creation", hash: "b", ts: 2, corps: { client: "B" } },
  { type: "canal.cloture", hash: "x", ts: 3, corps: { canal: "a" } },
  { type: "canal.reouverture", hash: "y", ts: 4, corps: { canal: "a" } },
];
const ch = O.chantiers(evs);
assert.deepEqual(ch.map((c) => [c.id, c.clos, c.detail]), [["a", false, "Pompe"], ["b", false, ""]]);
// Équipements en liste, ajouts et corrections (ADR 0019, 0020).
const evs2 = [
  { type: "canal.creation", hash: "c", ts: 1, corps: { client: "interep", motif: "Dépannage", equipement: "P2 · P3", equipements: ["P2", "P3"] } },
  { type: "canal.equipement", hash: "d", ts: 2, corps: { canal: "c", ajoute: ["p2", "Armoire"] } },
  { type: "canal.modification", hash: "e", ts: 3, corps: { canal: "c", client: "Interep" } },
  { type: "canal.modification", hash: "f", ts: 4, corps: { canal: "c", motif: "Maintenance" } },
];
assert.deepEqual(O.chantiers(evs2).map((c) => [c.client, c.detail]), [["Interep", "P2, P3, Armoire · Maintenance"]]);
// Date lisible d'un pointage dans les aperçus.
assert.equal(O.jourLisible("2026-12-08"), "mar. 8 déc.");
assert.equal(O.jourLisible("2026-12-09"), "mer. 9 déc.");
assert.equal(O.jourLisible("pas une date"), "pas une date");
console.log("outils.test.mjs : OK");
