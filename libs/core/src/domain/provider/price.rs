use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId};

use super::ProviderKind;
use crate::domain::{
    authorization::{AccessRequest, Action, ResourceKind, Subject, ports::Authorizer, require},
    budget::prices::PriceBook,
    run::step::Pricing,
};

pub const MAX_PRICE_MICROS: u64 = 1_000_000_000_000;
pub const MAX_MODEL_ID_CHARS: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelPrice {
    pub provider: ProviderKind,
    pub model: String,
    pub input_per_mtok_micros: u64,
    pub output_per_mtok_micros: u64,
    pub updated_by: String,
    pub updated_at: DateTime<Utc>,
}

impl ModelPrice {
    pub fn new(
        provider: ProviderKind,
        model: &str,
        input_per_mtok_micros: u64,
        output_per_mtok_micros: u64,
        updated_by: String,
        updated_at: DateTime<Utc>,
    ) -> Result<Self, CoreError> {
        let model = model.trim();
        if model.is_empty() || model.chars().count() > MAX_MODEL_ID_CHARS {
            return Err(CoreError::Invalid(format!(
                "a model id has 1 to {MAX_MODEL_ID_CHARS} characters"
            )));
        }
        if input_per_mtok_micros > MAX_PRICE_MICROS || output_per_mtok_micros > MAX_PRICE_MICROS {
            return Err(CoreError::Invalid(format!(
                "a price per million tokens is at most {MAX_PRICE_MICROS} micros"
            )));
        }
        Ok(Self {
            provider,
            model: model.to_owned(),
            input_per_mtok_micros,
            output_per_mtok_micros,
            updated_by,
            updated_at,
        })
    }

    pub fn pricing(&self) -> Pricing {
        Pricing {
            input_per_million_micros: self.input_per_mtok_micros,
            output_per_million_micros: self.output_per_mtok_micros,
        }
    }
}

impl PriceBook {
    pub fn overridden_by(self, prices: &[ModelPrice]) -> Self {
        self.with_overrides(
            prices
                .iter()
                .map(|price| (price.provider, price.model.clone(), price.pricing()))
                .collect(),
        )
    }
}

pub trait ModelPriceRepository: Send {
    fn list(
        &mut self,
        organization_id: OrganizationId,
    ) -> impl Future<Output = Result<Vec<ModelPrice>, CoreError>> + Send;

    fn pricing(
        &mut self,
        organization_id: OrganizationId,
    ) -> impl Future<Output = Result<Vec<(ProviderKind, String, Pricing)>, CoreError>> + Send;

    fn put(
        &mut self,
        organization_id: OrganizationId,
        price: &ModelPrice,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}

pub struct PriceService<'a, R, A> {
    prices: R,
    authorizer: &'a A,
}

impl<'a, R: ModelPriceRepository, A: Authorizer> PriceService<'a, R, A> {
    pub fn new(prices: R, authorizer: &'a A) -> Self {
        Self { prices, authorizer }
    }

    pub async fn list(mut self, subject: Subject) -> Result<Vec<ModelPrice>, CoreError> {
        let organization_id = subject.organization_id;
        self.require(subject, Action::ProviderRead).await?;
        self.prices.list(organization_id).await
    }

    pub async fn set(
        mut self,
        subject: Subject,
        provider: ProviderKind,
        model: &str,
        input_per_mtok_micros: u64,
        output_per_mtok_micros: u64,
        now: DateTime<Utc>,
    ) -> Result<ModelPrice, CoreError> {
        let organization_id = subject.organization_id;
        let by = subject.id.clone();
        self.require(subject, Action::ModelsAssign).await?;
        let price = ModelPrice::new(
            provider,
            model,
            input_per_mtok_micros,
            output_per_mtok_micros,
            by,
            now,
        )?;
        self.prices.put(organization_id, &price).await?;
        Ok(price)
    }

    async fn require(&self, subject: Subject, action: Action) -> Result<(), CoreError> {
        require(
            self.authorizer,
            AccessRequest::new(subject, action, ResourceKind::ModelAssignments, None),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use matos_common::OrganizationId;

    use super::*;
    use crate::domain::authorization::{Decision, ports::MockAuthorizer};

    #[derive(Clone, Default)]
    struct Memory(Arc<Mutex<Vec<ModelPrice>>>);

    impl ModelPriceRepository for Memory {
        async fn list(&mut self, _: OrganizationId) -> Result<Vec<ModelPrice>, CoreError> {
            Ok(self.0.lock().unwrap().clone())
        }

        async fn pricing(
            &mut self,
            _: OrganizationId,
        ) -> Result<Vec<(ProviderKind, String, Pricing)>, CoreError> {
            Ok(self
                .0
                .lock()
                .unwrap()
                .iter()
                .map(|price| (price.provider, price.model.clone(), price.pricing()))
                .collect())
        }

        async fn put(&mut self, _: OrganizationId, price: &ModelPrice) -> Result<(), CoreError> {
            let mut stored = self.0.lock().unwrap();
            stored.retain(|kept| {
                (kept.provider, kept.model.as_str()) != (price.provider, price.model.as_str())
            });
            stored.push(price.clone());
            Ok(())
        }
    }

    fn subject(is_admin: bool) -> Subject {
        Subject {
            id: "admin-1".into(),
            organization_id: OrganizationId::new(),
            actor: None,
            is_admin,
        }
    }

    fn allowing() -> MockAuthorizer {
        let mut authorizer = MockAuthorizer::new();
        authorizer
            .expect_evaluate()
            .returning(|_| Box::pin(async { Ok(Decision::Allow) }));
        authorizer
    }

    #[test]
    fn a_price_names_a_model_and_stays_within_bounds() {
        let now = Utc::now();
        let ok = ModelPrice::new(ProviderKind::Anthropic, " m ", 1, 2, "a".into(), now).unwrap();
        assert_eq!(ok.model, "m");
        assert_eq!(ok.pricing().output_per_million_micros, 2);
        assert!(ModelPrice::new(ProviderKind::Anthropic, " ", 1, 2, "a".into(), now).is_err());
        assert!(
            ModelPrice::new(
                ProviderKind::Anthropic,
                "m",
                MAX_PRICE_MICROS + 1,
                0,
                "a".into(),
                now
            )
            .is_err()
        );
        assert!(
            ModelPrice::new(
                ProviderKind::Anthropic,
                &"x".repeat(MAX_MODEL_ID_CHARS + 1),
                0,
                0,
                "a".into(),
                now
            )
            .is_err()
        );
    }

    #[test]
    fn stored_prices_override_the_book_and_leave_the_others() {
        let pricing = |input, output| Pricing {
            input_per_million_micros: input,
            output_per_million_micros: output,
        };
        let book = PriceBook::new(vec![
            (ProviderKind::Anthropic, "a".into(), pricing(1, 2)),
            (ProviderKind::Anthropic, "b".into(), pricing(3, 4)),
        ]);
        let stored =
            ModelPrice::new(ProviderKind::Anthropic, "a", 10, 20, "x".into(), Utc::now()).unwrap();
        let added =
            ModelPrice::new(ProviderKind::Mistral, "n", 5, 6, "x".into(), Utc::now()).unwrap();

        let book = book.overridden_by(&[stored, added]);

        let a = book.price_of(ProviderKind::Anthropic, "a");
        assert_eq!(a.pricing, pricing(10, 20));
        assert!(!a.estimated);
        assert_eq!(
            book.price_of(ProviderKind::Anthropic, "b").pricing,
            pricing(3, 4)
        );
        assert_eq!(
            book.price_of(ProviderKind::Mistral, "n").pricing,
            pricing(5, 6)
        );
    }

    #[tokio::test]
    async fn setting_a_price_twice_keeps_the_latest() {
        let authorizer = allowing();
        let memory = Memory::default();
        for output in [2, 9] {
            PriceService::new(memory.clone(), &authorizer)
                .set(
                    subject(true),
                    ProviderKind::OpenAi,
                    "m",
                    1,
                    output,
                    Utc::now(),
                )
                .await
                .unwrap();
        }
        let stored = memory.0.lock().unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].output_per_mtok_micros, 9);
        assert_eq!(stored[0].updated_by, "admin-1");
    }

    #[tokio::test]
    async fn a_refused_subject_stores_nothing() {
        let mut authorizer = MockAuthorizer::new();
        authorizer.expect_evaluate().returning(|_| {
            Box::pin(async {
                Ok(Decision::Deny {
                    reason: "not an admin".into(),
                })
            })
        });
        let memory = Memory::default();

        let error = PriceService::new(memory.clone(), &authorizer)
            .set(subject(false), ProviderKind::OpenAi, "m", 1, 2, Utc::now())
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::Forbidden { .. }));
        assert!(memory.0.lock().unwrap().is_empty());
    }
}
