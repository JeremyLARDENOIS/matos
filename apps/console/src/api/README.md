# API

`api.client.ts` et `api.tanstack.ts` sont générés par `pnpm gen:api` depuis la spec commitée
`openapi/matos.json` (`API_SPEC` pour une autre source), sans le paramètre `Idempotency-Key` que
`idempotency.ts` ajoute lui-même. Ne jamais les éditer à la main.

Après toute modification de l'API, depuis la racine :

```bash
cargo run -p matos-api -- openapi > openapi/matos.json
(cd apps/console && pnpm gen:api)
```

La CI échoue si la spec ne correspond plus au code (test de `matos-api`) ou si le client ne correspond
plus à la spec (job console).

`api.fetch.ts` expose `fetcher` (type `Fetcher['fetch']` généré) : Bearer depuis le store d'auth, erreurs `ApiRequestError`.
`index.ts` exporte les instances uniques `api` et `tanstackApi`.
