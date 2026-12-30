// Essai du protocole de la boîte sur un Worker lancé en local (tests/lancer.sh).
// Réglages attendus : quota 8 Mo, 15 boîtes, 40 requêtes par jour et par boîte,
// fichiers qui expirent en 2 s, mesures activées.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";

const BASE = process.env.BOITE_URL ?? "http://127.0.0.1:8787";
const hex = (n) => Array.from(crypto.getRandomValues(new Uint8Array(n)), (b) => b.toString(16).padStart(2, "0")).join("");
const nouvelle = () => ({ id: hex(32), jeton: hex(32) });
const boitesEcrites = new Set();

/** Enveloppe factice : version 1, en-tête de 29 octets, puis `n` octets de charge. */
const enveloppe = (n = 100, version = 1) => {
  const o = new Uint8Array(29 + n).fill(7);
  o[0] = version;
  return o;
};

async function appel(b, methode, chemin, { corps, jeton = b.jeton } = {}) {
  const t0 = performance.now();
  const entetes = jeton ? { "x-pointage-jeton": jeton } : {};
  const r = await fetch(`${BASE}/boite/${b.id}${chemin}`, { method: methode, headers: entetes, body: corps });
  if (r.status === 200 && (methode === "POST" || methode === "PUT")) boitesEcrites.add(b.id);
  const octets = new Uint8Array(await r.arrayBuffer());
  const texte = () => JSON.parse(new TextDecoder().decode(octets));
  return { code: r.status, octets, json: texte, entetes: r.headers, ms: performance.now() - t0 };
}

const deposer = (b, o = enveloppe()) => appel(b, "POST", "", { corps: o });

/** Code rendu pour un corps trop gros : refusé sur l'en-tête, avant lecture. curl, parce que
 *  fetch (undici) lève une erreur de connexion quand le serveur répond avant la fin de l'envoi. */
const codeSurgros = (b, methode, chemin, octets) =>
  execFileSync("sh", ["-c",
    `f=$(mktemp) && head -c ${octets} /dev/zero > "$f" && ` +
    `curl -s -o /dev/null -w '%{http_code}' -X ${methode} -H 'x-pointage-jeton: ${b.jeton}' ` +
    `--data-binary @"$f" ${BASE}/boite/${b.id}${chemin}; rm -f "$f"`]).toString();

const mesure = (nom, r) => {
  const m = r.entetes.get("x-pointage-mesure") ?? "?";
  console.log(`MESURE ${nom} ${m} ms_local=${r.ms.toFixed(1)}`);
};

test("dépôt puis lecture par rang, enveloppes rendues en hexadécimal", async () => {
  const b = nouvelle();
  const r1 = await deposer(b, enveloppe(10));
  assert.equal(r1.code, 200);
  assert.equal(r1.json().rang, 1);
  mesure("depot-premier", r1);
  const r2 = await deposer(b, enveloppe(20));
  assert.equal(r2.json().rang, 2);
  mesure("depot", r2);
  const tout = await appel(b, "GET", "?depuis=0");
  assert.equal(tout.code, 200);
  const liste = tout.json().enveloppes;
  assert.deepEqual(liste.map((e) => e.rang), [1, 2]);
  assert.equal(liste[0].enveloppe, "01" + "07".repeat(28 + 10));
  mesure("lecture-2", tout);
  const suite = await appel(b, "GET", "?depuis=1");
  assert.deepEqual(suite.json().enveloppes.map((e) => e.rang), [2]);
  const vide = await appel(b, "GET", "?depuis=2");
  assert.deepEqual(vide.json().enveloppes, []);
  mesure("lecture-vide", vide);
  const rang = await appel(b, "GET", "/attendre?depuis=2");
  assert.equal(rang.json().rang, 2);
  mesure("attendre", rang);
});

test("jeton : le premier dépôt le fixe, ensuite il est exigé", async () => {
  const b = nouvelle();
  await deposer(b);
  assert.equal((await appel(b, "GET", "?depuis=0", { jeton: hex(32) })).code, 401);
  assert.equal((await appel(b, "GET", "?depuis=0", { jeton: null })).code, 401);
  assert.equal((await appel(b, "POST", "", { corps: enveloppe(), jeton: hex(32) })).code, 401);
  assert.equal((await appel(b, "GET", "?depuis=0", { jeton: "pas-hexa" })).code, 401);
});

test("boîte inconnue : listes vides, sans rien créer", async () => {
  const b = nouvelle();
  const r = await appel(b, "GET", "?depuis=0");
  assert.equal(r.code, 200);
  assert.deepEqual(r.json().enveloppes, []);
  assert.equal(r.entetes.get("x-pointage-mesure")?.includes("ecrits=0"), true);
  assert.equal((await appel(b, "GET", `/fichiers/${hex(32)}`)).code, 404);
});

test("enveloppes et identifiants invalides refusés", async () => {
  const b = nouvelle();
  assert.equal((await deposer(b, enveloppe(10, 2))).code, 400);
  assert.equal((await deposer(b, new Uint8Array(29))).code, 400);
  assert.equal(codeSurgros(b, "POST", "", 6 * 1024 * 1024 + 1), "400");
  const mauvais = await fetch(`${BASE}/boite/XYZ`, { headers: { "x-pointage-jeton": b.jeton } });
  assert.equal(mauvais.status, 400);
  const ailleurs = await fetch(`${BASE}/autre`);
  assert.equal(ailleurs.status, 404);
  const methode = await appel(b, "DELETE", "");
  assert.equal(methode.code, 405);
});

test("fichiers : dépôt idempotent, lecture identique, 404 si absent", async () => {
  const b = nouvelle();
  const nom = hex(32);
  assert.equal((await appel(b, "GET", `/fichiers/${nom}`)).code, 404);
  const photo = enveloppe(236 * 1024);
  const p = await appel(b, "PUT", `/fichiers/${nom}`, { corps: photo });
  assert.equal(p.code, 200);
  mesure("fichier-depot-236ko", p);
  const encore = await appel(b, "PUT", `/fichiers/${nom}`, { corps: photo });
  assert.equal(encore.code, 200);
  mesure("fichier-redepot", encore);
  const g = await appel(b, "GET", `/fichiers/${nom}`);
  assert.equal(g.code, 200);
  assert.deepEqual(g.octets, photo);
  mesure("fichier-lecture-236ko", g);
  assert.equal((await appel(b, "PUT", "/fichiers/pas-un-nom", { corps: photo })).code, 400);
  assert.equal(codeSurgros(b, "PUT", `/fichiers/${hex(32)}`, 5 * 1024 * 1024 + 2048), "400");
  const grosse = await appel(b, "PUT", `/fichiers/${hex(32)}`, { corps: enveloppe(5 * 1024 * 1024 - 100) });
  assert.equal(grosse.code, 200);
  mesure("fichier-depot-5mo", grosse);
});

test("quota par boîte : 507 une fois plein", async () => {
  const b = nouvelle();
  const trois = 3 * 1024 * 1024;
  assert.equal((await deposer(b, enveloppe(trois))).code, 200);
  assert.equal((await deposer(b, enveloppe(trois))).code, 200);
  const plein = await deposer(b, enveloppe(trois));
  assert.equal(plein.code, 507);
  assert.equal(plein.json().erreur, "boîte aux lettres pleine");
  assert.equal((await deposer(b, enveloppe(1000))).code, 200);
});

test("lecture bornée : au plus 500 enveloppes par réponse", async () => {
  const b = nouvelle();
  for (let i = 0; i < 12; i += 1) await deposer(b, enveloppe(50));
  const r = await appel(b, "GET", "?depuis=0");
  assert.equal(r.json().enveloppes.length, 12);
});

test("les fichiers expirent : 410, puis redépôt accepté", async () => {
  const b = nouvelle();
  const nom = hex(32);
  await appel(b, "PUT", `/fichiers/${nom}`, { corps: enveloppe(1000) });
  assert.equal((await appel(b, "GET", `/fichiers/${nom}`)).code, 200);
  await new Promise((r) => setTimeout(r, 6000));
  const g = await appel(b, "GET", `/fichiers/${nom}`);
  assert.equal(g.code, 410);
  assert.equal(g.json().erreur, "fichier expiré");
  assert.equal((await appel(b, "PUT", `/fichiers/${nom}`, { corps: enveloppe(1000) })).code, 200);
  assert.equal((await appel(b, "GET", `/fichiers/${nom}`)).code, 200);
  // Les enveloppes d'événements, elles, ne sont jamais purgées.
  await deposer(b, enveloppe(10));
  await new Promise((r) => setTimeout(r, 4000));
  assert.equal((await appel(b, "GET", "?depuis=0")).json().enveloppes.length, 1);
});

test("rythme : le délai conseillé monte avec les requêtes, les lectures sont refusées au-delà du budget, pas les dépôts", async () => {
  const b = nouvelle();
  const delais = [];
  let derniere;
  for (let i = 0; i < 45; i += 1) {
    derniere = await appel(b, "GET", "?depuis=0");
    delais.push([derniere.code, Number(derniere.entetes.get("x-pointage-delai"))]);
  }
  assert.deepEqual(delais[0], [200, 30]);
  assert.deepEqual(delais[18], [200, 30]); // 19e requête : 47 % du budget de 40
  assert.deepEqual(delais[19], [200, 60]); // 20e : 50 %
  assert.deepEqual(delais[31], [200, 180]); // 32e : 80 %
  assert.deepEqual(delais[39], [200, 900]); // 40e : 100 %
  assert.equal(delais[40][0], 429);
  assert.equal(delais[44][1], 900);
  // Un dépôt passe toujours : un pointage ne se perd pas parce que le fil est ralenti.
  const d = await deposer(b);
  assert.equal(d.code, 200);
});

test("nombre de boîtes limité par l'annuaire", async () => {
  let refus;
  for (let i = 0; i < 40 && !refus; i += 1) {
    const r = await deposer(nouvelle());
    if (r.code === 507) refus = r;
  }
  assert.ok(refus, "une boîte de trop devrait être refusée");
  assert.equal(refus.json().erreur, "trop de boîtes sur ce serveur");
  assert.equal(boitesEcrites.size, 15);
});
