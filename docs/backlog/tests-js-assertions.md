# Tests JS : assertions non bloquantes

`tests/heures.test.mjs` utilise `console.assert`, qui affiche l'échec sans faire échouer `node` : check.sh resterait vert. Passer à `node:assert/strict` comme `tests/journee.test.mjs`. Hors périmètre de l'ADR 0003.
