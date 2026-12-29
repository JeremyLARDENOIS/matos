use super::{AGENT_ACTOR_PREFIX, is_agent_actor};
use crate::domain::{
    card::{Card, Column},
    crew::{ConnectorGrants, CrewAgent},
    execution::RepositoryRef,
};

pub struct Delegator<'a> {
    pub card: &'a Card,
    pub agent: &'a CrewAgent,
}

impl Delegator<'_> {
    fn vouches_for(&self, repository: &RepositoryRef) -> bool {
        !matches!(self.card.column, Column::Done | Column::Rejected)
            && self.agent.can_delegate()
            && !self.agent.archived
            && !self.agent.paused
            && lists(self.card, repository)
    }
}

fn lists(card: &Card, repository: &RepositoryRef) -> bool {
    card.attributes
        .repositories
        .as_slice()
        .iter()
        .filter_map(|name| name.parse::<RepositoryRef>().ok())
        .any(|named| same_repository(&named, repository))
}

fn same_repository(left: &RepositoryRef, right: &RepositoryRef) -> bool {
    left.owner().eq_ignore_ascii_case(right.owner())
        && left.name().eq_ignore_ascii_case(right.name())
}

pub fn chosen_by_member(repository: &RepositoryRef, task: &Card) -> bool {
    let by_agent = task.created_by.actor.as_deref().is_some_and(is_agent_actor);
    !by_agent && lists(task, repository)
}

pub fn may_work_on(agent: &CrewAgent, repository: &RepositoryRef, task: &Card) -> bool {
    agent.repository_grants.allows(repository) || chosen_by_member(repository, task)
}

pub fn delegated(repository: &RepositoryRef, task: &Card, parents: &[Delegator<'_>]) -> bool {
    if !lists(task, repository) {
        return false;
    }
    for parent in parents {
        if !parent.vouches_for(repository) {
            return false;
        }
        if may_work_on(parent.agent, repository, parent.card) {
            return true;
        }
    }
    false
}

pub fn delegated_connectors<'a>(
    own: &'a ConnectorGrants,
    task: &Card,
    parents: &[Delegator<'_>],
) -> Vec<&'a str> {
    let mut allowed: Vec<&str> = own.as_slice().iter().map(String::as_str).collect();
    let mut current = task;
    let mut above = parents.iter();
    while let Some(delegator) = current
        .created_by
        .actor
        .as_deref()
        .and_then(|actor| actor.strip_prefix(AGENT_ACTOR_PREFIX))
        .filter(|_| current.attributes.parent_id.is_some())
    {
        let Some(parent) = above
            .next()
            .filter(|parent| parent.agent.slug.as_str() == delegator)
        else {
            return Vec::new();
        };
        allowed.retain(|slug| {
            parent
                .agent
                .connector_grants
                .as_slice()
                .iter()
                .any(|held| held == slug)
        });
        current = parent.card;
    }
    allowed
}

#[cfg(test)]
pub(crate) mod tests {
    use chrono::Utc;
    use matos_common::{AgentId, CardId, OrganizationId};
    use serde_json::json;

    use super::*;
    use crate::domain::{
        agent_task::actor_of,
        card::{Author, Card, CardTitle, attributes::Attributes},
        client::links::Links,
        crew::{AgentConfig, ConnectorGrants, RepositoryGrants, tests::agent},
    };

    fn repository(name: &str) -> RepositoryRef {
        name.parse().unwrap()
    }

    pub(crate) fn lead(grants: &[&str], can_delegate: bool) -> CrewAgent {
        let mut lead = agent(OrganizationId::new(), "lead");
        lead.id = AgentId::new();
        lead.repository_grants =
            RepositoryGrants::try_from(grants.iter().map(|g| (*g).to_owned()).collect::<Vec<_>>())
                .unwrap();
        lead.config = AgentConfig::try_from(json!({ "canDeleg": can_delegate })).unwrap();
        lead
    }

    pub(crate) fn card(repositories: &[&str], column: Column) -> Card {
        let now = Utc::now();
        let attributes = Attributes {
            repositories: repositories
                .iter()
                .map(|r| (*r).to_owned())
                .collect::<Vec<_>>()
                .try_into()
                .unwrap(),
            ..Attributes::default()
        };
        Card {
            id: CardId::new(),
            organization_id: OrganizationId::new(),
            title: CardTitle::try_from("Audit".to_owned()).unwrap(),
            description: String::new(),
            column,
            provenance: None,
            created_by_run: None,
            created_by: Author {
                subject: "user-1".into(),
                actor: None,
            },
            version: 1,
            created_at: now,
            updated_at: now,
            repository_hint: None,
            links: Links::default(),
            attributes,
        }
    }

    pub(crate) fn subtask(repositories: &[&str], column: Column) -> Card {
        let mut subtask = card(repositories, column);
        subtask.created_by.actor = Some(actor_of("lead"));
        subtask
    }

    fn own() -> Card {
        subtask(&["acme/web", "acme/api"], Column::Todo)
    }

    #[test]
    fn a_member_opens_a_repository_to_the_agent_for_their_task_only() {
        let agent = lead(&["acme/api"], false);
        let web = repository("Acme/Web");
        assert!(may_work_on(
            &agent,
            &web,
            &card(&["acme/web"], Column::Todo)
        ));
        assert!(!may_work_on(&agent, &web, &card(&[], Column::Todo)));
        assert!(!may_work_on(
            &agent,
            &web,
            &subtask(&["acme/web"], Column::Todo)
        ));
    }

    #[test]
    fn a_repository_the_member_chose_is_handed_down() {
        let parent = lead(&["acme/api"], true);
        let task = card(&["acme/web"], Column::InProgress);
        let chain = [Delegator {
            card: &task,
            agent: &parent,
        }];
        assert!(delegated(&repository("acme/web"), &own(), &chain));
    }

    #[test]
    fn only_what_the_subtask_itself_lists_is_handed_down() {
        let parent = lead(&["acme/web", "acme/api"], true);
        let task = card(&["acme/web", "acme/api"], Column::InProgress);
        let chain = [Delegator {
            card: &task,
            agent: &parent,
        }];
        let subtask = card(&["acme/web"], Column::Todo);
        assert!(delegated(&repository("acme/web"), &subtask, &chain));
        assert!(!delegated(&repository("acme/api"), &subtask, &chain));
    }

    #[test]
    fn a_parent_that_holds_and_lists_the_repository_hands_it_down() {
        let parent = lead(&["acme/web"], true);
        let task = card(&["acme/web"], Column::InProgress);
        let chain = [Delegator {
            card: &task,
            agent: &parent,
        }];
        assert!(delegated(&repository("Acme/Web"), &own(), &chain));
    }

    #[test]
    fn a_repository_outside_the_parent_task_is_not_handed_down() {
        let parent = lead(&["acme/web", "acme/api"], true);
        let task = card(&["acme/web"], Column::InProgress);
        let chain = [Delegator {
            card: &task,
            agent: &parent,
        }];
        assert!(!delegated(&repository("acme/api"), &own(), &chain));
    }

    #[test]
    fn a_parent_cannot_hand_down_what_it_does_not_hold() {
        let parent = lead(&["acme/api"], true);
        let task = subtask(&["acme/web"], Column::InProgress);
        let chain = [Delegator {
            card: &task,
            agent: &parent,
        }];
        assert!(!delegated(&repository("acme/web"), &own(), &chain));
    }

    #[test]
    fn a_parent_without_the_right_to_delegate_hands_nothing_down() {
        let parent = lead(&["acme/web"], false);
        let task = card(&["acme/web"], Column::InProgress);
        let chain = [Delegator {
            card: &task,
            agent: &parent,
        }];
        assert!(!delegated(&repository("acme/web"), &own(), &chain));
    }

    #[test]
    fn access_ends_with_the_parent_task() {
        let parent = lead(&["acme/web"], true);
        for column in [Column::Done, Column::Rejected] {
            let task = card(&["acme/web"], column);
            let chain = [Delegator {
                card: &task,
                agent: &parent,
            }];
            assert!(!delegated(&repository("acme/web"), &own(), &chain));
        }
    }

    #[test]
    fn a_paused_or_archived_parent_hands_nothing_down() {
        let task = card(&["acme/web"], Column::InProgress);
        let mut paused = lead(&["acme/web"], true);
        paused.paused = true;
        let mut archived = lead(&["acme/web"], true);
        archived.archived = true;
        for parent in [&paused, &archived] {
            let chain = [Delegator {
                card: &task,
                agent: parent,
            }];
            assert!(!delegated(&repository("acme/web"), &own(), &chain));
        }
    }

    #[test]
    fn access_passes_through_a_middle_agent_that_may_delegate() {
        let root = lead(&["acme/web"], true);
        let middle = lead(&[], true);
        let root_task = card(&["acme/web"], Column::InProgress);
        let middle_task = card(&["acme/web"], Column::InProgress);
        let chain = [
            Delegator {
                card: &middle_task,
                agent: &middle,
            },
            Delegator {
                card: &root_task,
                agent: &root,
            },
        ];
        assert!(delegated(&repository("acme/web"), &own(), &chain));
    }

    #[test]
    fn a_middle_agent_that_may_not_delegate_cuts_the_chain() {
        let root = lead(&["acme/web"], true);
        let middle = lead(&[], false);
        let root_task = card(&["acme/web"], Column::InProgress);
        let middle_task = card(&["acme/web"], Column::InProgress);
        let chain = [
            Delegator {
                card: &middle_task,
                agent: &middle,
            },
            Delegator {
                card: &root_task,
                agent: &root,
            },
        ];
        assert!(!delegated(&repository("acme/web"), &own(), &chain));
    }

    #[test]
    fn a_task_without_parent_has_nothing_handed_down() {
        assert!(!delegated(&repository("acme/web"), &own(), &[]));
    }

    fn grants(slugs: &[&str]) -> ConnectorGrants {
        ConnectorGrants::try_from(slugs.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>())
            .unwrap()
    }

    fn holder(slugs: &[&str]) -> CrewAgent {
        let mut agent = lead(&[], true);
        agent.connector_grants = grants(slugs);
        agent
    }

    fn by_agent(mut card: Card) -> Card {
        card.created_by.actor = Some(actor_of("lead"));
        card.attributes.parent_id = Some(CardId::new());
        card
    }

    #[test]
    fn a_subtask_keeps_only_the_connectors_its_delegator_holds() {
        let parent = holder(&["github", "mestier"]);
        let task = card(&[], Column::InProgress);
        let subtask = by_agent(card(&[], Column::Todo));
        let chain = [Delegator {
            card: &task,
            agent: &parent,
        }];
        let own = grants(&["mestier", "slack", "github"]);
        assert_eq!(
            delegated_connectors(&own, &subtask, &chain),
            vec!["mestier", "github"]
        );
    }

    #[test]
    fn a_nested_subtask_keeps_only_what_every_delegator_holds() {
        let root = holder(&["github", "mestier"]);
        let middle = holder(&["mestier", "slack"]);
        let root_task = card(&[], Column::InProgress);
        let middle_task = by_agent(card(&[], Column::InProgress));
        let subtask = by_agent(card(&[], Column::Todo));
        let chain = [
            Delegator {
                card: &middle_task,
                agent: &middle,
            },
            Delegator {
                card: &root_task,
                agent: &root,
            },
        ];
        let own = grants(&["github", "mestier", "slack"]);
        assert_eq!(
            delegated_connectors(&own, &subtask, &chain),
            vec!["mestier"]
        );
    }

    #[test]
    fn a_card_created_by_a_human_keeps_all_the_connectors() {
        let parent = holder(&[]);
        let task = by_agent(card(&[], Column::InProgress));
        let subtask = card(&[], Column::Todo);
        let chain = [Delegator {
            card: &task,
            agent: &parent,
        }];
        let own = grants(&["github", "mestier"]);
        assert_eq!(
            delegated_connectors(&own, &subtask, &chain),
            vec!["github", "mestier"]
        );
    }

    #[test]
    fn a_human_card_in_the_middle_stops_the_walk() {
        let root = holder(&[]);
        let middle = holder(&["mestier"]);
        let root_task = card(&[], Column::InProgress);
        let middle_task = card(&[], Column::InProgress);
        let subtask = by_agent(card(&[], Column::Todo));
        let chain = [
            Delegator {
                card: &middle_task,
                agent: &middle,
            },
            Delegator {
                card: &root_task,
                agent: &root,
            },
        ];
        let own = grants(&["github", "mestier"]);
        assert_eq!(
            delegated_connectors(&own, &subtask, &chain),
            vec!["mestier"]
        );
    }

    #[test]
    fn a_task_without_parent_keeps_all_the_connectors() {
        let own = grants(&["github", "mestier"]);
        let mut task = card(&[], Column::Todo);
        task.created_by.actor = Some(actor_of("lead"));
        assert_eq!(
            delegated_connectors(&own, &task, &[]),
            vec!["github", "mestier"]
        );
    }

    #[test]
    fn a_delegated_card_whose_chain_is_broken_keeps_no_connector() {
        let own = grants(&["github", "mestier"]);
        let subtask = by_agent(card(&[], Column::Todo));
        assert!(delegated_connectors(&own, &subtask, &[]).is_empty());
    }

    #[test]
    fn a_parent_now_held_by_another_agent_hands_down_nothing() {
        let mut other = holder(&["github", "mestier"]);
        other.slug = crate::domain::crew::Slug::try_from("other".to_owned()).unwrap();
        let task = card(&[], Column::InProgress);
        let subtask = by_agent(card(&[], Column::Todo));
        let chain = [Delegator {
            card: &task,
            agent: &other,
        }];
        let own = grants(&["github", "mestier"]);
        assert!(delegated_connectors(&own, &subtask, &chain).is_empty());
    }

    #[test]
    fn a_card_the_captain_created_keeps_all_the_connectors() {
        let parent = holder(&[]);
        let task = card(&[], Column::InProgress);
        let mut subtask = card(&[], Column::Todo);
        subtask.created_by.actor = Some(crate::domain::conversation::CAPTAIN_AGENT.to_owned());
        let chain = [Delegator {
            card: &task,
            agent: &parent,
        }];
        let own = grants(&["github", "mestier"]);
        assert_eq!(
            delegated_connectors(&own, &subtask, &chain),
            vec!["github", "mestier"]
        );
    }

    #[test]
    fn a_delegator_cannot_add_a_connector_the_assignee_lacks() {
        let parent = holder(&["github", "slack"]);
        let task = card(&[], Column::InProgress);
        let subtask = by_agent(card(&[], Column::Todo));
        let chain = [Delegator {
            card: &task,
            agent: &parent,
        }];
        let own = grants(&["github"]);
        assert_eq!(delegated_connectors(&own, &subtask, &chain), vec!["github"]);
    }
}
