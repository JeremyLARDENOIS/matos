# Spec : refonte de la console « Studio »

Statut : prête à implémenter, 2026-12-20. Taille XL, livrée en 9 PR (voir « Lots »).
Maquette de référence : https://claude.ai/artifact/3YX5hkaC1ivSL9pra1HVEX (canevas Design, 13 écrans + 4 composants).
Les sources de la maquette sont dans `maquette/` (une page par fichier `.dc.html`, styles en ligne lisibles) et les captures dans `captures/`.

Cette spec remplace la direction du 2026-11-17 (`docs/specs/2026-11-console-ui-refresh.md`) pour le look, pas pour la structure : stack, conventions (`docs/CONVENTIONS.md` §14), routes et domaines restent ceux du dépôt.

## Objectif

Une console sobre et premium, inspirée dans ses principes de Mistral Studio (rien n'est copié, cf. `PRODUCT.md`) : fond blanc cassé, surfaces à plat, grands titres, sections « Titre + phrase grise », crabes en pixel art pour les agents. Le contrôle humain (proposé → validé, approbations, audit) reste au centre.

## Décisions

| # | Décision | Option retenue | Option écartée |
|---|---|---|---|
| S1 | Fond et surfaces | Fond `#FAFAF9`, cartes `#FFFFFF` bordées `#E8E8E4`, tuiles `#F2F2EF`, ombres quasi absentes | Gris froid `#f3f4f6` + panneaux encadrés |
| S2 | Accent | On garde le bleu `#3D5DF0` (liens `#2B47D1`) ; bouton principal **noir** `#16181D` | Indigo, accent coloré sur tous les boutons |
| S3 | Signaux | Inchangés (State-Only Rule, Amber Rule) : ambre = un humain doit agir | — |
| S4 | Arrondis | Courbes continues : `corner-shape: squircle` avec repli `border-radius` (cartes 14–18px, contrôles 8–10px, pilules 999px) | Rayon fixe 9px |
| S5 | Typo | Inter : titre de page 34px/600/-0.04em, titre de section 21px/600 + phrase grise 400, corps 14px ; JetBrains Mono pour identifiants, chemins, modèles | Corps 13px partout |
| S6 | Densité | Compromis : pages aérées, mais listes et tableaux restent serrés (lignes 13–14px, hauteur ~48px) | Tout dense ou tout aéré |
| S7 | Largeur | Contenu `max-width: 1120px` centré sur toutes les pages ; Réglages : groupes à 760px alignés à gauche ; fil d'une tâche : colonne de 720px | Largeurs différentes par page |
| S8 | Navigation | Une barre latérale unique (256px, repliable à 64px) groupée par verbes : (haut) Nouvelle tâche, Tableau de bord, Boîte de réception · **Travailler** · **Équipe** · **Contexte** · **Contrôler** ; carte « N agents actifs » + profil en bas | Rail + panneau, sections « Organisation » |
| S9 | Mascotte | Nouveau `PixelCrab` (grille 20×19, teinte = `hueOf(name)`, accessoires `hat`/`paper`/`clock`/`badge`) pour les tuiles et listes ; `CrabAvatar` et la `Mascot` animée restent pour les écrans existants qui les utilisent | Remplacer le crabe lisse |
| S10 | Composer | Composant unique « Que veux-tu confier à {agent} ? » : bouton + (Ajouter des fichiers, Projet ›, Dépôts › avec recherche, 3 dépôts max), pastilles retirables, sélecteur d'agent, modèle, envoyer. Réutilise `domain/tasks/ui/attach-menu.tsx` | Nouveau composant parallèle |
| S11 | Métriques | Onglets Projets · Agents · Modèles · Utilisateurs ; barre « coût par … » + tableau + total. L'onglet Tâches disparaît (doublon des indicateurs) | Garder Tâches |

## Tokens (`src/styles.css`, thème clair)

| Token | Avant | Après |
|---|---|---|
| `--background` | `#f3f4f6` | `#FAFAF9` |
| `--card` | `#ffffff` | `#FFFFFF` (inchangé) |
| `--secondary` / `--muted` / `--accent` | `#eceef2` | `#F0F0ED` |
| nouveau `--tile` | — | `#F2F2EF` |
| `--border` | `#dcdfe5` | `#E8E8E4` (hairline intérieure `#EFEFEB`) |
| `--muted-foreground` | `#5b606a` | `#6B6F76` (5:1 sur le fond) |
| `--foreground` | `#16181d` | inchangé |
| `--rail` | `#ffffff` | `#F7F7F5` ; élément actif `#EAEAE6` |
| `--primary` | `#3d5df0` | inchangé (accent, liens, barre « aujourd'hui ») |
| nouveau `--action` | — | `#16181D` (boutons principaux) |
| `--radius` | `0.4375rem` | `0.625rem` + utilitaire `.squircle { corner-shape: squircle }` |

Thème sombre : **non maquetté**. Dériver les mêmes rôles (fond chaud sombre, tuiles un cran plus clair) et vérifier AA ; à faire valider avant merge du lot 1.
Mettre à jour `DESIGN.md` (front-matter + sections Colors/Components) dans le lot 1.

## Écrans → routes → domaines

| Maquette | Route | Domaine / fichiers principaux | Notes |
|---|---|---|---|
| `Main` Tableau de bord | `/` | `domain/dashboard/*` | Titre « Proposer. Valider. Tracer. », Composer, « Commencer » (4 tuiles pixel), « À traiter » (= `attentionItems` + approbations), Activité (sélecteur Exécutions/Jetons/Coût, barre du jour en bleu), Équipe, pied Garde-fous |
| `Tasks` | `/tasks` | `domain/tasks/feature/tasks-page.tsx`, `ui/tasks-view.tsx` | Groupes À valider / En cours / À faire / Terminées, Valider-Rejeter en ligne, bascule Liste/Tableau |
| `TaskThread` | `/tasks/$taskId` | `task-page.tsx`, `ui/task-thread.tsx`, `agent-turn.tsx`, `run-checkpoints.tsx` | Outils repliables, diff, étapes en pastilles, carte « Ton accord est demandé », panneau Détails + Garde-fous |
| `Agents` | `/agents` | `domain/agent-team/*` | Cartes avec tuile pixel, rôle, modèle, local/cloud, accès, exécutions, coût ; carte « Recruter » |
| `Skills` | `/skills` | `domain/skills/*` | Cartes nom / slug / description / agents / origine |
| `Models` | `/settings/providers` + `/providers` | `domain/providers/*` | Rôles → modèle (admin seulement), fournisseurs avec test de connexion |
| `Sources` | `/sources` | `domain/sources/*` | Cartes source + « Derniers événements » (Traité / Ignoré / En échec) |
| `Connectors` | `/connectors/{-$tab}` | `domain/connectors/*` | Onglets Installés / Archivés, état OAuth (jeton expiré → Reconnecter) |
| `GitHub` | `/settings/integrations/github` | `domain/integrations/*`, `agent-team/ui/repository-grants-section.tsx` | App, identité du membre, tableau dépôts × agents |
| `Approvals` | `/approvals` | `domain/approvals/*` | Carte : règle, conséquence (`on_approve`), expiration ; historique |
| `Audit` | `/audit/{-$tab}` | `domain/audit/*` | Onglets existants ; ligne : gravité, agent, action → ressource, décision, coût ; ligne dépliable (sujet, `act`, jeton) |
| `Metrics` | `/metrics/{-$tab}` | `domain/metrics/*` | `projectRows`, `userRows` existent ; l'onglet Modèles s'agrège depuis `userRows[].details` (aucun endpoint nouveau a priori) |
| `Settings` | `/settings/organization` | `domain/organization/*` | Groupes à la manière des Réglages Apple ; interrupteurs |

## Composants à créer ou modifier

- `components/brand/pixel-crab.tsx` : porter `maquette/PixelCrab.dc.html` (même grille, mêmes couleurs dérivées de la teinte) ; `role="img"` + `aria-label` quand il a un sens, sinon `aria-hidden`.
- `components/layout/app-rail.tsx` + `nav-items.ts` : regroupement S8, repli 64px avec infobulles, compteurs ambre pour Tâches / Boîte de réception / Approbations.
- `components/layout/page-header.tsx` : titre 34px + phrase grise + action.
- `components/layout/section-title.tsx` (nouveau) : « Titre · phrase grise ».
- `domain/tasks/ui/composer.tsx` (extrait de `new-task-page.tsx`) : S10, réutilisé sur l'accueil et dans le fil.
- Tuile « Commencer » : carte `--tile` avec décor (traits, points, losange) et carte blanche inclinée contenant le `PixelCrab`.

## Lots (une PR chacun)

1. Tokens + `DESIGN.md` + utilitaire squircle (+ proposition thème sombre).
2. Navigation (S8) + `PixelCrab`.
3. Composer (S10).
4. Tableau de bord.
5. Tâches + fil d'une tâche.
6. Équipe : Agents, Compétences, Modèles.
7. Contexte : Sources, Connecteurs, GitHub.
8. Contrôler : Approbations, Audit, Réglages.
9. Métriques (onglets Projets / Agents / Modèles / Utilisateurs).

## Critères d'acceptation (chaque lot)

- `pnpm check`, `pnpm test` et le typage passent ; tests Vitest mis à jour ou ajoutés pour chaque composant touché.
- Aucune valeur hexadécimale brute dans les composants (Token Rule) : tout passe par `styles.css`.
- WCAG AA en clair et en sombre, focus visible, navigation clavier complète (barre latérale, menus du Composer, onglets), `prefers-reduced-motion` respecté.
- Textes en français, identiques à la maquette sauf données réelles.
- Les données de démonstration de la maquette ne sont **pas** recopiées : brancher les hooks existants ; une page sans backend garde le bandeau « démonstration » (`domain/<d>/mock/`).
- États vides, chargement et erreur pour chaque liste (non maquettés : suivre le style des sections « Titre + phrase grise »).
- Captures avant/après jointes à la PR.

## Hors périmètre / à confirmer

- Thème sombre et mobile (< 768px) non maquettés.
- Pages Projets, Chantiers, Routines, Artifacts, Boîte de réception : appliquer les tokens et la navigation, refonte de contenu plus tard.
- Si un chiffre de la maquette n'a pas d'équivalent dans l'API (ex. « délai avant décision »), l'afficher seulement s'il est calculable côté client, sinon ouvrir une issue.
