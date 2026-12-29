use matos_common::CoreError;

use super::delegated_access::{Delegator, delegated, may_work_on};
use crate::domain::{
    card::{Card, Column},
    crew::CrewAgent,
    execution::RepositoryRef,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubtaskRefusal {
    #[error("this task is not assigned to you")]
    NotYourTask,
    #[error("this task is done or rejected: delegate from an open task")]
    TaskClosed,
    #[error("you may not delegate")]
    MayNotDelegate,
    #[error("no active agent named {0}")]
    UnknownAgent(String),
    #[error("{0} is not in your direct team")]
    NotInTeam(String),
    #[error("you cannot give access to {0}: it is not on this task or you do not hold it")]
    RepositoryNotHandable(String),
    #[error("subtasks nest at most {0} deep")]
    TooDeep(usize),
    #[error("at most {0} subtasks may be open at once")]
    TooManyOpen(usize),
    #[error("the monthly budget of {0} is spent")]
    BudgetSpent(String),
}

pub struct SubtaskRequest<'a> {
    pub parent: &'a Card,
    pub delegator: &'a CrewAgent,
    pub target: Option<&'a CrewAgent>,
    pub target_slug: &'a str,
    pub repositories: &'a [RepositoryRef],
    pub parents_of_parent: &'a [Delegator<'a>],
    pub parent_depth: usize,
    pub open_subtasks: usize,
}

pub fn vet_subtask(request: &SubtaskRequest<'_>) -> Result<(), SubtaskRefusal> {
    let SubtaskRequest {
        parent,
        delegator,
        target,
        target_slug,
        repositories,
        parents_of_parent,
        parent_depth,
        open_subtasks,
    } = request;
    if parent.attributes.assignee_agent_id != Some(delegator.id) {
        return Err(SubtaskRefusal::NotYourTask);
    }
    if matches!(parent.column, Column::Done | Column::Rejected) {
        return Err(SubtaskRefusal::TaskClosed);
    }
    if !delegator.can_delegate() || delegator.archived || delegator.paused {
        return Err(SubtaskRefusal::MayNotDelegate);
    }
    let Some(target) = target.filter(|agent| !agent.archived && !agent.paused) else {
        return Err(SubtaskRefusal::UnknownAgent((*target_slug).to_owned()));
    };
    if target.reports_to != Some(delegator.id) {
        return Err(SubtaskRefusal::NotInTeam((*target_slug).to_owned()));
    }
    let depth = parents_of_parent
        .iter()
        .map(|above| above.agent.delegation_depth())
        .fold(delegator.delegation_depth(), usize::min);
    if parent_depth + 1 > depth {
        return Err(SubtaskRefusal::TooDeep(depth));
    }
    if *open_subtasks >= delegator.delegation_parallel() {
        return Err(SubtaskRefusal::TooManyOpen(delegator.delegation_parallel()));
    }
    let own = Delegator {
        card: parent,
        agent: delegator,
    };
    for repository in *repositories {
        let held = may_work_on(delegator, repository, parent)
            || delegated(repository, parent, parents_of_parent);
        let listed = parent
            .attributes
            .repositories
            .as_slice()
            .iter()
            .filter_map(|name| name.parse::<RepositoryRef>().ok())
            .any(|named| {
                named.owner().eq_ignore_ascii_case(repository.owner())
                    && named.name().eq_ignore_ascii_case(repository.name())
            });
        if !(held && listed && own.agent.can_delegate()) {
            return Err(SubtaskRefusal::RepositoryNotHandable(
                repository.to_string(),
            ));
        }
    }
    Ok(())
}

pub fn parse_repositories(names: &[String]) -> Result<Vec<RepositoryRef>, CoreError> {
    names
        .iter()
        .map(|name| name.trim().to_owned().try_into())
        .collect()
}

#[cfg(test)]
mod tests {
    use matos_common::AgentId;
    use serde_json::json;

    use super::*;
    use crate::domain::{
        agent_task::delegated_access::tests::{card, lead, subtask},
        crew::AgentConfig,
    };

    fn helper(boss: &CrewAgent) -> CrewAgent {
        let mut helper = lead(&[], false);
        helper.id = AgentId::new();
        helper.reports_to = Some(boss.id);
        helper
    }

    fn task_of(boss: &CrewAgent, repositories: &[&str]) -> Card {
        let mut task = card(repositories, Column::InProgress);
        task.attributes.assignee_agent_id = Some(boss.id);
        task
    }

    fn repositories(names: &[&str]) -> Vec<RepositoryRef> {
        names.iter().map(|name| name.parse().unwrap()).collect()
    }

    fn vet(
        boss: &CrewAgent,
        task: &Card,
        helper: Option<&CrewAgent>,
        named: &[&str],
        parent_depth: usize,
        open: usize,
    ) -> Result<(), SubtaskRefusal> {
        let wanted = repositories(named);
        vet_subtask(&SubtaskRequest {
            parent: task,
            delegator: boss,
            target: helper,
            target_slug: "helper",
            repositories: &wanted,
            parents_of_parent: &[],
            parent_depth,
            open_subtasks: open,
        })
    }

    #[test]
    fn a_delegating_agent_gives_a_direct_report_the_repositories_it_names() {
        let boss = lead(&["acme/web", "acme/api"], true);
        let task = task_of(&boss, &["acme/web", "acme/api"]);
        let helper = helper(&boss);
        assert_eq!(
            vet(&boss, &task, Some(&helper), &["acme/web"], 0, 0),
            Ok(())
        );
        assert_eq!(vet(&boss, &task, Some(&helper), &[], 0, 0), Ok(()));
    }

    #[test]
    fn a_repository_off_the_task_or_not_held_is_not_handable() {
        let boss = lead(&["acme/web"], true);
        let mut task = subtask(&["acme/web", "acme/api"], Column::InProgress);
        task.attributes.assignee_agent_id = Some(boss.id);
        let helper = helper(&boss);
        for name in ["acme/other", "acme/api"] {
            assert_eq!(
                vet(&boss, &task, Some(&helper), &[name], 0, 0),
                Err(SubtaskRefusal::RepositoryNotHandable(name.into()))
            );
        }
    }

    #[test]
    fn a_repository_the_member_put_on_the_task_is_handable_without_a_grant() {
        let boss = lead(&[], true);
        let task = task_of(&boss, &["acme/web"]);
        let helper = helper(&boss);
        assert_eq!(
            vet(&boss, &task, Some(&helper), &["acme/web"], 0, 0),
            Ok(())
        );
    }

    #[test]
    fn only_the_agent_of_an_open_task_that_may_delegate_can() {
        let boss = lead(&[], true);
        let helper = helper(&boss);
        let stranger = task_of(&lead(&[], true), &[]);
        assert_eq!(
            vet(&boss, &stranger, Some(&helper), &[], 0, 0),
            Err(SubtaskRefusal::NotYourTask)
        );
        let mut closed = task_of(&boss, &[]);
        closed.column = Column::Done;
        assert_eq!(
            vet(&boss, &closed, Some(&helper), &[], 0, 0),
            Err(SubtaskRefusal::TaskClosed)
        );
        let mut silent = lead(&[], false);
        silent.id = boss.id;
        assert_eq!(
            vet(&silent, &task_of(&boss, &[]), Some(&helper), &[], 0, 0),
            Err(SubtaskRefusal::MayNotDelegate)
        );
    }

    #[test]
    fn the_helper_must_exist_and_report_to_the_delegating_agent() {
        let boss = lead(&[], true);
        let task = task_of(&boss, &[]);
        assert_eq!(
            vet(&boss, &task, None, &[], 0, 0),
            Err(SubtaskRefusal::UnknownAgent("helper".into()))
        );
        let mut elsewhere = helper(&boss);
        elsewhere.reports_to = Some(AgentId::new());
        assert_eq!(
            vet(&boss, &task, Some(&elsewhere), &[], 0, 0),
            Err(SubtaskRefusal::NotInTeam("helper".into()))
        );
        let mut paused = helper(&boss);
        paused.paused = true;
        assert_eq!(
            vet(&boss, &task, Some(&paused), &[], 0, 0),
            Err(SubtaskRefusal::UnknownAgent("helper".into()))
        );
    }

    #[test]
    fn depth_and_parallelism_follow_the_agent_settings_with_defaults() {
        let mut boss = lead(&[], true);
        let task = task_of(&boss, &[]);
        let helper = helper(&boss);
        assert_eq!(
            vet(&boss, &task, Some(&helper), &[], 2, 0),
            Err(SubtaskRefusal::TooDeep(2))
        );
        assert_eq!(
            vet(&boss, &task, Some(&helper), &[], 0, 3),
            Err(SubtaskRefusal::TooManyOpen(3))
        );
        boss.config =
            AgentConfig::try_from(json!({"canDeleg": true, "dDepth": "3", "dPar": "5"})).unwrap();
        assert_eq!(vet(&boss, &task, Some(&helper), &[], 2, 4), Ok(()));
        assert_eq!(
            vet(&boss, &task, Some(&helper), &[], 3, 0),
            Err(SubtaskRefusal::TooDeep(3))
        );
    }

    #[test]
    fn a_report_goes_no_deeper_than_the_agents_above_it_allow() {
        let mut root = lead(&[], true);
        root.config = AgentConfig::try_from(json!({"canDeleg": true, "dDepth": 1})).unwrap();
        let root_task = task_of(&root, &[]);
        let mut boss = helper(&root);
        boss.config = AgentConfig::try_from(json!({"canDeleg": true, "dDepth": 3})).unwrap();
        let task = task_of(&boss, &[]);
        let helper = helper(&boss);
        let above = [Delegator {
            card: &root_task,
            agent: &root,
        }];
        let request = |parents_of_parent| SubtaskRequest {
            parent: &task,
            delegator: &boss,
            target: Some(&helper),
            target_slug: "helper",
            repositories: &[],
            parents_of_parent,
            parent_depth: 1,
            open_subtasks: 0,
        };

        assert_eq!(vet_subtask(&request(&[])), Ok(()));
        assert_eq!(
            vet_subtask(&request(&above)),
            Err(SubtaskRefusal::TooDeep(1))
        );
    }
}
