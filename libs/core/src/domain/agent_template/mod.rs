use matos_common::CoreError;
use serde::Deserialize;

use crate::domain::{
    authorization::{AccessRequest, Action, ResourceKind, Subject, ports::Authorizer, require},
    card::bounded_text,
    crew::{DESCRIPTION_MAX_CHARS, Hue, INSTRUCTIONS_MAX_CHARS, ROLE_MAX_CHARS, Slug},
    execution::harness::Harness,
    label::Name,
};

const CATALOG: [(&str, &str); 6] = [
    ("audit-tests", include_str!("catalog/audit-tests.toml")),
    (
        "optimisation-memoire-rust",
        include_str!("catalog/optimisation-memoire-rust.toml"),
    ),
    ("devops", include_str!("catalog/devops.toml")),
    ("securite", include_str!("catalog/securite.toml")),
    ("relecture-pr", include_str!("catalog/relecture-pr.toml")),
    ("documentation", include_str!("catalog/documentation.toml")),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTemplate {
    pub slug: Slug,
    pub name: String,
    pub role: String,
    pub description: String,
    pub instructions: String,
    pub skills: Vec<Slug>,
    pub suggested_model: String,
    pub hue: Hue,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TemplateFile {
    slug: String,
    name: String,
    role: String,
    description: String,
    instructions: String,
    #[serde(default)]
    skills: Vec<String>,
    suggested_model: String,
    hue: i16,
}

impl AgentTemplate {
    fn parse(file: &str, source: &str) -> Result<Self, CoreError> {
        let raw: TemplateFile = toml::from_str(source)
            .map_err(|error| CoreError::Invalid(format!("agent template {file}: {error}")))?;
        let template = Self::try_from(raw)
            .map_err(|error| CoreError::Invalid(format!("agent template {file}: {error}")))?;
        if template.slug.as_str() != file {
            return Err(CoreError::Invalid(format!(
                "agent template {file}: the slug {} differs from the file name",
                template.slug.as_str()
            )));
        }
        Ok(template)
    }
}

impl TryFrom<TemplateFile> for AgentTemplate {
    type Error = CoreError;

    fn try_from(raw: TemplateFile) -> Result<Self, Self::Error> {
        if Harness::of_model(&raw.suggested_model).is_none() {
            return Err(CoreError::Invalid(format!(
                "no harness serves the model {}",
                raw.suggested_model
            )));
        }
        let role = raw.role.trim();
        if role.is_empty() || role.chars().count() > ROLE_MAX_CHARS {
            return Err(CoreError::Invalid(format!(
                "the role is empty or exceeds {ROLE_MAX_CHARS} characters"
            )));
        }
        Ok(Self {
            slug: Slug::try_from(raw.slug)?,
            name: Name::try_from(raw.name)?.as_str().to_owned(),
            role: role.to_owned(),
            description: bounded_text(
                raw.description.trim().to_owned(),
                DESCRIPTION_MAX_CHARS,
                "description",
                false,
            )?,
            instructions: bounded_text(
                raw.instructions.trim().to_owned(),
                INSTRUCTIONS_MAX_CHARS,
                "instructions",
                false,
            )?,
            skills: raw
                .skills
                .into_iter()
                .map(Slug::try_from)
                .collect::<Result<_, _>>()?,
            suggested_model: raw.suggested_model,
            hue: Hue::try_from(raw.hue)?,
        })
    }
}

pub fn catalog() -> Result<Vec<AgentTemplate>, CoreError> {
    CATALOG
        .iter()
        .map(|(file, source)| AgentTemplate::parse(file, source))
        .collect()
}

pub async fn list_templates<A: Authorizer>(
    authorizer: &A,
    subject: Subject,
) -> Result<Vec<AgentTemplate>, CoreError> {
    require(
        authorizer,
        AccessRequest::new(subject, Action::AgentRead, ResourceKind::Agent, None),
    )
    .await?;
    catalog()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const MINIMAL: &str = r#"
slug = "exemple"
name = "Exemple"
role = "Ingénieur"
description = "Un gabarit d'essai."
instructions = "Tu travailles."
suggested_model = "claude-sonnet-5-5"
hue = 120
"#;

    const SECRET_MARKERS: [&str; 8] = [
        "sk-",
        "ghp_",
        "github_pat_",
        "xoxb-",
        "AKIA",
        "BEGIN PRIVATE KEY",
        "organization_id",
        "password",
    ];

    #[test]
    fn the_catalog_holds_the_six_templates_of_the_first_release() {
        let templates = catalog().unwrap();
        let slugs: Vec<&str> = templates.iter().map(|t| t.slug.as_str()).collect();
        assert_eq!(
            slugs,
            [
                "audit-tests",
                "optimisation-memoire-rust",
                "devops",
                "securite",
                "relecture-pr",
                "documentation",
            ]
        );
    }

    #[test]
    fn every_template_is_complete_and_runs_on_a_harness() {
        for template in catalog().unwrap() {
            let slug = template.slug.as_str();
            assert!(!template.name.is_empty(), "{slug}");
            assert!(!template.role.is_empty(), "{slug}");
            assert!(template.description.chars().count() <= 200, "{slug}");
            assert!(template.instructions.chars().count() >= 800, "{slug}");
            assert!(
                Harness::of_model(&template.suggested_model).is_some(),
                "{slug}: {}",
                template.suggested_model
            );
        }
    }

    #[test]
    fn templates_have_distinct_names_and_hues() {
        let templates = catalog().unwrap();
        let names: HashSet<&str> = templates.iter().map(|t| t.name.as_str()).collect();
        let hues: HashSet<i16> = templates.iter().map(|t| t.hue.get()).collect();
        assert_eq!(names.len(), templates.len());
        assert_eq!(hues.len(), templates.len());
    }

    #[test]
    fn no_template_carries_a_secret_or_an_organization() {
        for (file, source) in CATALOG {
            for marker in SECRET_MARKERS {
                assert!(!source.contains(marker), "{file} contains {marker}");
            }
        }
    }

    #[test]
    fn a_template_cannot_carry_grants_secrets_or_an_organization() {
        for field in [
            "repository_grants = [\"acme/web\"]",
            "connector_grants = [\"github\"]",
            "organization_id = \"0190d2f4-0000-7000-8000-000000000000\"",
            "api_key = \"x\"",
            "secrets = { token = \"x\" }",
        ] {
            let source = format!("{MINIMAL}{field}\n");
            let refused = AgentTemplate::parse("exemple", &source).unwrap_err();
            assert!(
                refused.to_string().contains("unknown field"),
                "{field}: {refused}"
            );
        }
        assert!(AgentTemplate::parse("exemple", MINIMAL).is_ok());
    }

    #[test]
    fn a_template_needs_a_model_a_harness_serves() {
        let source = MINIMAL.replace("claude-sonnet-5-5", "gpt-4o");
        assert!(AgentTemplate::parse("exemple", &source).is_err());
    }

    #[test]
    fn a_template_slug_matches_its_file() {
        assert!(AgentTemplate::parse("autre", MINIMAL).is_err());
    }

    #[test]
    fn a_template_skill_is_a_slug() {
        let source = format!("{MINIMAL}skills = [\"Pas Un Slug\"]\n");
        assert!(AgentTemplate::parse("exemple", &source).is_err());
    }
}
