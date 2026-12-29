use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    /// FerrisKey leaves it out of a nested actor, such as the API that made
    /// the first hop of a delegation.
    #[serde(default)]
    pub sub: String,
    pub client_id: Option<String>,
    pub act: Option<Box<Actor>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub iss: String,
    pub azp: Option<String>,
    pub exp: i64,
    pub typ: Option<String>,
    pub preferred_username: Option<String>,
    pub email: Option<String>,
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    pub act: Option<Actor>,
    pub realm_access: Option<RealmAccess>,
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RealmAccess {
    #[serde(default)]
    pub roles: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nested_actor_without_a_subject_still_parses() {
        let actor: Actor = serde_json::from_value(serde_json::json!({
            "sub": "service-account-bernard",
            "client_id": "matos-agent-bernard",
            "act": {"client_id": "matos-api"},
        }))
        .unwrap();
        assert_eq!(actor.client_id.as_deref(), Some("matos-agent-bernard"));
        let first = actor.act.unwrap();
        assert_eq!(first.client_id.as_deref(), Some("matos-api"));
        assert_eq!(first.sub, "");
    }
}
