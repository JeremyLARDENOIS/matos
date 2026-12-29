use chrono::{DateTime, Duration, Utc};
use matos_common::{AgentId, ApprovalEnvelopeId, CoreError, OrganizationId};

pub const ENVELOPE_MAX_CALLS: i32 = 100;
pub const ENVELOPE_MAX_TOOLS: usize = 20;
pub const TOOL_PATTERN_MAX_CHARS: usize = 64;

pub fn envelope_max_duration() -> Duration {
    Duration::hours(24)
}

/// An exact tool name, or a prefix followed by a single `*`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolPattern(String);

impl ToolPattern {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn covers(&self, tool: &str) -> bool {
        match self.0.strip_suffix('*') {
            Some(prefix) => tool.starts_with(prefix),
            None => self.0 == tool,
        }
    }
}

impl TryFrom<String> for ToolPattern {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let pattern = value.trim();
        let name = pattern.strip_suffix('*').unwrap_or(pattern);
        let valid = !name.is_empty()
            && pattern.chars().count() <= TOOL_PATTERN_MAX_CHARS
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'));
        if !valid {
            return Err(CoreError::Invalid(format!(
                "a tool is a name of at most {TOOL_PATTERN_MAX_CHARS} characters, optionally cut by a final `*`: {pattern:?}"
            )));
        }
        Ok(Self(pattern.to_owned()))
    }
}

/// How many calls an envelope covers and until when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvelopeLimits {
    max_calls: i32,
    expires_at: DateTime<Utc>,
}

impl EnvelopeLimits {
    pub fn try_new(
        max_calls: i32,
        expires_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<Self, CoreError> {
        if !(1..=ENVELOPE_MAX_CALLS).contains(&max_calls) {
            return Err(CoreError::Invalid(format!(
                "max_calls is between 1 and {ENVELOPE_MAX_CALLS}"
            )));
        }
        if expires_at <= now || expires_at - now > envelope_max_duration() {
            return Err(CoreError::Invalid(
                "a pre-approval lasts from a moment to 24 hours".into(),
            ));
        }
        Ok(Self {
            max_calls,
            expires_at,
        })
    }

    pub fn max_calls(self) -> i32 {
        self.max_calls
    }

    pub fn expires_at(self) -> DateTime<Utc> {
        self.expires_at
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvelopeStatus {
    Active,
    Exhausted,
    Expired,
    Revoked,
}

impl EnvelopeStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Exhausted => "exhausted",
            Self::Expired => "expired",
            Self::Revoked => "revoked",
        }
    }
}

/// A member's advance agreement to an agent's writes on the runs that member
/// starts: bounded in tools, calls and time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalEnvelope {
    pub id: ApprovalEnvelopeId,
    pub organization_id: OrganizationId,
    pub agent_id: AgentId,
    /// FerrisKey subject of the member whose runs the envelope covers.
    pub member: String,
    pub tools: Vec<ToolPattern>,
    pub limits: EnvelopeLimits,
    pub used_calls: i32,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub revoked_by: Option<String>,
}

impl ApprovalEnvelope {
    pub fn new(
        organization_id: OrganizationId,
        agent_id: AgentId,
        member: String,
        tools: Vec<ToolPattern>,
        limits: EnvelopeLimits,
        created_by: String,
        now: DateTime<Utc>,
    ) -> Result<Self, CoreError> {
        let mut distinct: Vec<ToolPattern> = Vec::with_capacity(tools.len());
        for tool in tools {
            if !distinct.contains(&tool) {
                distinct.push(tool);
            }
        }
        if distinct.is_empty() || distinct.len() > ENVELOPE_MAX_TOOLS {
            return Err(CoreError::Invalid(format!(
                "a pre-approval covers 1 to {ENVELOPE_MAX_TOOLS} tools"
            )));
        }
        if member.trim().is_empty() || member.chars().count() > 200 {
            return Err(CoreError::Invalid(
                "the member is a subject of at most 200 characters".into(),
            ));
        }
        Ok(Self {
            id: ApprovalEnvelopeId::new(),
            organization_id,
            agent_id,
            member,
            tools: distinct,
            limits,
            used_calls: 0,
            created_by,
            created_at: now,
            revoked_at: None,
            revoked_by: None,
        })
    }

    pub fn covers(&self, tool: &str) -> bool {
        self.tools.iter().any(|pattern| pattern.covers(tool))
    }

    pub fn status(&self, now: DateTime<Utc>) -> EnvelopeStatus {
        if self.revoked_at.is_some() {
            EnvelopeStatus::Revoked
        } else if self.limits.expires_at() <= now {
            EnvelopeStatus::Expired
        } else if self.used_calls >= self.limits.max_calls() {
            EnvelopeStatus::Exhausted
        } else {
            EnvelopeStatus::Active
        }
    }

    pub fn decided_by(&self) -> String {
        envelope_decider(self.id)
    }
}

pub fn envelope_decider(id: ApprovalEnvelopeId) -> String {
    format!("envelope:{id}")
}

/// What approving an approval sets in motion, so the console can say it first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnApprove {
    ResumeRun,
    ApplyPlan,
    OpenIssues,
    RecordOnly,
}

impl OnApprove {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ResumeRun => "resume_run",
            Self::ApplyPlan => "apply_plan",
            Self::OpenIssues => "open_issues",
            Self::RecordOnly => "record_only",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(text: &str) -> ToolPattern {
        ToolPattern::try_from(text.to_owned()).unwrap()
    }

    #[test]
    fn a_pattern_is_an_exact_name_or_a_prefix_cut_by_a_star() {
        assert!(pattern("create_issue").covers("create_issue"));
        assert!(!pattern("create_issue").covers("create_issue_2"));
        assert!(pattern("mestier__*").covers("mestier__create_order"));
        assert!(pattern("mestier__*").covers("mestier__"));
        assert!(!pattern("mestier__*").covers("other__create_order"));
        for refused in ["", "*", " ", "a*b", "a b", "**", "a/b", &"a".repeat(65)] {
            assert!(
                ToolPattern::try_from(refused.to_owned()).is_err(),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn the_limits_refuse_no_calls_too_many_and_a_lifetime_past_a_day() {
        let now = Utc::now();
        let within = now + Duration::hours(1);
        assert!(EnvelopeLimits::try_new(1, within, now).is_ok());
        assert!(EnvelopeLimits::try_new(100, now + Duration::hours(24), now).is_ok());
        assert!(EnvelopeLimits::try_new(0, within, now).is_err());
        assert!(EnvelopeLimits::try_new(101, within, now).is_err());
        assert!(EnvelopeLimits::try_new(-1, within, now).is_err());
        assert!(
            EnvelopeLimits::try_new(2, now + Duration::hours(24) + Duration::seconds(1), now)
                .is_err()
        );
        assert!(EnvelopeLimits::try_new(2, now, now).is_err());
        assert!(EnvelopeLimits::try_new(2, now - Duration::minutes(1), now).is_err());
    }

    #[test]
    fn an_envelope_covers_its_tools_and_reports_why_it_stopped() {
        let now = Utc::now();
        let limits = EnvelopeLimits::try_new(2, now + Duration::hours(1), now).unwrap();
        let mut envelope = ApprovalEnvelope::new(
            OrganizationId::new(),
            AgentId::new(),
            "user-1".into(),
            vec![
                pattern("create_issue"),
                pattern("create_issue"),
                pattern("gh__*"),
            ],
            limits,
            "user-1".into(),
            now,
        )
        .unwrap();
        assert_eq!(envelope.tools.len(), 2);
        assert!(envelope.covers("gh__merge"));
        assert!(!envelope.covers("delete_issue"));
        assert_eq!(envelope.status(now), EnvelopeStatus::Active);
        envelope.used_calls = 2;
        assert_eq!(envelope.status(now), EnvelopeStatus::Exhausted);
        assert_eq!(
            envelope.status(now + Duration::hours(2)),
            EnvelopeStatus::Expired
        );
        envelope.revoked_at = Some(now);
        assert_eq!(envelope.status(now), EnvelopeStatus::Revoked);
        assert_eq!(envelope.decided_by(), format!("envelope:{}", envelope.id));
    }

    #[test]
    fn an_envelope_needs_between_one_and_twenty_tools() {
        let now = Utc::now();
        let limits = EnvelopeLimits::try_new(1, now + Duration::hours(1), now).unwrap();
        let build = |tools: Vec<ToolPattern>| {
            ApprovalEnvelope::new(
                OrganizationId::new(),
                AgentId::new(),
                "user-1".into(),
                tools,
                limits,
                "user-1".into(),
                now,
            )
        };
        assert!(build(vec![]).is_err());
        let many: Vec<ToolPattern> = (0..=ENVELOPE_MAX_TOOLS)
            .map(|index| pattern(&format!("tool_{index}")))
            .collect();
        assert!(build(many).is_err());
    }
}
