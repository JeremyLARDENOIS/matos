pub mod bundle;
pub mod ports;
pub mod service;

use chrono::{DateTime, Utc};
use matos_common::{AgentId, CoreError, OrganizationId, ProviderKeyId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::domain::{
    execution::RepositoryRef,
    label::clean_label,
    provider::{ModelRef, effort::Effort, is_model_id, model_ref_of},
};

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
    pub generalist: bool,
    /// Incremented by every change; the latest entry of the agent's history.
    pub revision: i32,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A model and the one provider it runs on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelChoice {
    pub key: ProviderKeyId,
    pub model: String,
    pub effort: Option<Effort>,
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

    pub fn can_read_web(&self) -> bool {
        self.config
            .as_map()
            .get(WEB_ACCESS_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn delegation_depth(&self) -> usize {
        self.config_count(DELEGATION_DEPTH_KEY)
            .unwrap_or(Self::DEFAULT_DELEGATION_DEPTH)
            .clamp(1, MAX_DELEGATION_DEPTH)
    }

    pub fn delegation_parallel(&self) -> usize {
        self.config_count(DELEGATION_PARALLEL_KEY)
            .unwrap_or(Self::DEFAULT_DELEGATION_PARALLEL)
            .clamp(1, MAX_DELEGATION_PARALLEL)
    }

    pub fn autonomy(&self) -> Autonomy {
        match self.config.as_map().get(AUTONOMY_KEY) {
            None => Autonomy::default(),
            Some(value) => value
                .as_str()
                .and_then(|text| Autonomy::try_from(text).ok())
                .unwrap_or(Autonomy::ReadOnly),
        }
    }

    /// The provider and model chosen for the agent, then its fallback. Empty
    /// for an agent no provider was chosen for.
    pub fn model_choices(&self) -> Vec<ModelChoice> {
        let Some(key) = self.config.provider_key(PROVIDER_KEY_KEY) else {
            return Vec::new();
        };
        let fallback = self
            .config
            .provider_key(FALLBACK_PROVIDER_KEY_KEY)
            .zip(self.config.text(FALLBACK_MODEL_KEY))
            .map(|(key, model)| ModelChoice {
                key,
                model: model.to_owned(),
                effort: self.config.effort(FALLBACK_EFFORT_KEY),
            });
        std::iter::once(ModelChoice {
            key,
            model: self.model.clone(),
            effort: self.config.effort(EFFORT_KEY),
        })
        .chain(fallback)
        .collect()
    }

    pub fn effort_on(&self, model: &ModelRef) -> Option<Effort> {
        let own =
            model_ref_of(&self.model, model.provider).is_none_or(|own| own.is_same_model(model));
        let effort = if own {
            self.config.effort(EFFORT_KEY)
        } else if self.config.text(FALLBACK_MODEL_KEY) == Some(model.model.as_str()) {
            self.config.effort(FALLBACK_EFFORT_KEY)
        } else {
            None
        };
        effort.filter(|effort| effort.accepted_by(model))
    }

    fn config_count(&self, key: &str) -> Option<usize> {
        self.config.as_map().get(key).and_then(count_of)
    }

    pub fn generalist(
        organization_id: OrganizationId,
        slug: Slug,
        created_by: String,
        now: DateTime<Utc>,
    ) -> Self {
        Self {
            id: AgentId::new(),
            organization_id,
            slug,
            name: GENERALIST_NAME.to_owned(),
            role: GENERALIST_NAME.to_owned(),
            description: GENERALIST_DESCRIPTION.to_owned(),
            model: String::new(),
            status: AgentStatus::Idle,
            hue: Hue(GENERALIST_HUE),
            reports_to: None,
            archived: false,
            instructions: GENERALIST_INSTRUCTIONS.to_owned(),
            connector_grants: ConnectorGrants::default(),
            repository_grants: RepositoryGrants::default(),
            config: AgentConfig::default(),
            skills: Skills::default(),
            paused: false,
            generalist: true,
            revision: 1,
            created_by,
            created_at: now,
            updated_at: now,
        }
    }
}

pub const GENERALIST_SLUG: &str = "generaliste";
pub const GENERALIST_NAME: &str = "Généraliste";
const GENERALIST_HUE: i16 = 30;
const GENERALIST_DESCRIPTION: &str =
    "Reçoit les tâches lancées sans agent spécialisé, avec le modèle choisi pour le run.";
const GENERALIST_INSTRUCTIONS: &str =
    "Tu traites la tâche telle qu'elle est décrite. Pose une question si elle est ambiguë.";

/// The slug the Généraliste takes: `generaliste`, or the first free
/// `generaliste-<n>` when an agent of the organization already holds it.
pub fn free_generalist_slug(taken: &[CrewAgent]) -> Result<Slug, CoreError> {
    Slug(GENERALIST_SLUG.to_owned())
        .candidates()
        .find(|candidate| taken.iter().all(|agent| agent.slug != *candidate))
        .ok_or_else(|| CoreError::Internal("no free slug for the Généraliste".into()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CrewRefusal {
    #[error("the Généraliste cannot be archived: every organization keeps one")]
    GeneralistRequired,
}

impl CrewRefusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::GeneralistRequired => "generalist_required",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CrewError {
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error(transparent)]
    Refused(#[from] CrewRefusal),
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

    pub fn candidates(&self) -> impl Iterator<Item = Self> + '_ {
        std::iter::once(self.clone()).chain((2_usize..).map(|n| {
            let suffix = format!("-{n}");
            let room = Self::MAX_CHARS - suffix.len();
            let base = self.0.get(..room).unwrap_or(&self.0);
            Self(format!("{}{suffix}", base.trim_end_matches('-')))
        }))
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

/// How far an admin lets an agent act on its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Autonomy {
    /// No write, even approved.
    ReadOnly,
    /// Every write goes through an approval or a pre-approval.
    Ask,
    /// A run may receive `allow_writes`.
    #[default]
    Auto,
}

impl Autonomy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read_only",
            Self::Ask => "ask",
            Self::Auto => "auto",
        }
    }

    pub fn permits_approved_writes(self) -> bool {
        self != Self::ReadOnly
    }
}

impl TryFrom<&str> for Autonomy {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "read_only" => Ok(Self::ReadOnly),
            "ask" => Ok(Self::Ask),
            "auto" => Ok(Self::Auto),
            other => Err(CoreError::Invalid(format!(
                "autonomy is read_only, ask or auto, not {other}"
            ))),
        }
    }
}

const AUTONOMY_KEY: &str = "autonomy";
const PROVIDER_KEY_KEY: &str = "providerKey";
const FALLBACK_PROVIDER_KEY_KEY: &str = "fallbackProviderKey";
const FALLBACK_MODEL_KEY: &str = "fallbackModel";
const EFFORT_KEY: &str = "effort";
const WEB_ACCESS_KEY: &str = "webAccess";
const FALLBACK_EFFORT_KEY: &str = "fallbackEffort";
pub const MAX_DELEGATION_DEPTH: usize = 3;
pub const MAX_DELEGATION_PARALLEL: usize = 10;
const DELEGATION_DEPTH_KEY: &str = "dDepth";
const DELEGATION_PARALLEL_KEY: &str = "dPar";
const BOUNDED_COUNTS: [(&str, usize); 2] = [
    (DELEGATION_DEPTH_KEY, MAX_DELEGATION_DEPTH),
    (DELEGATION_PARALLEL_KEY, MAX_DELEGATION_PARALLEL),
];

fn parse_provider_key(name: &str, value: &Value) -> Result<Option<ProviderKeyId>, CoreError> {
    let refused = || CoreError::Invalid(format!("{name} is a key id or empty"));
    match value.as_str().ok_or_else(refused)? {
        "" => Ok(None),
        id => Uuid::parse_str(id)
            .map(|id| Some(ProviderKeyId(id)))
            .map_err(|_| refused()),
    }
}

fn count_of(value: &Value) -> Option<usize> {
    match value {
        Value::String(text) => text.trim().parse().ok(),
        Value::Number(number) => number.as_u64().and_then(|n| usize::try_from(n).ok()),
        _ => None,
    }
}

/// The free-form settings of an agent, edited by the console: a JSON object.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentConfig(Map<String, Value>);

impl AgentConfig {
    pub const MAX_BYTES: usize = 64 * 1024;

    fn provider_key(&self, name: &str) -> Option<ProviderKeyId> {
        self.0
            .get(name)
            .and_then(|value| parse_provider_key(name, value).ok())
            .flatten()
    }

    fn text(&self, name: &str) -> Option<&str> {
        self.0
            .get(name)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    }

    fn effort(&self, name: &str) -> Option<Effort> {
        self.text(name).and_then(Effort::from_setting)
    }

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
        if let Some(value) = map.get(AUTONOMY_KEY) {
            value
                .as_str()
                .ok_or_else(|| CoreError::Invalid("autonomy is a string".into()))
                .and_then(Autonomy::try_from)?;
        }
        for name in [PROVIDER_KEY_KEY, FALLBACK_PROVIDER_KEY_KEY] {
            if let Some(value) = map.get(name) {
                parse_provider_key(name, value)?;
            }
        }
        if let Some(value) = map.get(FALLBACK_MODEL_KEY)
            && !value
                .as_str()
                .is_some_and(|model| model.is_empty() || is_model_id(model))
        {
            return Err(CoreError::Invalid(format!(
                "{FALLBACK_MODEL_KEY} is a model id or empty"
            )));
        }
        for (key, max) in BOUNDED_COUNTS {
            let within = map.get(key).is_none_or(|value| {
                count_of(value).is_some_and(|count| (1..=max).contains(&count))
            });
            if !within {
                return Err(CoreError::Invalid(format!(
                    "{key} is a whole number between 1 and {max}"
                )));
            }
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
    use crate::domain::provider::ProviderKind;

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
            generalist: false,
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
    fn delegation_counts_are_whole_numbers_within_their_bounds() {
        for accepted in [
            serde_json::json!({}),
            serde_json::json!({"dDepth": "1", "dPar": 10}),
            serde_json::json!({"dDepth": 3, "dPar": " 5 "}),
        ] {
            assert!(
                AgentConfig::try_from(accepted.clone()).is_ok(),
                "{accepted}"
            );
        }
        for refused in [
            serde_json::json!({"dDepth": "4"}),
            serde_json::json!({"dDepth": 0}),
            serde_json::json!({"dDepth": "deep"}),
            serde_json::json!({"dDepth": null}),
            serde_json::json!({"dPar": 11}),
            serde_json::json!({"dPar": -1}),
            serde_json::json!({"dPar": 1.5}),
        ] {
            assert!(AgentConfig::try_from(refused.clone()).is_err(), "{refused}");
        }
    }

    #[test]
    fn the_autonomy_defaults_to_auto_and_an_unreadable_one_reads_as_read_only() {
        let mut lead = agent(OrganizationId::new(), "lead");
        assert_eq!(lead.autonomy(), Autonomy::Auto);
        for (stored, expected) in [
            ("read_only", Autonomy::ReadOnly),
            ("ask", Autonomy::Ask),
            ("auto", Autonomy::Auto),
        ] {
            lead.config = AgentConfig::try_from(serde_json::json!({"autonomy": stored})).unwrap();
            assert_eq!(lead.autonomy(), expected);
        }
        let Value::Object(map) = serde_json::json!({"autonomy": "Free"}) else {
            unreachable!()
        };
        lead.config = AgentConfig(map);
        assert_eq!(lead.autonomy(), Autonomy::ReadOnly);
        for refused in [
            serde_json::json!({"autonomy": "Free"}),
            serde_json::json!({"autonomy": 1}),
            serde_json::json!({"autonomy": null}),
        ] {
            assert!(AgentConfig::try_from(refused.clone()).is_err(), "{refused}");
        }
        assert!(!Autonomy::ReadOnly.permits_approved_writes());
        assert!(Autonomy::Ask.permits_approved_writes());
    }

    #[test]
    fn a_stored_count_above_its_bound_is_read_as_the_bound() {
        let mut lead = agent(OrganizationId::new(), "lead");
        let stored = serde_json::json!({"dDepth": 9, "dPar": "500"});
        let Value::Object(map) = stored else {
            unreachable!()
        };
        lead.config = AgentConfig(map);

        assert_eq!(lead.delegation_depth(), MAX_DELEGATION_DEPTH);
        assert_eq!(lead.delegation_parallel(), MAX_DELEGATION_PARALLEL);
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
    fn an_agent_keeps_the_provider_chosen_for_it_and_its_fallback() {
        let mut dev = agent(OrganizationId::new(), "dev");
        dev.model = "claude-sonnet-5-5".into();
        let (main, spare) = (ProviderKeyId::new(), ProviderKeyId::new());
        let choices = |dev: &mut CrewAgent, config: Value| {
            dev.config = AgentConfig::try_from(config).unwrap();
            dev.model_choices()
                .into_iter()
                .inspect(|choice| assert_eq!(choice.effort, None))
                .map(|choice| (choice.key, choice.model))
                .collect::<Vec<_>>()
        };
        let first = (main, "claude-sonnet-5-5".to_owned());
        assert_eq!(choices(&mut dev, serde_json::json!({})), []);
        assert_eq!(
            choices(&mut dev, serde_json::json!({ "providerKey": "" })),
            []
        );
        assert_eq!(
            choices(
                &mut dev,
                serde_json::json!({ "providerKey": main, "fallbackProviderKey": spare, "fallbackModel": "" })
            ),
            std::slice::from_ref(&first)
        );
        assert_eq!(
            choices(
                &mut dev,
                serde_json::json!({ "providerKey": main, "fallbackProviderKey": spare, "fallbackModel": "gpt-6-luna" })
            ),
            [first, (spare, "gpt-6-luna".to_owned())]
        );
        for refused in [
            serde_json::json!({"providerKey": "anthropic"}),
            serde_json::json!({"providerKey": 3}),
            serde_json::json!({"fallbackProviderKey": null}),
            serde_json::json!({"fallbackModel": "two words"}),
        ] {
            assert!(AgentConfig::try_from(refused.clone()).is_err(), "{refused}");
        }
    }

    #[test]
    fn each_model_of_an_agent_keeps_its_own_effort() {
        let mut dev = agent(OrganizationId::new(), "dev");
        dev.model = "anthropic:claude-sonnet-5-5".into();
        dev.config = AgentConfig::try_from(serde_json::json!({
            "providerKey": ProviderKeyId::new(),
            "effort": "Faible",
            "fallbackProviderKey": ProviderKeyId::new(),
            "fallbackModel": "gpt-6-luna",
            "fallbackEffort": "Élevé",
        }))
        .unwrap();
        let efforts: Vec<_> = dev
            .model_choices()
            .into_iter()
            .map(|choice| choice.effort)
            .collect();
        assert_eq!(efforts, [Some(Effort::Low), Some(Effort::High)]);

        let on = |dev: &CrewAgent, provider, model: &str| {
            dev.effort_on(&ModelRef {
                provider,
                model: model.into(),
                key: None,
            })
        };
        let sonnet = "claude-sonnet-5-5";
        assert_eq!(on(&dev, ProviderKind::Anthropic, sonnet), Some(Effort::Low));
        assert_eq!(
            on(&dev, ProviderKind::OpenAi, "gpt-6-luna"),
            Some(Effort::High)
        );
        assert_eq!(on(&dev, ProviderKind::Anthropic, "claude-opus-5-5"), None);
        dev.model = String::new();
        assert_eq!(
            on(&dev, ProviderKind::Anthropic, "claude-opus-5-5"),
            Some(Effort::Low)
        );
        assert_eq!(on(&dev, ProviderKind::Anthropic, "claude-haiku-4-5"), None);
        dev.config = AgentConfig::try_from(serde_json::json!({ "effort": "Auto" })).unwrap();
        assert_eq!(on(&dev, ProviderKind::Anthropic, sonnet), None);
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

    #[test]
    fn the_generalist_takes_the_first_free_slug() {
        let organization_id = OrganizationId::new();
        assert_eq!(free_generalist_slug(&[]).unwrap().as_str(), "generaliste");
        let taken = [
            agent(organization_id, "generaliste"),
            agent(organization_id, "generaliste-2"),
            agent(organization_id, "dev"),
        ];
        assert_eq!(
            free_generalist_slug(&taken).unwrap().as_str(),
            "generaliste-3"
        );
    }

    #[test]
    fn the_generalist_is_neutral_and_holds_no_grant() {
        let generalist = CrewAgent::generalist(
            OrganizationId::new(),
            Slug::try_from(GENERALIST_SLUG.to_owned()).unwrap(),
            "Matos".into(),
            Utc::now(),
        );
        assert!(generalist.generalist);
        assert_eq!(generalist.name, GENERALIST_NAME);
        assert!(generalist.model.is_empty());
        assert!(generalist.instructions.chars().count() <= 200);
        assert!(generalist.connector_grants.as_slice().is_empty());
        assert!(generalist.repository_grants.as_slice().is_empty());
        assert!(generalist.skills.as_slice().is_empty());
        assert_eq!(
            CrewRefusal::GeneralistRequired.code(),
            "generalist_required"
        );
    }
}
