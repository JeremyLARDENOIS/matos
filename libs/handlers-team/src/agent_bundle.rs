use matos_common::CoreError;
use matos_core::domain::crew::bundle::{
    AgentBundle, BUNDLE_FORMAT, BUNDLE_VERSION, BundledSkill, check_format,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::ToSchema;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AgentBundleDto {
    /// Always `matos.agent`.
    pub format: String,
    /// The version of this format, 1 today; another one is refused.
    pub version: u32,
    pub agent: BundledAgentDto,
    /// The active skills the agent follows, with their content.
    #[serde(default)]
    pub skills: Vec<BundledSkillDto>,
    /// Connectors the agent used where it was exported; an import grants none.
    #[serde(default)]
    pub connectors: Vec<String>,
    /// GitHub repositories the agent worked on where it was exported; an import grants none.
    #[serde(default)]
    pub repositories: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct BundledAgentDto {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub model: String,
    /// 0 to 360.
    #[serde(default)]
    pub hue: i16,
    #[serde(default)]
    pub instructions: String,
    /// The settings that mean the same in another organization: never a provider key.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub settings: Map<String, Value>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct BundledSkillDto {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub content: String,
}

impl From<AgentBundle> for AgentBundleDto {
    fn from(bundle: AgentBundle) -> Self {
        Self {
            format: BUNDLE_FORMAT.to_owned(),
            version: BUNDLE_VERSION,
            agent: BundledAgentDto {
                slug: bundle.slug,
                name: bundle.name,
                role: bundle.role,
                description: bundle.description,
                model: bundle.model,
                hue: bundle.hue,
                instructions: bundle.instructions,
                settings: bundle.settings,
            },
            skills: bundle
                .skills
                .into_iter()
                .map(|skill| BundledSkillDto {
                    slug: skill.slug,
                    name: skill.name,
                    description: skill.description,
                    content: skill.content,
                })
                .collect(),
            connectors: bundle.connectors,
            repositories: bundle.repositories,
        }
    }
}

impl TryFrom<AgentBundleDto> for AgentBundle {
    type Error = CoreError;

    fn try_from(file: AgentBundleDto) -> Result<Self, Self::Error> {
        check_format(&file.format, file.version)?;
        Ok(Self {
            slug: file.agent.slug,
            name: file.agent.name,
            role: file.agent.role,
            description: file.agent.description,
            model: file.agent.model,
            hue: file.agent.hue,
            instructions: file.agent.instructions,
            settings: file.agent.settings,
            skills: file
                .skills
                .into_iter()
                .map(|skill| BundledSkill {
                    slug: skill.slug,
                    name: skill.name,
                    description: skill.description,
                    content: skill.content,
                })
                .collect(),
            connectors: file.connectors,
            repositories: file.repositories,
        })
    }
}
