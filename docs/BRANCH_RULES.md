# Branch and Merge Rules

Project: IIUC Live Campus Map
Maintainer: Montaherul Islam (Lead + Integration)
Remote: https://github.com/montaherul/IIUC_Map

## Branch model

One long-lived branch per member, named exactly as in the team plan:

| Branch | Owner area |
|---|---|
| `montaherul` | Lead, contract, integration, deployment, report |
| `rakib` | Schema, auth, approval, API/role tests, health, backup |
| `ibrahim` | Socket contract, audience rooms, pause/resume, expiry, privacy evidence |
| `jamiul` | Map page, layers, search, distance, mobile, tile fallback |
| `arfin` | Student/teacher pages, audience picker, favourites, recents, i18n |
| `sajid` | Admin approval UI, map picker, boundary editor, reports, notices, logs |
| `deep` | Verified campus data, enrichment, provenance, QR links |
| `romen` | Vercel + backend deployment, test evidence, setup guide |

All eight branches exist in the repository. They are integration lanes, not a
license to rewrite another owner's module.

## Rules

1. No direct pushes to `main`.
2. Every change lands on the owner's named branch and opens a pull request to
   `main`.
3. The lead reviews every PR; no one merges their own branch.
4. A PR must be scoped to one owner area and one vertical slice.
5. Contract changes (REST/Socket/schema/GeoJSON) are announced the same day and
   updated in the same PR.
6. A task is done only when it works end to end for every affected role and its
   test passes.
7. Integration fixes made by the lead in another owner's module must be listed
   in the PR description and in `docs/INTEGRATION_REPORT.md`.
8. No secrets, `.env` files, SQLite databases, or generated logs in a PR.
9. No fake data, fake GPS, or dead buttons.

## PR checklist

- [ ] Branch is the owner's named branch; diff matches the frozen contract.
- [ ] Server-side authorization on every protected action.
- [ ] Real API/socket call, not placeholder data.
- [ ] Schema change is in `src/db/schema.sql`/migrations, not hand-edited.
- [ ] Audit entry for every admin action.
- [ ] Tests added or updated; `npm run lint` and `npm test` pass.
- [ ] No secrets/database files; no unrelated files.
- [ ] UI has loading, empty, error, and refusal states.
- [ ] Docs updated if behavior or contract changed.

## Merge order

1. Foundation and contract (schema/auth/approval).
2. Realtime and privacy (selected audience, pause/resume, stale sweep).
3. Map/data shape after the GeoJSON contract is frozen.
4. Pages/admin UI after APIs are stable.
5. Deployment/docs from merged `main`.

## After each merge

1. Pull `main`.
2. Run `npm run lint` and `npm test`.
3. Smoke-test register/login, map, share/pause/stop, admin approval.
4. Update the task board and contract docs if needed.
5. Announce the merge and any contract change.

## Current repository state (integration pass)

- Local branches for all eight names were created from the current `main`.
- The integration pass is currently a working-tree change set on `main`; it must
  be committed, pushed on `montaherul`, and reviewed before the final handover.
- Real GitHub PR history and remote branch pushes require repository
  credentials and a human reviewer; they cannot be fabricated locally.
