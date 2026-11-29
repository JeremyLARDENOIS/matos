use crate::domain::{
    card::{Card, Column},
    crew::CrewAgent,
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

pub fn delegated(repository: &RepositoryRef, task: &Card, parents: &[Delegator<'_>]) -> bool {
    if !lists(task, repository) {
        return false;
    }
    for parent in parents {
        if !parent.vouches_for(repository) {
            return false;
        }
        if parent.agent.repository_grants.allows(repository) {
            return true;
        }
    }
    false
}

#[cfg(test)]
pub(crate) mod tests {
    use chrono::Utc;
    use matos_common::{AgentId, CardId, OrganizationId};
    use serde_json::json;

    use super::*;
    use crate::domain::{
        card::{Author, Card, CardTitle, attributes::Attributes},
        client::links::Links,
        crew::{AgentConfig, RepositoryGrants, tests::agent},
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

    fn own() -> Card {
        card(&["acme/web", "acme/api"], Column::Todo)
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
        let task = card(&["acme/web"], Column::InProgress);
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
}
