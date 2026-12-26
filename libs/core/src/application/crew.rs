use chrono::Utc;
use matos_common::{AgentId, CoreError, OrganizationId};
use matos_macros::transactional;

use super::MatosUseCase;
use crate::{
    domain::{
        agent_identity::{AgentIdentity, ports::AgentIdentityRepository},
        agent_template::{AgentTemplate, list_templates},
        approval::SYSTEM_ACTOR,
        authorization::Subject,
        crew::{
            AgentRevision, CrewAgent, CrewError, CrewRefusal,
            bundle::{AgentBundle, BundleService},
            service::{CreateAgent, CrewService, UpdateAgent, ensure_generalist},
        },
    },
    infrastructure::{
        agent_identity::postgres::PgAgentIdentityRepository, crew::postgres::PgCrewRepository,
        postgres::SharedTx,
    },
};

impl MatosUseCase {
    /// The agents of the organization. The Généraliste is created on the
    /// first list of an organization that has none yet.
    #[transactional(crew_agent, authz)]
    pub async fn list_crew(
        &self,
        subject: Subject,
        archived: Option<bool>,
    ) -> Result<Vec<CrewAgent>, CoreError> {
        let organization_id = subject.organization_id;
        let mut agents = CrewService::new(crew_agent_repository, authz)
            .list(subject, archived)
            .await?;
        if archived != Some(true) && !agents.iter().any(|agent| agent.generalist) {
            let generalist = self.ensure_generalist_in(&tx, organization_id).await?;
            agents.push(generalist);
            agents.sort_by_key(|agent| (agent.name.to_lowercase(), agent.id.0));
        }
        Ok(agents)
    }

    /// The organization's Généraliste, created with its pending identity
    /// when it has none.
    #[transactional()]
    pub async fn ensure_generalist(
        &self,
        organization_id: OrganizationId,
    ) -> Result<CrewAgent, CoreError> {
        self.ensure_generalist_in(&tx, organization_id).await
    }

    pub(crate) async fn ensure_generalist_in(
        &self,
        tx: &SharedTx<'_>,
        organization_id: OrganizationId,
    ) -> Result<CrewAgent, CoreError> {
        let ensured = ensure_generalist(
            &mut PgCrewRepository::new(tx),
            organization_id,
            SYSTEM_ACTOR,
        )
        .await?;
        if ensured.created {
            let agent = &ensured.agent;
            PgAgentIdentityRepository::new(tx, self.secrets.as_deref())
                .upsert(&AgentIdentity::pending(
                    agent.organization_id,
                    agent.id,
                    agent.created_at,
                ))
                .await?;
        }
        Ok(ensured.agent)
    }

    #[transactional(authz)]
    pub async fn list_agent_templates(
        &self,
        subject: Subject,
    ) -> Result<Vec<AgentTemplate>, CoreError> {
        list_templates(authz, subject).await
    }

    #[transactional(crew_agent, authz)]
    pub async fn get_crew_agent(
        &self,
        subject: Subject,
        id: AgentId,
    ) -> Result<CrewAgent, CoreError> {
        CrewService::new(crew_agent_repository, authz)
            .get(subject, id)
            .await
    }

    #[transactional(crew_agent, authz)]
    pub async fn create_crew_agent(
        &self,
        subject: Subject,
        command: CreateAgent,
    ) -> Result<CrewAgent, CoreError> {
        let agent = CrewService::new(crew_agent_repository, authz)
            .create(subject, command)
            .await?;
        PgAgentIdentityRepository::new(&tx, self.secrets.as_deref())
            .upsert(&AgentIdentity::pending(
                agent.organization_id,
                agent.id,
                agent.created_at,
            ))
            .await?;
        Ok(agent)
    }

    #[transactional(crew_agent, skill, authz)]
    pub async fn export_crew_agent(
        &self,
        subject: Subject,
        id: AgentId,
    ) -> Result<AgentBundle, CoreError> {
        BundleService::new(crew_agent_repository, skill_repository, authz)
            .export(subject, id)
            .await
    }

    #[transactional(crew_agent, skill, authz)]
    pub async fn import_crew_agent(
        &self,
        subject: Subject,
        bundle: AgentBundle,
    ) -> Result<CrewAgent, CoreError> {
        let agent = BundleService::new(crew_agent_repository, skill_repository, authz)
            .import(subject, bundle)
            .await?;
        PgAgentIdentityRepository::new(&tx, self.secrets.as_deref())
            .upsert(&AgentIdentity::pending(
                agent.organization_id,
                agent.id,
                agent.created_at,
            ))
            .await?;
        Ok(agent)
    }

    /// Archiving the Généraliste is refused with `generalist_required`.
    pub async fn update_crew_agent(
        &self,
        subject: Subject,
        id: AgentId,
        command: UpdateAgent,
    ) -> Result<CrewAgent, CrewError> {
        Ok(self.store_crew_agent_update(subject, id, command).await??)
    }

    #[transactional(crew_agent, authz)]
    async fn store_crew_agent_update(
        &self,
        subject: Subject,
        id: AgentId,
        command: UpdateAgent,
    ) -> Result<Result<CrewAgent, CrewRefusal>, CoreError> {
        let archived = command.archived;
        let agent = match CrewService::new(crew_agent_repository, authz)
            .update(subject, id, command)
            .await
        {
            Ok(agent) => agent,
            Err(CrewError::Refused(refusal)) => return Ok(Err(refusal)),
            Err(CrewError::Core(error)) => return Err(error),
        };
        if archived.is_some() {
            follow_archive(&tx, self.secrets.as_deref(), &agent).await?;
        }
        Ok(Ok(agent))
    }

    #[transactional(crew_agent, authz)]
    pub async fn list_crew_agent_revisions(
        &self,
        subject: Subject,
        id: AgentId,
    ) -> Result<Vec<AgentRevision>, CoreError> {
        CrewService::new(crew_agent_repository, authz)
            .revisions(subject, id)
            .await
    }

    #[transactional(crew_agent, authz)]
    pub async fn restore_crew_agent_revision(
        &self,
        subject: Subject,
        id: AgentId,
        revision: i32,
    ) -> Result<CrewAgent, CoreError> {
        CrewService::new(crew_agent_repository, authz)
            .restore(subject, id, revision)
            .await
    }
}

/// Disables the agent's identity when it is archived and enables it back when
/// it returns, in the agent's own transaction. FerrisKey follows on the next
/// sweep of the worker.
async fn follow_archive(
    tx: &crate::infrastructure::postgres::SharedTx<'_>,
    secrets: Option<&crate::infrastructure::crypto::SecretCipher>,
    agent: &CrewAgent,
) -> Result<(), CoreError> {
    let mut identities = PgAgentIdentityRepository::new(tx, secrets);
    let now = Utc::now();
    let current = identities
        .find(agent.organization_id, agent.id)
        .await?
        .unwrap_or_else(|| AgentIdentity::pending(agent.organization_id, agent.id, now));
    let next = if agent.archived {
        current.clone().disabled(now)
    } else {
        current.clone().enabled(now)
    };
    if next == current {
        return Ok(());
    }
    identities.upsert(&next).await
}
