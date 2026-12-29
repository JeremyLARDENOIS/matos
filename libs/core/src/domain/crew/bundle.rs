use matos_common::{AgentId, CoreError};
use serde_json::{Map, Value};

use super::{
    AUTONOMY_KEY, AgentConfig, Autonomy, CrewAgent, DELEGATION_DEPTH_KEY, DELEGATION_PARALLEL_KEY,
    EFFORT_KEY, FALLBACK_EFFORT_KEY, FALLBACK_MODEL_KEY, Skills, WEB_ACCESS_KEY,
    ports::CrewRepository,
    service::{CreateAgent, new_agent, store_new},
};
use crate::domain::{
    authorization::{AccessRequest, Action, ResourceKind, Subject, ports::Authorizer, require},
    label::Name,
    skill::{
        Skill,
        ports::SkillRepository,
        service::{CreateSkill, new_skill},
    },
};

pub const BUNDLE_FORMAT: &str = "matos.agent";
pub const BUNDLE_VERSION: u32 = 1;

const IMPORTED: &str = "Import";
const PORTABLE_SETTINGS: [&str; 15] = [
    "title",
    "adapter",
    "engine",
    "turns",
    EFFORT_KEY,
    FALLBACK_MODEL_KEY,
    FALLBACK_EFFORT_KEY,
    WEB_ACCESS_KEY,
    AUTONOMY_KEY,
    "canDeleg",
    "dScope",
    DELEGATION_DEPTH_KEY,
    DELEGATION_PARALLEL_KEY,
    "dReview",
    "dFail",
];
#[derive(Debug, Clone, PartialEq)]
pub struct AgentBundle {
    pub slug: String,
    pub name: String,
    pub role: String,
    pub description: String,
    pub model: String,
    pub hue: i16,
    pub instructions: String,
    pub settings: Map<String, Value>,
    pub skills: Vec<BundledSkill>,
    pub connectors: Vec<String>,
    pub repositories: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundledSkill {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub content: String,
}

pub fn check_format(format: &str, version: u32) -> Result<(), CoreError> {
    if format != BUNDLE_FORMAT {
        return Err(CoreError::Invalid(format!(
            "this is not an agent file: its format is not {BUNDLE_FORMAT}"
        )));
    }
    if version != BUNDLE_VERSION {
        return Err(CoreError::Invalid(format!(
            "this version of Matos reads agent files of version {BUNDLE_VERSION}, not {version}"
        )));
    }
    Ok(())
}

pub struct BundleService<'a, C, S, A> {
    agents: C,
    skills: S,
    authorizer: &'a A,
}

impl<'a, C, S, A> BundleService<'a, C, S, A>
where
    C: CrewRepository,
    S: SkillRepository,
    A: Authorizer,
{
    pub fn new(agents: C, skills: S, authorizer: &'a A) -> Self {
        Self {
            agents,
            skills,
            authorizer,
        }
    }

    pub async fn export(mut self, subject: Subject, id: AgentId) -> Result<AgentBundle, CoreError> {
        let organization_id = subject.organization_id;
        self.require(
            subject.clone(),
            Action::AgentRead,
            ResourceKind::Agent,
            Some(id),
        )
        .await?;
        self.require(subject, Action::SkillRead, ResourceKind::Skill, None)
            .await?;
        let agent = self
            .agents
            .find(organization_id, id)
            .await?
            .ok_or(CoreError::NotFound)?;
        let mut skills = self
            .skills
            .active_by_slugs(organization_id, agent.skills.as_slice())
            .await?;
        skills.sort_by_key(|skill| {
            agent
                .skills
                .as_slice()
                .iter()
                .position(|slug| slug == skill.slug.as_str())
        });
        Ok(AgentBundle {
            settings: portable(agent.config.as_map().clone()),
            connectors: agent.connector_grants.as_slice().to_vec(),
            repositories: agent.repository_grants.to_strings(),
            slug: agent.slug.as_str().to_owned(),
            name: agent.name,
            role: agent.role,
            description: agent.description,
            model: agent.model,
            hue: agent.hue.get(),
            instructions: agent.instructions,
            skills: skills.into_iter().map(BundledSkill::from).collect(),
        })
    }
    pub async fn import(
        mut self,
        subject: Subject,
        bundle: AgentBundle,
    ) -> Result<CrewAgent, CoreError> {
        let organization_id = subject.organization_id;
        self.require(
            subject.clone(),
            Action::AgentManage,
            ResourceKind::Agent,
            None,
        )
        .await?;
        let mut agent = new_agent(
            organization_id,
            subject.id.clone(),
            CreateAgent {
                slug: bundle.slug,
                name: bundle.name,
                role: bundle.role,
                description: bundle.description,
                model: bundle.model,
                hue: bundle.hue,
                reports_to: None,
                instructions: bundle.instructions,
                connector_grants: Vec::new(),
                repository_grants: Vec::new(),
            },
        )?;
        agent.config = imported_config(bundle.settings)?;
        agent.paused = true;
        let taken = self.agents.list(organization_id, None).await?;
        agent.slug = first_free(agent.slug.candidates(), |slug| {
            taken.iter().any(|other| other.slug == *slug)
        })?;
        agent.name = first_free(name_candidates(&agent.name), |name| {
            let name = name.to_lowercase();
            taken.iter().any(|other| other.name.to_lowercase() == name)
        })?;
        agent.skills = self.import_skills(subject, bundle.skills).await?;
        store_new(&mut self.agents, &agent, IMPORTED).await?;
        Ok(agent)
    }

    async fn import_skills(
        &mut self,
        subject: Subject,
        bundled: Vec<BundledSkill>,
    ) -> Result<Skills, CoreError> {
        if bundled.is_empty() {
            return Ok(Skills::default());
        }
        let organization_id = subject.organization_id;
        let mut catalog: Vec<Skill> = self
            .skills
            .list(organization_id, None)
            .await?
            .into_iter()
            .map(|entry| entry.skill)
            .collect();
        let mut slugs = Vec::with_capacity(bundled.len());
        let mut created = Vec::new();
        for skill in bundled {
            let mut skill = new_skill(organization_id, subject.id.clone(), skill.into())?;
            skill.slug = first_free(skill.slug.candidates(), |slug| {
                catalog
                    .iter()
                    .any(|known| known.slug == *slug && !same_skill(known, &skill))
            })?;
            slugs.push(skill.slug.as_str().to_owned());
            if catalog.iter().all(|known| known.slug != skill.slug) {
                catalog.push(skill.clone());
                created.push(skill);
            }
        }
        let slugs = Skills::try_from(slugs)?;
        if !created.is_empty() {
            self.require(
                subject,
                Action::SkillManage { owned: true },
                ResourceKind::Skill,
                None,
            )
            .await?;
        }
        for skill in &created {
            self.skills.insert(skill).await?;
        }
        Ok(slugs)
    }

    async fn require(
        &self,
        subject: Subject,
        action: Action,
        resource: ResourceKind,
        id: Option<AgentId>,
    ) -> Result<(), CoreError> {
        require(
            self.authorizer,
            AccessRequest::new(subject, action, resource, id.map(|id| id.0)),
        )
        .await
    }
}

impl From<Skill> for BundledSkill {
    fn from(skill: Skill) -> Self {
        Self {
            slug: skill.slug.as_str().to_owned(),
            name: skill.name,
            description: skill.description,
            content: skill.content,
        }
    }
}

impl From<BundledSkill> for CreateSkill {
    fn from(skill: BundledSkill) -> Self {
        Self {
            slug: skill.slug,
            name: skill.name,
            description: skill.description,
            content: skill.content,
            source: String::new(),
        }
    }
}

fn same_skill(known: &Skill, imported: &Skill) -> bool {
    !known.archived && known.content == imported.content
}

fn portable(mut settings: Map<String, Value>) -> Map<String, Value> {
    settings.retain(|key, _| PORTABLE_SETTINGS.contains(&key.as_str()));
    settings
}

fn imported_config(settings: Map<String, Value>) -> Result<AgentConfig, CoreError> {
    let mut settings = portable(settings);
    let autonomy = settings
        .entry(AUTONOMY_KEY)
        .or_insert_with(|| Autonomy::Auto.as_str().into());
    if autonomy == Autonomy::Auto.as_str() {
        *autonomy = Autonomy::Ask.as_str().into();
    }
    AgentConfig::try_from(Value::Object(settings))
}

fn name_candidates(name: &str) -> impl Iterator<Item = String> + '_ {
    std::iter::once(name.to_owned()).chain((2_usize..).map(move |n| {
        let suffix = format!(" ({n})");
        let base: String = name.chars().take(Name::MAX_CHARS - suffix.len()).collect();
        format!("{}{suffix}", base.trim_end())
    }))
}

fn first_free<T>(
    mut candidates: impl Iterator<Item = T>,
    taken: impl Fn(&T) -> bool,
) -> Result<T, CoreError> {
    candidates
        .find(|candidate| !taken(candidate))
        .ok_or_else(|| CoreError::Internal("no free name for the imported agent".into()))
}

#[cfg(test)]
mod tests {
    use matos_common::OrganizationId;
    use serde_json::json;

    use super::*;
    use crate::domain::{
        authorization::{Decision, ports::MockAuthorizer},
        crew::{Slug, ports::MockCrewRepository, tests::agent},
        skill::{CatalogSkill, ports::MockSkillRepository, tests::skill},
    };

    fn human(organization_id: OrganizationId) -> Subject {
        Subject {
            id: "user-1".into(),
            organization_id,
            actor: None,
            is_admin: false,
        }
    }

    fn authorizer(refused: Option<&'static str>) -> MockAuthorizer {
        let mut authorizer = MockAuthorizer::new();
        authorizer.expect_evaluate().returning(move |request| {
            let decision = if Some(request.action.as_str()) == refused {
                Decision::Deny {
                    reason: "no".into(),
                }
            } else {
                Decision::Allow
            };
            Box::pin(async move { Ok(decision) })
        });
        authorizer
    }

    fn settings(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    fn bundle(skills: Vec<BundledSkill>) -> AgentBundle {
        AgentBundle {
            slug: "leads".into(),
            name: "Leads".into(),
            role: "Qualifie".into(),
            description: "Trie".into(),
            model: "claude-haiku-5-5".into(),
            hue: 210,
            instructions: "Tu tries.".into(),
            settings: settings(json!({"webAccess": true, "effort": "low"})),
            skills,
            connectors: vec!["odoo".into()],
            repositories: vec!["acme/web".into()],
        }
    }

    fn bundled(slug: &str, content: &str) -> BundledSkill {
        BundledSkill {
            slug: slug.into(),
            name: slug.into(),
            description: String::new(),
            content: content.into(),
        }
    }

    fn crew(taken: Vec<CrewAgent>) -> MockCrewRepository {
        let mut agents = MockCrewRepository::new();
        agents.expect_list().returning(move |_, _| {
            let taken = taken.clone();
            Box::pin(async move { Ok(taken) })
        });
        agents
    }

    fn storing(taken: Vec<CrewAgent>) -> MockCrewRepository {
        let mut agents = crew(taken);
        agents
            .expect_insert()
            .times(1)
            .returning(|_| Box::pin(async { Ok(()) }));
        agents
            .expect_insert_revision()
            .withf(|revision| revision.revision == 1 && revision.changed == IMPORTED)
            .times(1)
            .returning(|_| Box::pin(async { Ok(()) }));
        agents
    }

    fn catalog(known: Vec<Skill>, created: usize) -> MockSkillRepository {
        let mut skills = MockSkillRepository::new();
        skills.expect_list().returning(move |_, _| {
            let known = known
                .iter()
                .cloned()
                .map(|skill| CatalogSkill { skill, used_by: 0 })
                .collect();
            Box::pin(async move { Ok(known) })
        });
        skills
            .expect_insert()
            .times(created)
            .returning(|_| Box::pin(async { Ok(()) }));
        skills
    }

    #[tokio::test]
    async fn an_export_carries_the_skills_and_no_key_identity_or_right() {
        let organization_id = OrganizationId::new();
        let mut exported = agent(organization_id, "leads");
        exported.skills =
            Skills::try_from(vec!["second".to_owned(), "gone".into(), "first".into()]).unwrap();
        exported.config = AgentConfig::try_from(json!({
            "providerKey": "01a2b3a4-4e2b-73e8-af40-5df419228c4a",
            "fallbackProviderKey": "01a2b3a4-4e2b-73e8-af40-5df419228c4a",
            "fallbackModel": "claude-sonnet-5-5",
            "gh": "person",
            "pCreate": true,
            "chrome": true,
            "webAccess": true,
            "futureSecret": "s3cret",
        }))
        .unwrap();
        let id = exported.id;
        let mut agents = MockCrewRepository::new();
        agents.expect_find().returning(move |_, _| {
            let exported = exported.clone();
            Box::pin(async move { Ok(Some(exported)) })
        });
        let mut skills = MockSkillRepository::new();
        skills
            .expect_active_by_slugs()
            .returning(|organization, _| {
                Box::pin(async move {
                    Ok(vec![
                        skill(organization, "first", "Un."),
                        skill(organization, "second", "Deux."),
                    ])
                })
            });

        let bundle = BundleService::new(agents, skills, &authorizer(None))
            .export(human(organization_id), id)
            .await
            .unwrap();

        assert_eq!(
            bundle.settings,
            settings(json!({"fallbackModel": "claude-sonnet-5-5", "webAccess": true}))
        );
        assert_eq!(
            bundle.skills,
            [bundled("second", "Deux."), bundled("first", "Un.")]
        );
    }

    #[tokio::test]
    async fn an_imported_agent_is_paused_without_grant_and_asks_before_writing() {
        let organization_id = OrganizationId::new();
        let mut file = bundle(vec![]);
        file.settings.insert("autonomy".into(), "auto".into());
        file.settings.insert(
            "providerKey".into(),
            "01a2b3a4-4e2b-73e8-af40-5df419228c4a".into(),
        );
        file.settings.insert("pCreate".into(), true.into());

        let imported = BundleService::new(
            storing(vec![]),
            MockSkillRepository::new(),
            &authorizer(None),
        )
        .import(human(organization_id), file)
        .await
        .unwrap();

        assert!(imported.paused);
        assert!(imported.connector_grants.as_slice().is_empty());
        assert!(imported.repository_grants.as_slice().is_empty());
        assert_eq!(imported.reports_to, None);
        assert!(!imported.generalist);
        assert_eq!(
            imported.config.to_value(),
            json!({"webAccess": true, "effort": "low", "autonomy": "ask"})
        );
        assert_eq!(imported.created_by, "user-1");
    }

    #[test]
    fn an_import_never_raises_the_autonomy() {
        for (given, expected) in [
            (json!({}), "ask"),
            (json!({"autonomy": "auto"}), "ask"),
            (json!({"autonomy": "ask"}), "ask"),
            (json!({"autonomy": "read_only"}), "read_only"),
        ] {
            let config = imported_config(settings(given)).unwrap();
            assert_eq!(config.as_map()["autonomy"], expected);
        }
        assert!(imported_config(settings(json!({"autonomy": "root"}))).is_err());
    }

    #[tokio::test]
    async fn a_taken_name_and_slug_make_a_copy() {
        let organization_id = OrganizationId::new();
        let mut first = agent(organization_id, "leads");
        first.name = "LEADS".into();
        let mut second = agent(organization_id, "leads-2");
        second.archived = true;

        let imported = BundleService::new(
            storing(vec![first, second]),
            MockSkillRepository::new(),
            &authorizer(None),
        )
        .import(human(organization_id), bundle(vec![]))
        .await
        .unwrap();

        assert_eq!(imported.slug.as_str(), "leads-3");
        assert_eq!(imported.name, "Leads (2)");
    }

    #[tokio::test]
    async fn a_known_skill_is_reused_and_a_different_one_is_added_beside_it() {
        let organization_id = OrganizationId::new();
        let mut archived = skill(organization_id, "archived", "Pareil.");
        archived.archived = true;
        let known = vec![
            skill(organization_id, "same", "Pareil."),
            skill(organization_id, "other", "Local."),
            archived,
        ];

        let imported = BundleService::new(storing(vec![]), catalog(known, 3), &authorizer(None))
            .import(
                human(organization_id),
                bundle(vec![
                    bundled("same", "Pareil."),
                    bundled("other", "Importé."),
                    bundled("archived", "Pareil."),
                    bundled("new", "Neuf."),
                ]),
            )
            .await
            .unwrap();

        assert_eq!(
            imported.skills.as_slice(),
            ["same", "other-2", "archived-2", "new"]
        );
    }

    #[tokio::test]
    async fn importing_twice_reuses_the_skill_added_the_first_time() {
        let organization_id = OrganizationId::new();
        let known = vec![
            skill(organization_id, "other", "Local."),
            skill(organization_id, "other-2", "Importé."),
        ];

        let imported = BundleService::new(storing(vec![]), catalog(known, 0), &authorizer(None))
            .import(
                human(organization_id),
                bundle(vec![bundled("other", "Importé.")]),
            )
            .await
            .unwrap();

        assert_eq!(imported.skills.as_slice(), ["other-2"]);
    }

    #[tokio::test]
    async fn an_import_needs_the_right_over_agents_and_over_the_skills_it_adds() {
        let organization_id = OrganizationId::new();
        let refused = BundleService::new(
            MockCrewRepository::new(),
            MockSkillRepository::new(),
            &authorizer(Some("agent.manage")),
        )
        .import(human(organization_id), bundle(vec![]))
        .await;
        assert!(matches!(refused, Err(CoreError::Forbidden { .. })));

        let refused = BundleService::new(
            crew(vec![]),
            catalog(vec![], 0),
            &authorizer(Some("skill.manage")),
        )
        .import(
            human(organization_id),
            bundle(vec![bundled("new", "Neuf.")]),
        )
        .await;
        assert!(matches!(refused, Err(CoreError::Forbidden { .. })));
    }

    #[test]
    fn another_format_or_version_is_refused() {
        assert!(check_format(BUNDLE_FORMAT, BUNDLE_VERSION).is_ok());
        assert!(check_format("n8n", BUNDLE_VERSION).is_err());
        assert!(check_format(BUNDLE_FORMAT, 2).is_err());
    }

    #[test]
    fn copies_stay_within_the_limits() {
        let slug = Slug::try_from(format!("{}-b", "a".repeat(58))).unwrap();
        let copy = slug.candidates().nth(1).unwrap();
        assert_eq!(copy.as_str(), format!("{}-2", "a".repeat(58)));
        assert!(Slug::try_from(copy.as_str().to_owned()).is_ok());

        let name = "é".repeat(Name::MAX_CHARS);
        let copy = name_candidates(&name).nth(1).unwrap();
        assert_eq!(copy.chars().count(), Name::MAX_CHARS);
        assert!(copy.ends_with(" (2)"));
    }
}
