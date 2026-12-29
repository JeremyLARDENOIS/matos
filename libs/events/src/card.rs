use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{DomainEvent, Topic};

/// Who changed a card: the human, and the agent acting for them if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardAuthor {
    pub subject: String,
    pub actor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardProposed {
    pub card_id: Uuid,
    pub organization_id: Uuid,
    pub title: String,
    pub run_id: Option<Uuid>,
    pub transcript_id: Option<Uuid>,
    pub author: CardAuthor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardUpdated {
    pub card_id: Uuid,
    pub organization_id: Uuid,
    pub version: i32,
    pub run_id: Option<Uuid>,
    pub author: CardAuthor,
    /// The member the update assigned the card to, when it changed the assignee.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned_to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardMoved {
    pub card_id: Uuid,
    pub organization_id: Uuid,
    pub from: String,
    pub to: String,
    pub version: i32,
    pub run_id: Option<Uuid>,
    pub author: CardAuthor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardCommented {
    pub card_id: Uuid,
    pub comment_id: Uuid,
    pub organization_id: Uuid,
    pub run_id: Option<Uuid>,
    pub author: CardAuthor,
}

/// A task sent with « Automatique » went to an agent: the Routeur's choice,
/// or the Généraliste with the cause of the fallback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardRouted {
    pub card_id: Uuid,
    pub organization_id: Uuid,
    pub agent_id: Uuid,
    pub reason: Option<String>,
    pub fallback: Option<String>,
    pub router_model: Option<String>,
    pub cost_micros: i64,
    pub author: CardAuthor,
}

/// A member replaced the routed agent of a card with one they picked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardRerouted {
    pub card_id: Uuid,
    pub organization_id: Uuid,
    pub from_agent_id: Uuid,
    pub agent_id: Uuid,
    pub author: CardAuthor,
}

/// The automatic relaunches of a card's agent are spent: the member who
/// started its run takes over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardHandedBack {
    pub card_id: Uuid,
    pub organization_id: Uuid,
    pub member_subject: String,
    pub reason: String,
}

macro_rules! card_event {
    ($event:ty, $kind:literal) => {
        impl DomainEvent for $event {
            const KIND: &'static str = $kind;
            const TOPIC: Topic = Topic::Cards;

            fn organization_id(&self) -> Uuid {
                self.organization_id
            }

            fn partition_key(&self) -> Uuid {
                self.card_id
            }
        }
    };
}

card_event!(CardProposed, "card.proposed");
card_event!(CardUpdated, "card.updated");
card_event!(CardMoved, "card.moved");
card_event!(CardCommented, "card.commented");
card_event!(CardRouted, "card.routed");
card_event!(CardRerouted, "card.rerouted");
card_event!(CardHandedBack, "card.handed_back");
