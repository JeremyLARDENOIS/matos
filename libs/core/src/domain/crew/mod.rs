pub mod ports;
pub mod service;

use chrono::{DateTime, Utc};
use matos_common::{AgentId, CoreError, OrganizationId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::domain::{execution::RepositoryRef, label::clean_label};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrewAgent {
    pub id: AgentId,
    pub organization_id: OrganizationId,
    pub slug: Slug,
    pub name: String,
    pub role: String,
    pub description: String,
    pub model: String,
    pub status: AgentStatus,
    pub hue: Hue,
    pub reports_to: Option<AgentId>,
    pub archived: bool,
    pub instructions: String,
    pub connector_grants: ConnectorGrants,
    /// The GitHub repositories the agent may work on through the executor.
    pub repository_grants: RepositoryGrants,
    pub config: AgentConfig,
    pub skills: Skills,
    pub paused: bool,
    /// Incremented by every change; the latest entry of the agent's history.
    pub revision: i32,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl CrewAgent {
    pub const DEFAULT_DELEGATION_DEPTH: usize = 2;
    pub const DEFAULT_DELEGATION_PARALLEL: usize = 3;

    pub fn can_delegate(&self) -> bool {
        self.config
            .as_map()
            .get("canDeleg")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn delegation_depth(&self) -> usize {
        self.config_count("dDepth")
            .unwrap_or(Self::DEFAULT_DELEGATION_DEPTH)
    }

    pub fn delegation_parallel(&self) -> usize {
        self.config_count("dPar")
            .unwrap_or(Self::DEFAULT_DELEGATION_PARALLEL)
    }

    fn config_count(&self, key: &str) -> Option<usize> {
        match self.config.as_map().get(key)? {
            Value::String(text) => text.trim().parse().ok(),
            Value::Number(number) => number.as_u64().and_then(|n| usize::try_from(n).ok()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    Idle,
    Running,
}

impl AgentStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
        }
    }
}

impl TryFrom<&str> for AgentStatus {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "idle" => Ok(Self::Idle),
            "running" => Ok(Self::Running),
            other => Err(CoreError::Invalid(format!("unknown agent status {other}"))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slug(String);

impl Slug {
    pub const MAX_CHARS: usize = 60;

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Slug {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let slug = value.trim();
        let kebab = !slug.is_empty()
            && slug.split('-').all(|part| {
                !part.is_empty()
                    && part
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            });
        if !kebab || slug.len() > Self::MAX_CHARS {
            return Err(CoreError::Invalid(format!(
                "the slug must be kebab-case (a-z, 0-9 and dashes) of at most {} characters",
                Self::MAX_CHARS
            )));
        }
        Ok(Self(slug.to_owned()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hue(i16);

impl Hue {
    pub const MAX: i16 = 360;

    pub fn get(self) -> i16 {
        self.0
    }
}

impl TryFrom<i16> for Hue {
    type Error = CoreError;

    fn try_from(value: i16) -> Result<Self, Self::Error> {
        if (0..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(CoreError::Invalid(format!(
                "the hue is between 0 and {}",
                Self::MAX
            )))
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectorGrants(Vec<String>);

impl ConnectorGrants {
    pub const MAX_COUNT: usize = 50;
    pub const MAX_CHARS: usize = 60;

    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}

impl TryFrom<Vec<String>> for ConnectorGrants {
    type Error = CoreError;

    fn try_from(values: Vec<String>) -> Result<Self, Self::Error> {
        let mut grants = Vec::with_capacity(values.len());
        for value in &values {
            let grant = clean_label(value, Self::MAX_CHARS, "a connector name")?;
            if !grants.contains(&grant) {
                grants.push(grant);
            }
        }
        if grants.len() > Self::MAX_COUNT {
            return Err(CoreError::Invalid(format!(
                "there are more than {} connector grants",
                Self::MAX_COUNT
            )));
        }
        Ok(Self(grants))
    }
}

/// GitHub repositories, `owner/name`, an agent may run the executor on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepositoryGrants(Vec<RepositoryRef>);

impl RepositoryGrants {
    pub const MAX_COUNT: usize = 50;

    pub fn as_slice(&self) -> &[RepositoryRef] {
        &self.0
    }

    pub fn to_strings(&self) -> Vec<String> {
        self.0.iter().map(ToString::to_string).collect()
    }

    /// GitHub names are case-insensitive.
    pub fn allows(&self, repository: &RepositoryRef) -> bool {
        self.0
            .iter()
            .any(|granted| same_repository(granted, repository))
    }
}

fn same_repository(left: &RepositoryRef, right: &RepositoryRef) -> bool {
    left.owner().eq_ignore_ascii_case(right.owner())
        && left.name().eq_ignore_ascii_case(right.name())
}

impl TryFrom<Vec<String>> for RepositoryGrants {
    type Error = CoreError;

    fn try_from(values: Vec<String>) -> Result<Self, Self::Error> {
        let mut grants: Vec<RepositoryRef> = Vec::with_capacity(values.len());
        for value in &values {
            let repository: RepositoryRef = value.trim().parse()?;
            if !grants
                .iter()
                .any(|granted| same_repository(granted, &repository))
            {
                grants.push(repository);
            }
        }
        if grants.len() > Self::MAX_COUNT {
            return Err(CoreError::Invalid(format!(
                "there are more than {} repository grants",
                Self::MAX_COUNT
            )));
        }
        Ok(Self(grants))
    }
}

/// The free-form settings of an agent, edited by the console: a JSON object.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentConfig(Map<String, Value>);

impl AgentConfig {
    pub const MAX_BYTES: usize = 64 * 1024;

    pub fn as_map(&self) -> &Map<String, Value> {
        &self.0
    }

    pub fn to_value(&self) -> Value {
        Value::Object(self.0.clone())
    }
}

impl TryFrom<Value> for AgentConfig {
    type Error = CoreError;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        let Value::Object(map) = value else {
            return Err(CoreError::Invalid(
                "the config must be a JSON object".into(),
            ));
        };
        let size = serde_json::to_vec(&map)
            .map_err(|error| CoreError::Invalid(format!("the config is not valid JSON: {error}")))?
            .len();
        if size > Self::MAX_BYTES {
            return Err(CoreError::Invalid(format!(
                "the config exceeds {} bytes",
                Self::MAX_BYTES
            )));
        }
        Ok(Self(map))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Skills(Vec<String>);

impl Skills {
    pub const MAX_COUNT: usize = 200;
    pub const MAX_CHARS: usize = 120;

    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}

impl TryFrom<Vec<String>> for Skills {
    type Error = CoreError;

    fn try_from(values: Vec<String>) -> Result<Self, Self::Error> {
        let mut skills = Vec::with_capacity(values.len());
        for value in &values {
            let skill = clean_label(value, Self::MAX_CHARS, "a skill name")?;
            if !skills.contains(&skill) {
                skills.push(skill);
            }
        }
        if skills.len() > Self::MAX_COUNT {
            return Err(CoreError::Invalid(format!(
                "there are more than {} skills",
                Self::MAX_COUNT
            )));
        }
        Ok(Self(skills))
    }
}

/// The editable state of an agent as one entry of its history recorded it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSnapshot {
    pub name: String,
    pub role: String,
    pub description: String,
    pub model: String,
    pub instructions: String,
    pub reports_to: Option<AgentId>,
    pub connector_grants: Vec<String>,
    /// Absent from the revisions recorded before repositories could be granted.
    #[serde(default)]
    pub repository_grants: Vec<String>,
    pub config: Value,
    pub skills: Vec<String>,
    pub paused: bool,
}

impl From<&CrewAgent> for AgentSnapshot {
    fn from(agent: &CrewAgent) -> Self {
        Self {
            name: agent.name.clone(),
            role: agent.role.clone(),
            description: agent.description.clone(),
            model: agent.model.clone(),
            instructions: agent.instructions.clone(),
            reports_to: agent.reports_to,
            connector_grants: agent.connector_grants.as_slice().to_vec(),
            repository_grants: agent.repository_grants.to_strings(),
            config: agent.config.to_value(),
            skills: agent.skills.as_slice().to_vec(),
            paused: agent.paused,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRevision {
    pub id: uuid::Uuid,
    pub agent_id: AgentId,
    pub organization_id: OrganizationId,
    pub revision: i32,
    pub snapshot: AgentSnapshot,
    pub changed: String,
    pub author: String,
    pub created_at: DateTime<Utc>,
}

pub const CHANGED_MAX_CHARS: usize = 2_000;
pub const ROLE_MAX_CHARS: usize = 120;
pub const MODEL_MAX_CHARS: usize = 200;
pub const DESCRIPTION_MAX_CHARS: usize = 5_000;
pub const INSTRUCTIONS_MAX_CHARS: usize = 20_000;

/// Whether making `parent` the manager of `agent` would close a loop.
pub fn closes_a_loop(agents: &[CrewAgent], agent: AgentId, parent: AgentId) -> bool {
    let mut current = Some(parent);
    for _ in 0..=agents.len() {
        match current {
            Some(id) if id == agent => return true,
            Some(id) => {
                current = agents
                    .iter()
                    .find(|candidate| candidate.id == id)
                    .and_then(|candidate| candidate.reports_to);
            }
            None => return false,
        }
    }
    true
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn agent(organization_id: OrganizationId, slug: &str) -> CrewAgent {
        let now = Utc::now();
        CrewAgent {
            id: AgentId::new(),
            organization_id,
            slug: Slug::try_from(slug.to_owned()).unwrap(),
            name: slug.to_owned(),
            role: String::new(),
            description: String::new(),
            model: String::new(),
            status: AgentStatus::Idle,
            hue: Hue::try_from(0).unwrap(),
            reports_to: None,
            archived: false,
            instructions: String::new(),
            connector_grants: ConnectorGrants::default(),
            repository_grants: RepositoryGrants::default(),
            config: AgentConfig::default(),
            skills: Skills::default(),
            paused: false,
            revision: 1,
            created_by: "user-1".into(),
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn slugs_are_kebab_case() {
        for good in ["dev", "tech-lead", "agent-2"] {
            assert!(Slug::try_from(good.to_owned()).is_ok(), "{good}");
        }
        for bad in ["", "Dev", "a--b", "-a", "a-", "a b", "é", &"a".repeat(61)] {
            assert!(Slug::try_from(bad.to_owned()).is_err(), "{bad}");
        }
    }

    #[test]
    fn hues_stay_on_the_wheel() {
        assert!(Hue::try_from(0).is_ok());
        assert!(Hue::try_from(360).is_ok());
        assert!(Hue::try_from(361).is_err());
        assert!(Hue::try_from(-1).is_err());
    }

    #[test]
    fn grants_are_cleaned_and_deduplicated() {
        let grants =
            ConnectorGrants::try_from(vec![" github ".into(), "github".into(), "odoo".into()])
                .unwrap();
        assert_eq!(grants.as_slice(), ["github", "odoo"]);
        assert!(ConnectorGrants::try_from(vec!["a,b".into()]).is_err());
    }

    #[test]
    fn repository_grants_are_owner_slash_name_deduplicated_and_bounded() {
        let grants = RepositoryGrants::try_from(vec![
            " acme/web ".into(),
            "Acme/Web".into(),
            "acme/api".into(),
        ])
        .unwrap();
        assert_eq!(grants.to_strings(), ["acme/web", "acme/api"]);
        assert!(grants.allows(&"ACME/web".parse().unwrap()));
        assert!(!grants.allows(&"acme/docs".parse().unwrap()));
        for refused in ["acme", "acme/web/x", "", "acme/..", "a b/c"] {
            assert!(
                RepositoryGrants::try_from(vec![refused.to_owned()]).is_err(),
                "{refused}"
            );
        }
        let too_many: Vec<String> = (0..=RepositoryGrants::MAX_COUNT)
            .map(|i| format!("acme/r{i}"))
            .collect();
        assert!(RepositoryGrants::try_from(too_many).is_err());
    }

    #[test]
    fn a_snapshot_recorded_before_repository_grants_still_reads() {
        let agent = agent(OrganizationId::new(), "dev");
        let mut value = serde_json::to_value(AgentSnapshot::from(&agent)).unwrap();
        value.as_object_mut().unwrap().remove("repository_grants");
        let back: AgentSnapshot = serde_json::from_value(value).unwrap();
        assert!(back.repository_grants.is_empty());
    }

    #[test]
    fn the_config_is_a_bounded_object() {
        let config =
            AgentConfig::try_from(serde_json::json!({"effort": "Auto", "turns": ""})).unwrap();
        assert_eq!(config.as_map()["effort"], "Auto");
        for not_an_object in [
            Value::Null,
            serde_json::json!([1, 2]),
            serde_json::json!("x"),
            serde_json::json!(3),
        ] {
            assert!(
                AgentConfig::try_from(not_an_object.clone()).is_err(),
                "{not_an_object}"
            );
        }
        let huge = serde_json::json!({"blob": "a".repeat(AgentConfig::MAX_BYTES)});
        assert!(AgentConfig::try_from(huge).is_err());
    }

    #[test]
    fn skills_are_cleaned_deduplicated_and_bounded() {
        let skills =
            Skills::try_from(vec![" review ".into(), "review".into(), "deploy".into()]).unwrap();
        assert_eq!(skills.as_slice(), ["review", "deploy"]);
        assert!(Skills::try_from(vec![" ".into()]).is_err());
        let too_many: Vec<String> = (0..=Skills::MAX_COUNT).map(|i| format!("s{i}")).collect();
        assert!(Skills::try_from(too_many).is_err());
    }

    #[test]
    fn a_snapshot_round_trips_through_json() {
        let agent = agent(OrganizationId::new(), "dev");
        let snapshot = AgentSnapshot::from(&agent);
        let back: AgentSnapshot =
            serde_json::from_value(serde_json::to_value(&snapshot).unwrap()).unwrap();
        assert_eq!(back, snapshot);
    }

    #[test]
    fn a_loop_in_the_reporting_line_is_detected() {
        let organization_id = OrganizationId::new();
        let mut boss = agent(organization_id, "boss");
        let mut lead = agent(organization_id, "lead");
        let dev = agent(organization_id, "dev");
        lead.reports_to = Some(boss.id);
        let mut dev = dev;
        dev.reports_to = Some(lead.id);
        let all = [boss.clone(), lead.clone(), dev.clone()];
        assert!(closes_a_loop(&all, boss.id, dev.id));
        assert!(closes_a_loop(&all, boss.id, boss.id));
        assert!(!closes_a_loop(&all, dev.id, boss.id));
        boss.reports_to = Some(dev.id);
        let corrupt = [boss.clone(), lead, dev];
        assert!(closes_a_loop(&corrupt, AgentId::new(), boss.id));
    }
}
