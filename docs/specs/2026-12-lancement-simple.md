# Spec : lancement simple, « décris ta tâche, le reste se déroule »

Statut : proposée le 2026-12-20. Taille L, trois PR : #143, #144, #145. Les décisions marquées **(à confirmer)** sont prises par défaut.

## Objectif

1. Un membre décrit sa tâche dans le Composer et l'envoie. Il n'a rien d'autre à choisir : Matos confie la tâche à l'agent spécialisé qui convient et dit pourquoi.
2. Un membre peut aussi lancer une tâche sans agent spécialisé, en choisissant seulement un modèle.
3. Une organisation neuve dispose d'agents spécialisés dès le premier jour, créés en un clic depuis un catalogue de gabarits.

Les routeurs et harnais classiques (Orca, Conductor) font choisir un outil et un modèle, puis ouvrent un chat. Matos garde ses agents spécialisés (modèle, instructions, compétences, droits) et ajoute ce qui manque pour ne plus avoir à les choisir.

## État actuel (vérifié dans le code)

- Un agent est obligatoire pour lancer une tâche :
  - Le Composer (`apps/console/src/domain/tasks/feature/task-composer.tsx:73`) bloque l'envoi tant qu'aucun agent n'est choisi.
  - `POST /api/v1/cards` ne démarre un run que si la carte a un `assignee_agent_id` (`libs/handlers-cards/src/create_card.rs:115`).
- Le Composer préselectionne, dans cet ordre :
  1. l'agent passé en paramètre ;
  2. l'agent par défaut de l'organisation (`useDefaultAgent`, `libs/core/src/application/organization.rs:42`) ;
  3. le seul agent s'il n'y en a qu'un.
- Un agent (`libs/handlers-team/src/response.rs:16`) porte :
  - un nom, un rôle, une description ;
  - un modèle, des instructions, des compétences ;
  - des droits sur les connecteurs et les dépôts ;
  - un supérieur (`reports_to`), un état « en pause » et des révisions.
- Le harnais d'un run se déduit du modèle de l'agent (`libs/core/src/domain/execution/harness.rs:102`) :
  - `claude-*` → Claude Code ;
  - la liste Codex → Codex ;
  - la liste Mistral → Vibe ;
  - la liste Antigravity → Antigravity.
- Un run exige l'identité FerrisKey de l'agent (409 `agent_identity_not_active`), un dépôt présent dans ses `repository_grants` et un budget disponible (`libs/handlers-cards/src/run_agent.rs:145`).
- Rôles de modèle existants (`apps/console/src/domain/providers/roles.ts`) : Capitaine, Extracteur, Rédacteur, Juge, Intégrateur, Exécutant, Lecteur, Transcripteur, Recherche. Aucun ne choisit un agent.
- Le Capitaine n'a que les outils du MCP Kanban et `list_repositories` (`libs/handlers-conversations/src/tools.rs`). Il ne connaît pas les agents.
- Aucun gabarit d'agent n'existe. L'issue #5 prévoit un catalogue d'angles d'audit (sécurité, architecture, performance, tests, dette), limité à l'audit.

## Décisions

| # | Décision | Option retenue | Option écartée |
|---|---|---|---|
| L1 | Lancer sans agent spécialisé | **Un agent « Généraliste » créé avec chaque organisation**, sans instructions métier, modifiable comme les autres agents. Il garde l'identité FerrisKey, les droits, le budget et l'audit déjà en place | Un run sans agent, qui demanderait un second chemin pour les droits et l'identité |
| L2 | Choisir un modèle pour un run | **Champ `model` facultatif à la création de la carte et au lancement d'un run.** Il remplace le modèle de l'agent pour ce run seulement. Il est permis sur tous les agents **(à confirmer)** | Limité au Généraliste ; copie de l'agent avec un autre modèle |
| L3 | Choix automatique de l'agent | **Un nouveau rôle de modèle « Routeur »**, un modèle de chat bon marché. Il reçoit la demande et la fiche de chaque agent utilisable (nom, rôle, description, compétences), et renvoie un agent et une raison en JSON validé | Faire router le Capitaine ; un classement par embeddings seul |
| L4 | Moment du routage | **À l'envoi, puis le run démarre aussitôt.** Le fil affiche « Confié à X : raison · Changer ». « Changer » arrête le run et le relance avec l'agent choisi | Un aperçu pendant la frappe (coût par frappe) ; une étape de confirmation (un clic de plus) |
| L5 | Repli du routage | **Le Généraliste**, si le Routeur ne répond pas, renvoie un agent hors liste ou n'a pas de rôle configuré | Une erreur qui bloque l'envoi |
| L6 | Choix par défaut du Composer | **« Automatique »** dès que l'organisation a au moins deux agents utilisables. Sinon, l'agent unique | Toujours l'agent par défaut de l'organisation |
| L7 | Gabarits | **Fichiers versionnés dans le dépôt et embarqués dans le binaire**, un par gabarit : nom, rôle, description, instructions, compétences, modèle conseillé, teinte. « Créer depuis un gabarit » préremplit le formulaire de création, et on peut tout modifier avant d'enregistrer | Table en base modifiable par chaque organisation ; marketplace |
| L8 | Droits d'un agent créé depuis un gabarit | **Aucun droit de dépôt ni de connecteur.** L'admin les donne, comme pour un agent créé à la main | Droits suggérés par le gabarit |
| L9 | Premier catalogue | **Audit des tests** (unitaires, intégration, Gherkin), **Optimisation mémoire Rust**, **DevOps** (K8s, CI, Docker, infra), **Sécurité**, **Relecture de PR**, **Documentation**. Les angles d'audit de #5 réutiliseront ces gabarits **(à confirmer)** | Un catalogue large dès la première version |

## Glossaire

| Terme | Définition | Synonyme écarté |
|---|---|---|
| Agent spécialisé | Agent de l'équipe avec un modèle, des instructions et des compétences propres à un domaine. | « persona », « bot » |
| Généraliste | Agent créé avec l'organisation, sans spécialité, qui reçoit les tâches que personne ne prend. | « agent par défaut » (déjà le nom d'un réglage) |
| Routage | Choix automatique de l'agent spécialisé qui reçoit une tâche. | « dispatch », « triage » (déjà utilisé pour les issues) |
| Routeur | Rôle de modèle qui fait le routage. | « orchestrateur » |
| Gabarit d'agent | Fiche prête à l'emploi qui préremplit la création d'un agent. | « modèle d'agent » (confusion avec le modèle de langage), « template » |
| Modèle du run | Modèle choisi pour un seul run, à la place de celui de l'agent. | « override » |

## Invariants

1. Le Routeur ne choisit qu'un agent que l'appelant pourrait choisir à la main : non archivé, pas en pause, avec accès aux dépôts demandés. La réponse est validée contre cette liste. Un agent hors liste fait passer au Généraliste, jamais à l'agent nommé. [type : `RoutedAgent::try_from(candidats, réponse)` ; test]
2. Le routage n'élargit aucun droit. Le run part avec les droits, l'identité et le budget de l'agent choisi, comme un lancement manuel. [test]
3. Le modèle du run doit être servi par un harnais et un fournisseur connecté. Sinon : 422 `model_not_available`, et aucun run ne démarre. [type : `RunModel::try_from` ; test]
4. Chaque organisation a exactement un Généraliste. Il peut être modifié ou mis en pause, mais pas archivé ni supprimé. [index unique partiel ; test]
5. L'appel au Routeur passe par le contrôle de budget, comme tout appel de modèle. Un budget épuisé fait passer au Généraliste sans appel au Routeur, et le run est ensuite refusé par le contrôle habituel. [test]
6. Chaque routage est tracé : agent choisi, raison, modèle du Routeur, coût. La trace est visible dans le fil et dans l'audit. [test]
7. Un gabarit ne contient ni droit, ni secret, ni identifiant d'organisation. [test sur le catalogue]

## Hors périmètre

- Découper une tâche entre plusieurs agents. La délégation `delegate_task` existe déjà ; l'orchestration viendra plus tard.
- Le routage dans le chat du Capitaine (#97).
- L'export et l'import d'agents sous forme de fichiers.
- Des gabarits créés par les organisations.
- Les autres points de la comparaison avec Orca, chacun avec son issue : relance sur une revue ou une CI rouge (#146), annotation du diff (#147), commandes dans `.matos.toml` (#148), notifications (#149), mémoire par agent (#150).

## PR 1 : Généraliste et modèle du run (M), #143

- **Migration :**
  - colonne `agents.generalist BOOLEAN NOT NULL DEFAULT FALSE` ;
  - index unique partiel par organisation ;
  - création du Généraliste pour les organisations existantes.
- **Core :**
  - le Généraliste est créé avec l'organisation ;
  - l'archiver ou le supprimer renvoie 409 `generalist_required` ;
  - `RunModel` valide le modèle contre `harness.rs` et les fournisseurs connectés.
- **API :**
  - `model` facultatif sur `CreateCardRequest` et `RunAgentRequest` ;
  - le modèle du run est enregistré sur le run et repris dans le reçu.
- **Console :**
  - le menu agent du Composer gagne une entrée « Sans agent spécialisé », avec un sous-menu des modèles disponibles ;
  - une puce « Modèle : x » s'affiche quand un modèle est choisi pour le run ;
  - le Généraliste porte un badge dans la liste des agents.
- **Tests :** voir Acceptance 1 à 4.

## PR 2 : catalogue de gabarits (S-M), #144

- **Fichiers :**
  - `libs/core/src/domain/agent_template/catalog/<slug>.toml`, un par gabarit de L9, embarqués dans le binaire (`include_str!`) ;
  - les instructions sont en français, dans le ton des agents existants ;
  - les compétences existent dans le catalogue des compétences ou sont ajoutées avec la PR.
- **API :** `GET /api/v1/team/agent-templates` renvoie le catalogue embarqué. Lecture seule.
- **Console :**
  - « Créer depuis un gabarit » sur la page Agents, qui préremplit l'assistant existant (`wizard-view.tsx`) ;
  - si l'organisation n'a que le Généraliste, la page Agents propose le catalogue.
- **Tests :** voir Acceptance 5 et 6.

## PR 3 : routage automatique (M), #145

- **Rôle :** `router` dans les affectations de modèles (`ModelAssignmentsDto`), libellé « Routeur », capacité `chat`, sans repli : sans modèle, le routage passe au Généraliste.
- **Core :**
  - un service `route_task(demande, candidats)` appelle le Routeur avec une sortie JSON `{agent_id, reason}` ;
  - il valide la réponse (invariant 1) et enregistre la trace (invariant 6).
- **API :**
  - `assignee_agent_id` accepte la valeur `auto` à la création de la carte ;
  - la réponse renvoie l'agent choisi et la raison.
- **Console :**
  - « Automatique » en tête du menu agent, choisi par défaut (L6) ;
  - le fil affiche « Confié à X : raison · Changer » ;
  - « Changer » arrête le run et le relance avec un autre agent.
- **Tests :** voir Acceptance 7 à 11.

## Acceptance

1. Sans choisir d'agent, un membre choisit « Sans agent spécialisé » puis un modèle Codex. Le run démarre sur le Généraliste avec le harnais Codex. [test API + console]
2. Un modèle qu'aucun fournisseur connecté ne sert renvoie 422 `model_not_available`, et aucun run n'existe. [test API]
3. Archiver le Généraliste renvoie 409 `generalist_required`. [test API]
4. Une organisation créée après la migration a un Généraliste, et une seule. [test d'intégration Postgres]
5. `GET /api/v1/team/agent-templates` renvoie les six gabarits de L9, sans droit ni secret. [test API + test du catalogue]
6. « Créer depuis un gabarit » ouvre l'assistant prérempli, et l'agent enregistré n'a aucun droit de dépôt. [test console + API]
7. Avec trois agents spécialisés, une demande « réduis les allocations du parser Rust » est confiée à l'agent Optimisation mémoire Rust. La raison s'affiche dans le fil. [test avec un Routeur simulé]
8. Un Routeur qui renvoie un agent archivé, inconnu ou sans accès au dépôt fait passer au Généraliste. [test unitaire `RoutedAgent`]
9. Sans modèle pour le rôle Routeur, ou en cas d'erreur du fournisseur, la tâche part au Généraliste. Le fil le dit. [test]
10. Le coût de l'appel au Routeur entre dans `budget_spend` et dans les métriques. [test d'intégration Postgres]
11. « Changer » sur une tâche routée arrête le run et en démarre un avec l'agent choisi. La trace garde les deux choix. [test API + console]

## Vérification (sortie)

```sh
cargo nextest run --workspace
cargo clippy --workspace --all-targets -- -D warnings
cd apps/console && pnpm biome check src && pnpm tsc --noEmit && pnpm vitest run
```
