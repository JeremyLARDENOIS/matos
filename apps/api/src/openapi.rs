use matos_handlers::{auth_config, errors::ApiErrorResponse, health, version};
use matos_handlers_analytics::{
    self as analytics,
    agents::AgentResponse,
    costs::{CostDimensionParam, CostRowResponse, CostTotals, CostsResponse},
};
use matos_handlers_approvals::{
    self as approvals,
    decide_approval::{ApprovalDecisionDto, DecideApprovalRequest},
    envelopes::{CreateEnvelopeRequest, EnvelopeListResponse, EnvelopeResponse, EnvelopeStatusDto},
    response::{
        ApprovalKindDto, ApprovalListResponse, ApprovalResponse, ApprovalStatusDto,
        DecideApprovalResponse, OnApproveDto,
    },
};
use matos_handlers_artifacts as artifacts;
use matos_handlers_attachments::{
    self as attachments, AttachmentResponse, upload::UploadAttachmentRequest,
};
use matos_handlers_audit as audit;
use matos_handlers_cards::{
    self as cards,
    comment_card::CommentCardRequest,
    create_card::CreateCardRequest,
    create_diff_note::CreateDiffNoteRequest,
    execute_card::{ExecuteCardRequest, ExecuteCardResponse},
    fix_ci::FixCiResponse,
    github_webhook::{GithubWebhookOutcome, GithubWebhookResponse},
    interrupt_card::InterruptCardResponse,
    intervene_card::{
        GrantAccessDto, InstanceGrantRequest, InterveneCardRequest, InterveneCardResponse,
    },
    list_cards::CardListResponse,
    list_diff_notes::DiffNoteListResponse,
    move_card::MoveCardRequest,
    patch_card::PatchCardRequest,
    patch_diff_note::PatchDiffNoteRequest,
    response::{
        CardDetailResponse, CardResponse, ColumnDto, CommentResponse, CriterionDto,
        DiffNoteResponse, DiffNoteSideDto, DiffNoteStatusDto, EstimateDto, PriorityDto,
        ProvenanceResponse,
    },
    run_agent::{RunAgentRequest, RunAgentResponse},
    send_diff_notes::SentDiffNotesResponse,
    worksites::{
        LaunchWorksitesRequest, LaunchWorksitesResponse, LaunchedWorksiteResponse,
        WorksiteListResponse, WorksiteResponse,
    },
};
use matos_handlers_clients::{
    self as clients,
    create_client::CreateClientRequest,
    create_project::CreateProjectRequest,
    response::{
        ClientDetailResponse, ClientListItemResponse, ClientListResponse, ClientResponse,
        ColumnCountResponse, ProjectDetailResponse, ProjectListItemResponse, ProjectListResponse,
        ProjectResponse,
    },
    update_client::UpdateClientRequest,
    update_project::UpdateProjectRequest,
};
use matos_handlers_conversations::{
    self as conversations,
    dto::{
        ChatToolCallResponse, ConversationListResponse, ConversationResponse,
        ConversationSummaryResponse, CreateConversationRequest, CreatedConversationResponse,
        MessageResponse, MessageRoleDto, MessageStatusDto, ProposedCardResponse,
        SendMessageRequest, UpdateConversationRequest,
    },
};
use matos_handlers_identity::{
    self as identity,
    attachment_limit::{AttachmentLimitResponse, SetAttachmentLimitRequest},
    currency::{CurrencyResponse, SetCurrencyRequest},
    default_agent::{DefaultAgentResponse, SetDefaultAgentRequest},
    list_members::{MemberListResponse, MemberResponse},
    me::{MeOrganization, MeResponse},
    notifications::{NotificationSettingsResponse, UpdateNotificationSettingsRequest},
    tokens::{CreateTokenRequest, CreatedTokenResponse, TokenListResponse, TokenResponse},
};
use matos_handlers_inbox as inbox;
use matos_handlers_integrations::{
    self as integrations, ActionAccessDto, ActionOutcomeDto, CheckIntegrationInstanceResponse,
    ConnectGithubRequest, ConnectGithubUserRequest, CreateGithubAppRequest,
    CreateIntegrationInstanceRequest, CreateManifestRequest, GithubAppResponse,
    GithubConnectionResponse, GithubInstallationResponse, GithubIntegrationResponse,
    GithubPersonalTokenResponse, InstallUrlResponse, InstanceFailureResponse,
    IntegrationActionListResponse, IntegrationActionResponse, IntegrationEnvironmentDto,
    IntegrationInstanceListResponse, IntegrationInstanceResponse, IntegrationKindDto,
    IssueListResponse, IssueResponse, ManifestOwner, ManifestResponse,
    PutGithubPersonalTokenRequest, RepositoryListResponse, RepositoryResponse,
    RevertIntegrationActionRequest, SetGithubPersonalTokenActiveRequest,
    UpdateIntegrationInstanceRequest,
};
use matos_handlers_mcp::{
    self as mcp,
    authorize::AuthorizeMcpConnectorResponse,
    callback::{McpOAuthCallbackRequest, McpOAuthCallbackResponse},
    create_connector::CreateMcpConnectorRequest,
    response::{McpConnectorListResponse, McpConnectorResponse, McpToolResponse},
    test_connector::TestMcpConnectorResponse,
    update_connector::UpdateMcpConnectorRequest,
};
use matos_handlers_providers::{
    self as providers,
    dto::{
        AddKeyRequest, CapabilitiesResponse, HarnessDto, HarnessListResponse, HarnessResponse,
        KeyResponse, ModelAssignmentsDto, ModelAssignmentsResponse, ModelCatalogResponse,
        ModelPriceResponse, ModelRefDto, ModelResponse, PreferencesRequest, PreferencesResponse,
        PriceResponse, ProviderErrorResponse, ProviderGroupResponse, ProviderKindDto,
        ProviderListResponse, RoutingRequest, RoutingStrategyDto, TestKeyResponse,
        UpdateKeyRequest, UpdateModelPriceRequest, UserProviderGroupResponse,
        UserProviderListResponse,
    },
};
use matos_handlers_routines::{
    self as routines,
    response::{
        AgentRunStatusDto, CardColumnDto, FrequencyDto, GithubEventDto, GithubTriggerDto,
        IfMissedDto, IfOpenDto, IssuedTriggerResponse, RoutineListResponse, RoutineResponse,
        RoutineRunListResponse, RoutineRunResponse, RoutineRunStatusDto, RunCountsResponse,
        RunOriginDto, ScheduleDto, TriggerKindDto, TriggerResponse,
    },
    routines::{CreateRoutineRequest, UpdateRoutineRequest},
    triggers::{AddTriggerRequest, UpdateTriggerRequest},
};
use matos_handlers_runs::{
    self as runs,
    cancel::CancelRunResponse,
    checkpoints::{CheckpointListResponse, CheckpointResponse, CheckpointSummaryResponse},
    events::{RunEventResponse, RunEventsResponse},
    integrate_session::{IntegrateSessionRequest, IntegrationModeRequest},
    list_active_runs::{ActiveRunListResponse, ActiveRunResponse, ActiveStepResponse},
    list_runners::{RunnerHarnessResponse, RunnerListResponse, RunnerResponse},
    list_runs::RunListResponse,
    list_sessions::{
        CriterionResponse, ObjectionResponse, ReviewResponse, SessionIntegrationResponse,
        SessionListResponse, SessionResponse, SessionReviewResponse,
    },
    response::{ClientRefResponse, ProjectRefResponse, RunResponse, RunStatusResponse},
    submit_transcript::{SubmitTranscriptRequest, SubmitTranscriptResponse},
    timeline::{
        DecisionResponse, RunTimelineResponse, StepResponse, StepStatusResponse, ToolCallResponse,
        UsageTotals,
    },
};
use matos_handlers_skills::{
    self as skills,
    create_skill::CreateSkillRequest,
    response::{SkillListResponse, SkillResponse},
    update_skill::UpdateSkillRequest,
};
use matos_handlers_sources::{
    self as sources,
    create_source::CreateSourceRequest,
    hook::HookResponse,
    response::{
        IssuedSourceResponse, SourceEventListResponse, SourceEventResponse, SourceEventStatusDto,
        SourceKindDto, SourceListResponse, SourceResponse,
    },
    update_source::UpdateSourceRequest,
};
use matos_handlers_team::{
    self as team,
    agent_bundle::{AgentBundleDto, BundledAgentDto, BundledSkillDto},
    agent_identity::{TeamAgentIdentityResponse, TeamAgentIdentityStatusDto},
    agent_memory::{ReplaceTeamAgentMemoryRequest, TeamAgentMemoryResponse},
    create_agent::CreateTeamAgentRequest,
    response::{
        TeamAgentListResponse, TeamAgentResponse, TeamAgentRevisionListResponse,
        TeamAgentRevisionResponse, TeamAgentStatusDto, TeamAgentTemplateListResponse,
        TeamAgentTemplateResponse,
    },
    update_agent::UpdateTeamAgentRequest,
};
use matos_handlers_transcriptions::{
    self as transcriptions,
    create_transcription::{CreateTranscriptionRequest, TranscriptionResponse},
    read_document::{DocumentTextResponse, ReadDocumentRequest},
};
use utoipa::{
    Modify, OpenApi,
    openapi::{
        ObjectBuilder, Required, Type,
        path::{Operation, Parameter, ParameterBuilder, ParameterIn},
        security::{Http, HttpAuthScheme, SecurityScheme},
    },
};

#[derive(OpenApi)]
#[openapi(
    info(title = "Matos API"),
    paths(
        health::live,
        health::ready,
        version::handler,
        auth_config::handler,
        identity::me::handler,
        identity::list_members::handler,
        identity::default_agent::get_handler,
        identity::default_agent::put_handler,
        identity::attachment_limit::get_handler,
        identity::attachment_limit::put_handler,
        identity::currency::get_handler,
        identity::currency::put_handler,
        identity::tokens::create_handler,
        identity::tokens::list_handler,
        identity::tokens::revoke_handler,
        identity::notifications::get_handler,
        identity::notifications::put_handler,
        runs::submit_transcript::handler,
        runs::list_runs::handler,
        runs::list_active_runs::handler,
        runs::get_run::handler,
        runs::timeline::handler,
        runs::events::handler,
        runs::checkpoints::list_handler,
        runs::checkpoints::get_handler,
        runs::cancel::handler,
        runs::list_runners::handler,
        runs::list_sessions::handler,
        runs::close_session::handler,
        runs::integrate_session::handler,
        runs::review_session::handler,
        cards::list_cards::handler,
        cards::create_card::handler,
        cards::get_card::handler,
        cards::delete_card::handler,
        cards::move_card::handler,
        cards::patch_card::handler,
        cards::comment_card::handler,
        cards::interrupt_card::handler,
        cards::change_agent::handler,
        cards::execute_card::handler,
        cards::intervene_card::handler,
        cards::run_agent::handler,
        cards::fix_ci::handler,
        cards::github_webhook::handler,
        cards::list_diff_notes::handler,
        cards::create_diff_note::handler,
        cards::patch_diff_note::handler,
        cards::delete_diff_note::handler,
        cards::send_diff_notes::handler,
        cards::worksites::list_handler,
        cards::worksites::launch_handler,
        clients::list_clients::handler,
        clients::create_client::handler,
        clients::get_client::handler,
        clients::update_client::handler,
        clients::list_projects::handler,
        clients::create_project::handler,
        clients::get_project::handler,
        clients::update_project::handler,
        team::list_agents::handler,
        team::list_agent_templates::handler,
        team::create_agent::handler,
        team::get_agent::handler,
        team::update_agent::handler,
        team::export_agent::handler,
        team::import_agent::handler,
        team::agent_identity::handler,
        team::agent_memory::get_handler,
        team::agent_memory::put_handler,
        team::agent_revisions::list_handler,
        team::agent_revisions::restore_handler,
        skills::list_skills::handler,
        skills::create_skill::handler,
        skills::get_skill::handler,
        skills::update_skill::handler,
        skills::archive_skill::handler,
        approvals::list_approvals::handler,
        approvals::get_approval::handler,
        approvals::decide_approval::handler,
        approvals::envelopes::list_handler,
        approvals::envelopes::create_handler,
        approvals::envelopes::revoke_handler,
        approvals::slack_interactions::handler,
        audit::events::handler,
        audit::summary::handler,
        audit::budgets::get_handler,
        audit::budgets::put_handler,
        audit::budgets::override_handler,
        audit::costs::projects_handler,
        audit::costs::agents_handler,
        audit::costs::tasks_handler,
        audit::costs::users_handler,
        audit::costs::models_handler,
        audit::costs::days_handler,
        audit::cards::handler,
        inbox::list_handler,
        inbox::read_handler,
        artifacts::list_handler,
        artifacts::get_handler,
        attachments::upload::handler,
        attachments::content_handler,
        attachments::delete_handler,
        sources::list_sources::handler,
        sources::create_source::handler,
        sources::get_source::handler,
        sources::update_source::handler,
        sources::archive_source::handler,
        sources::rotate_token::handler,
        sources::list_events::handler,
        sources::test_source::handler,
        sources::hook::handler,
        routines::routines::list_routines,
        routines::routines::create_routine,
        routines::routines::get_routine,
        routines::routines::update_routine,
        routines::routines::archive_routine,
        routines::runs::launch_routine,
        routines::runs::list_routine_runs,
        routines::triggers::add_trigger,
        routines::triggers::update_trigger,
        routines::triggers::remove_trigger,
        routines::triggers::rotate_trigger_token,
        routines::hook::trigger_routine,
        mcp::list_connectors::handler,
        mcp::create_connector::handler,
        mcp::get_connector::handler,
        mcp::update_connector::handler,
        mcp::authorize::handler,
        mcp::callback::handler,
        mcp::disconnect::handler,
        mcp::test_connector::handler,
        analytics::costs::handler,
        analytics::agents::handler,
        transcriptions::create_transcription::handler,
        transcriptions::read_document::handler,
        providers::list_providers::handler,
        providers::add_provider_key::handler,
        providers::update_provider_key::handler,
        providers::delete_provider_key::handler,
        providers::test_provider_key::handler,
        providers::put_provider_routing::handler,
        providers::list_models::handler,
        providers::update_model_price::handler,
        providers::list_harnesses::handler,
        providers::get_assignments::handler,
        providers::put_assignments::handler,
        providers::list_user_providers::handler,
        providers::add_user_provider_key::handler,
        providers::update_user_provider_key::handler,
        providers::delete_user_provider_key::handler,
        providers::test_user_provider_key::handler,
        providers::put_user_provider_routing::handler,
        providers::put_user_provider_preferences::handler,
        integrations::get_integration::handler,
        integrations::disconnect::handler,
        integrations::install_url::handler,
        integrations::callback::handler,
        integrations::create_manifest::handler,
        integrations::create_app::handler,
        integrations::delete_app::handler,
        integrations::me_github::status::handler,
        integrations::me_github::authorize::handler,
        integrations::me_github::callback::handler,
        integrations::me_github::disconnect::handler,
        integrations::me_github::put_token::handler,
        integrations::me_github::patch_token::handler,
        integrations::me_github::delete_token::handler,
        integrations::list_repositories::handler,
        integrations::list_issues::handler,
        integrations::instances::list::handler,
        integrations::instances::create::handler,
        integrations::instances::update::handler,
        integrations::instances::archive::handler,
        integrations::instances::check::handler,
        integrations::actions::list_for_card::handler,
        integrations::actions::list_for_run::handler,
        integrations::actions::revert::handler,
        conversations::create_conversation::handler,
        conversations::list_conversations::handler,
        conversations::get_conversation::handler,
        conversations::update_conversation::handler,
        conversations::send_message::handler,
    ),
    components(schemas(
        ApiErrorResponse,
        version::VersionResponse,
        auth_config::AuthConfigResponse,
        MeResponse,
        MeOrganization,
        DefaultAgentResponse,
        SetDefaultAgentRequest,
        AttachmentLimitResponse,
        CurrencyResponse,
        SetCurrencyRequest,
        CreateTokenRequest,
        CreatedTokenResponse,
        TokenListResponse,
        TokenResponse,
        NotificationSettingsResponse,
        UpdateNotificationSettingsRequest,
        SetAttachmentLimitRequest,
        AttachmentResponse,
        UploadAttachmentRequest,
        MemberListResponse,
        MemberResponse,
        SubmitTranscriptRequest,
        SubmitTranscriptResponse,
        RunListResponse,
        ActiveRunListResponse,
        ActiveRunResponse,
        ActiveStepResponse,
        RunnerListResponse,
        RunnerResponse,
        RunnerHarnessResponse,
        SessionListResponse,
        SessionResponse,
        SessionIntegrationResponse,
        SessionReviewResponse,
        ReviewResponse,
        ObjectionResponse,
        CriterionResponse,
        IntegrateSessionRequest,
        IntegrationModeRequest,
        RunResponse,
        RunStatusResponse,
        RunTimelineResponse,
        RunEventsResponse,
        RunEventResponse,
        CheckpointListResponse,
        CheckpointResponse,
        CheckpointSummaryResponse,
        CancelRunResponse,
        StepResponse,
        StepStatusResponse,
        ToolCallResponse,
        DecisionResponse,
        UsageTotals,
        CardListResponse,
        CardResponse,
        ColumnDto,
        PriorityDto,
        EstimateDto,
        CriterionDto,
        ProvenanceResponse,
        MoveCardRequest,
        PatchCardRequest,
        CreateCardRequest,
        ClientRefResponse,
        ProjectRefResponse,
        ClientResponse,
        ClientListItemResponse,
        ClientListResponse,
        ClientDetailResponse,
        ColumnCountResponse,
        CreateClientRequest,
        UpdateClientRequest,
        ProjectResponse,
        ProjectListItemResponse,
        ProjectListResponse,
        ProjectDetailResponse,
        CreateProjectRequest,
        UpdateProjectRequest,
        CardDetailResponse,
        CommentResponse,
        CommentCardRequest,
        InterruptCardResponse,
        ExecuteCardRequest,
        ExecuteCardResponse,
        LaunchWorksitesRequest,
        LaunchWorksitesResponse,
        LaunchedWorksiteResponse,
        WorksiteListResponse,
        WorksiteResponse,
        IssueListResponse,
        IssueResponse,
        GrantAccessDto,
        InstanceGrantRequest,
        InterveneCardRequest,
        InterveneCardResponse,
        RunAgentRequest,
        RunAgentResponse,
        FixCiResponse,
        GithubWebhookOutcome,
        GithubWebhookResponse,
        DiffNoteResponse,
        DiffNoteListResponse,
        DiffNoteSideDto,
        DiffNoteStatusDto,
        CreateDiffNoteRequest,
        PatchDiffNoteRequest,
        SentDiffNotesResponse,
        CostsResponse,
        CostRowResponse,
        CostTotals,
        CostDimensionParam,
        AgentResponse,
        McpConnectorResponse,
        McpConnectorListResponse,
        McpToolResponse,
        CreateMcpConnectorRequest,
        UpdateMcpConnectorRequest,
        AuthorizeMcpConnectorResponse,
        McpOAuthCallbackRequest,
        McpOAuthCallbackResponse,
        TestMcpConnectorResponse,
        TeamAgentResponse,
        TeamAgentListResponse,
        TeamAgentStatusDto,
        AgentBundleDto,
        BundledAgentDto,
        BundledSkillDto,
        CreateTeamAgentRequest,
        UpdateTeamAgentRequest,
        TeamAgentRevisionResponse,
        TeamAgentRevisionListResponse,
        TeamAgentIdentityResponse,
        TeamAgentMemoryResponse,
        ReplaceTeamAgentMemoryRequest,
        TeamAgentIdentityStatusDto,
        TeamAgentTemplateResponse,
        TeamAgentTemplateListResponse,
        SkillResponse,
        SkillListResponse,
        CreateSkillRequest,
        UpdateSkillRequest,
        ApprovalResponse,
        ApprovalListResponse,
        DecideApprovalResponse,
        ApprovalKindDto,
        ApprovalStatusDto,
        ApprovalDecisionDto,
        DecideApprovalRequest,
        OnApproveDto,
        EnvelopeResponse,
        EnvelopeListResponse,
        EnvelopeStatusDto,
        CreateEnvelopeRequest,
        SourceResponse,
        SourceListResponse,
        SourceKindDto,
        IssuedSourceResponse,
        SourceEventResponse,
        SourceEventListResponse,
        SourceEventStatusDto,
        CreateSourceRequest,
        UpdateSourceRequest,
        HookResponse,
        RoutineResponse,
        RoutineListResponse,
        RoutineRunResponse,
        RoutineRunListResponse,
        RunCountsResponse,
        TriggerResponse,
        IssuedTriggerResponse,
        ScheduleDto,
        FrequencyDto,
        TriggerKindDto,
        GithubTriggerDto,
        GithubEventDto,
        IfOpenDto,
        IfMissedDto,
        RunOriginDto,
        RoutineRunStatusDto,
        CardColumnDto,
        AgentRunStatusDto,
        CreateRoutineRequest,
        UpdateRoutineRequest,
        AddTriggerRequest,
        UpdateTriggerRequest,
        CreateTranscriptionRequest,
        TranscriptionResponse,
        ReadDocumentRequest,
        DocumentTextResponse,
        ProviderKindDto,
        ProviderGroupResponse,
        ProviderListResponse,
        UserProviderGroupResponse,
        UserProviderListResponse,
        KeyResponse,
        AddKeyRequest,
        UpdateKeyRequest,
        RoutingRequest,
        RoutingStrategyDto,
        PreferencesRequest,
        PreferencesResponse,
        TestKeyResponse,
        ModelResponse,
        ModelPriceResponse,
        UpdateModelPriceRequest,
        CapabilitiesResponse,
        PriceResponse,
        ProviderErrorResponse,
        ModelCatalogResponse,
        HarnessDto,
        HarnessListResponse,
        HarnessResponse,
        ModelRefDto,
        ModelAssignmentsDto,
        ModelAssignmentsResponse,
        GithubIntegrationResponse,
        GithubAppResponse,
        GithubInstallationResponse,
        CreateManifestRequest,
        ManifestOwner,
        ManifestResponse,
        CreateGithubAppRequest,
        InstallUrlResponse,
        GithubConnectionResponse,
        GithubPersonalTokenResponse,
        PutGithubPersonalTokenRequest,
        SetGithubPersonalTokenActiveRequest,
        ConnectGithubUserRequest,
        ConnectGithubRequest,
        RepositoryListResponse,
        RepositoryResponse,
        IntegrationKindDto,
        IntegrationEnvironmentDto,
        IntegrationInstanceResponse,
        IntegrationInstanceListResponse,
        CreateIntegrationInstanceRequest,
        UpdateIntegrationInstanceRequest,
        CheckIntegrationInstanceResponse,
        InstanceFailureResponse,
        ActionAccessDto,
        ActionOutcomeDto,
        IntegrationActionResponse,
        IntegrationActionListResponse,
        RevertIntegrationActionRequest,
        CreateConversationRequest,
        CreatedConversationResponse,
        UpdateConversationRequest,
        SendMessageRequest,
        ConversationListResponse,
        ConversationResponse,
        ConversationSummaryResponse,
        MessageResponse,
        MessageRoleDto,
        MessageStatusDto,
        ProposedCardResponse,
        ChatToolCallResponse,
    )),
    modifiers(&BearerAuth, &IdempotencyKey),
    tags(
        (name = auth_config::TAG, description = "How a client signs in"),
        (name = health::TAG, description = "Liveness and readiness probes"),
        (name = version::TAG, description = "The version of the API"),
        (name = identity::TAG, description = "The authenticated caller"),
        (name = runs::TAG, description = "Transcripts and the runs processing them"),
        (name = runs::RUNNERS_TAG, description = "The runners that drive Claude Code or Codex on people's machines, and the sessions a card's agent keeps on them"),
        (name = cards::TAG, description = "The Kanban board and its human validation"),
        (name = clients::TAG, description = "The clients the team works for, their projects, and the link of a card to them"),
        (name = team::TAG, description = "The registry of the team's agents: their role, model, instructions, connector grants and reporting line"),
        (name = skills::TAG, description = "The organization's catalog of skills: instructions added to the system prompt of the agents whose skills list names them"),
        (name = approvals::TAG, description = "Decisions agents ask the team to take, such as a write a run was not allowed to make"),
        (name = audit::TAG, description = "Who did what, from the organization's event log, and the monthly budgets set against the agents' spend"),
        (name = inbox::TAG, description = "Each member's notifications, projected from the event log: approvals to give, agent runs they started, cards assigned or commented by an agent, failed sources and routines"),
        (name = attachments::TAG, description = "Files attached to tasks and their comments"),
        (name = artifacts::TAG, description = "Deliverables the agents produced, such as the final report of an agent run"),
        (name = sources::TAG, description = "External inputs whose events become cards handled by an agent: each source has a secret webhook URL, and the API keeps only a hash of its token"),
        (name = routines::TAG, description = "Recurring work an agent does: on a planning or a webhook, each passage creates a card assigned to the agent and starts its run on behalf of the routine's creator"),
        (name = mcp::TAG, description = "MCP servers the organization connects to, each user authorizing with their own OAuth2 session (authorization code, PKCE S256, dynamic client registration)"),
        (name = analytics::TAG, description = "Costs and activity of the agents"),
        (name = providers::TAG, description = "Model providers, their catalogs and the model of each agent role"),
        (name = transcriptions::TAG, description = "Audio and PDF files turned into text for the transcript form; the file is never kept"),
        (name = conversations::TAG, description = "The chat with the Captain: conversations, their messages and the streamed turns"),
        (name = integrations::TAG, description = "The GitHub App each organization creates, and its installation, that let Claude Code work on a repository; the Odoo and n8n instances of each client"),
    )
)]
pub struct ApiDoc;

pub fn document() -> anyhow::Result<String> {
    Ok(ApiDoc::openapi().to_pretty_json()?)
}

struct BearerAuth;

impl Modify for BearerAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "bearer_auth",
            SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
        );
    }
}

const IDEMPOTENCY_KEY_HEADER: &str = "Idempotency-Key";
const IDEMPOTENCY_KEY_DESCRIPTION: &str = "Optional, 1 to 255 visible ASCII characters, kept 24 hours per member. The same key with the same method, path and body replays the first response (`Idempotent-Replayed: true`); while the first request runs it is a 409 `idempotency_in_progress`; with another body a 422 `idempotency_key_reused`. 5xx responses are not kept.";

struct IdempotencyKey;

impl Modify for IdempotencyKey {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        for item in openapi.paths.paths.values_mut() {
            let writes = [
                item.post.as_mut(),
                item.put.as_mut(),
                item.patch.as_mut(),
                item.delete.as_mut(),
            ];
            for operation in writes.into_iter().flatten() {
                document_idempotency_key(operation);
            }
        }
    }
}

fn document_idempotency_key(operation: &mut Operation) {
    operation
        .parameters
        .get_or_insert_with(Vec::new)
        .push(idempotency_key_parameter().into());
}

fn idempotency_key_parameter() -> Parameter {
    ParameterBuilder::new()
        .name(IDEMPOTENCY_KEY_HEADER)
        .parameter_in(ParameterIn::Header)
        .required(Required::False)
        .description(Some(IDEMPOTENCY_KEY_DESCRIPTION))
        .schema(Some(
            ObjectBuilder::new()
                .schema_type(Type::String)
                .min_length(Some(1))
                .max_length(Some(255)),
        ))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_committed_spec_is_current() {
        let committed: serde_json::Value =
            serde_json::from_str(include_str!("../../../openapi/matos.json")).unwrap();
        let current: serde_json::Value = serde_json::from_str(&document().unwrap()).unwrap();
        assert!(
            committed == current,
            "openapi/matos.json is stale: run `cargo run -p matos-api -- openapi > openapi/matos.json`"
        );
    }

    #[test]
    fn every_write_operation_documents_the_idempotency_key() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        for (path, operations) in spec["paths"].as_object().unwrap() {
            for (method, operation) in operations.as_object().unwrap() {
                let documented = operation["parameters"]
                    .as_array()
                    .is_some_and(|parameters| {
                        parameters
                            .iter()
                            .any(|p| p["in"] == "header" && p["name"] == IDEMPOTENCY_KEY_HEADER)
                    });
                let write = matches!(method.as_str(), "post" | "put" | "patch" | "delete");
                assert_eq!(documented, write, "{method} {path}");
            }
        }
    }

    #[test]
    fn every_operation_has_an_operation_id() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = spec["paths"].as_object().unwrap();
        for (path, operations) in paths {
            for (method, operation) in operations.as_object().unwrap() {
                assert!(
                    operation["operationId"].is_string(),
                    "{method} {path} lacks an operationId"
                );
            }
        }
    }

    #[test]
    fn path_parameters_appear_in_their_path() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        for (path, operations) in spec["paths"].as_object().unwrap() {
            for (method, operation) in operations.as_object().unwrap() {
                let Some(parameters) = operation["parameters"].as_array() else {
                    continue;
                };
                for parameter in parameters.iter().filter(|p| p["in"] == "path") {
                    let name = parameter["name"].as_str().unwrap();
                    assert!(
                        path.contains(&format!("{{{name}}}")),
                        "{method} {path} declares path parameter {name} absent from the path"
                    );
                }
            }
        }
    }

    #[test]
    fn analytics_endpoints_document_their_query_parameters() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let costs = &spec["paths"]["/api/v1/analytics/costs"]["get"];
        let names: Vec<_> = costs["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["in"] == "query")
            .map(|p| p["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["by", "from", "to"]);
        assert!(spec["paths"]["/api/v1/agents"]["get"].is_object());
    }

    #[test]
    fn the_runner_and_session_endpoints_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/runners"]["get"].is_object());
        assert!(paths["/api/v1/cards/{card_id}/sessions"]["get"].is_object());
        assert!(paths["/api/v1/cards/{card_id}/sessions/{session_id}/close"]["post"].is_object());
        assert!(
            paths["/api/v1/cards/{card_id}/sessions/{session_id}/integrate"]["post"].is_object()
        );
        assert!(paths["/api/v1/cards/{card_id}/sessions/{session_id}/review"]["post"].is_object());
        let runner = &spec["components"]["schemas"]["RunnerResponse"]["properties"];
        for field in [
            "id",
            "name",
            "labels",
            "harnesses",
            "last_seen_at",
            "online",
        ] {
            assert!(runner[field].is_object(), "{field}");
        }
        let session = &spec["components"]["schemas"]["SessionResponse"]["properties"];
        for field in [
            "runner_id",
            "harness",
            "branch",
            "status",
            "cli_session_id",
            "integration",
            "review",
        ] {
            assert!(session[field].is_object(), "{field}");
        }
    }

    #[test]
    fn the_card_panel_endpoints_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/cards/{card_id}"]["get"].is_object());
        assert!(paths["/api/v1/cards/{card_id}/comments"]["post"].is_object());
        let detail = &spec["components"]["schemas"]["CardDetailResponse"]["properties"];
        for field in ["card", "comments", "runs"] {
            assert!(detail[field].is_object(), "{field}");
        }
        let comment = &spec["components"]["schemas"]["CommentResponse"]["properties"];
        for field in ["id", "body", "author_subject", "author_actor", "created_at"] {
            assert!(comment[field].is_object(), "{field}");
        }
    }

    #[test]
    fn the_client_and_project_endpoints_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/clients"]["get"].is_object());
        assert!(paths["/api/v1/clients"]["post"].is_object());
        assert!(paths["/api/v1/clients/{client_id}"]["get"].is_object());
        assert!(paths["/api/v1/clients/{client_id}"]["patch"].is_object());
        assert!(paths["/api/v1/projects"]["get"].is_object());
        assert!(paths["/api/v1/projects"]["post"].is_object());
        assert!(paths["/api/v1/projects/{project_id}"]["get"].is_object());
        assert!(paths["/api/v1/projects/{project_id}"]["patch"].is_object());
        assert!(paths["/api/v1/cards/{card_id}"]["patch"].is_object());
        let queries = |path: &str| -> Vec<String> {
            paths[path]["get"]["parameters"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|p| p["in"] == "query")
                .map(|p| p["name"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(queries("/api/v1/clients"), ["q", "archived"]);
        assert_eq!(queries("/api/v1/projects"), ["q", "archived", "client_id"]);
        let schemas = &spec["components"]["schemas"];
        for schema in ["CardResponse", "RunResponse"] {
            for field in ["client", "project"] {
                assert!(
                    schemas[schema]["properties"][field].is_object(),
                    "{schema}.{field}"
                );
            }
        }
        let patch = &schemas["PatchCardRequest"]["properties"];
        for field in ["expected_version", "client_id", "project_id"] {
            assert!(patch[field].is_object(), "{field}");
        }
        for field in ["client_id", "project_id"] {
            assert!(
                schemas["SubmitTranscriptRequest"]["properties"][field].is_object(),
                "{field}"
            );
        }
        let detail = &schemas["ClientDetailResponse"]["properties"];
        for field in ["client", "projects", "cards"] {
            assert!(detail[field].is_object(), "{field}");
        }
    }

    #[test]
    fn the_version_is_documented_without_authentication() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let operation = &spec["paths"]["/api/v1/version"]["get"];
        assert_eq!(operation["operationId"], "getVersion");
        assert!(operation["security"].is_null());
        assert!(spec["components"]["schemas"]["VersionResponse"].is_object());
    }

    #[test]
    fn the_sources_and_their_public_hook_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/sources"]["get"].is_object());
        assert!(paths["/api/v1/sources"]["post"].is_object());
        assert!(paths["/api/v1/sources/{source_id}"]["get"].is_object());
        assert!(paths["/api/v1/sources/{source_id}"]["patch"].is_object());
        assert!(paths["/api/v1/sources/{source_id}/archive"]["post"].is_object());
        assert!(paths["/api/v1/sources/{source_id}/rotate-token"]["post"].is_object());
        assert!(paths["/api/v1/sources/{source_id}/events"]["get"].is_object());
        assert!(paths["/api/v1/sources/{source_id}/test"]["post"].is_object());
        let hook = &paths["/hooks/sources/{token}"]["post"];
        assert!(hook.is_object());
        assert!(hook["security"].is_null());
        let schemas = &spec["components"]["schemas"];
        assert!(schemas["IssuedSourceResponse"]["properties"]["webhook_url"].is_object());
        assert!(schemas["SourceResponse"]["properties"]["token"].is_null());
        assert!(schemas["SourceResponse"]["properties"]["events_last_24h"].is_object());
    }

    #[test]
    fn the_routines_and_their_public_hook_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/routines"]["get"].is_object());
        assert!(paths["/api/v1/routines"]["post"].is_object());
        assert!(paths["/api/v1/routines/{routine_id}"]["get"].is_object());
        assert!(paths["/api/v1/routines/{routine_id}"]["patch"].is_object());
        assert!(paths["/api/v1/routines/{routine_id}/archive"]["post"].is_object());
        assert!(paths["/api/v1/routines/{routine_id}/launch"]["post"].is_object());
        assert!(paths["/api/v1/routines/{routine_id}/runs"]["get"].is_object());
        assert!(paths["/api/v1/routines/{routine_id}/triggers"]["post"].is_object());
        let trigger = &paths["/api/v1/routines/{routine_id}/triggers/{trigger_id}"];
        assert!(trigger["patch"].is_object());
        assert!(trigger["delete"].is_object());
        assert!(
            paths["/api/v1/routines/{routine_id}/triggers/{trigger_id}/rotate-token"]["post"]
                .is_object()
        );
        let hook = &paths["/hooks/routines/{token}"]["post"];
        assert!(hook.is_object());
        assert!(hook["security"].is_null());
        let schemas = &spec["components"]["schemas"];
        assert!(schemas["RoutineResponse"]["properties"]["next_run_at"].is_object());
        assert!(schemas["IssuedTriggerResponse"]["properties"]["webhook_url"].is_object());
    }

    #[test]
    fn the_github_webhook_and_the_ci_fix_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        let hook = &paths["/api/v1/github/webhook"]["post"];
        assert!(hook.is_object());
        assert!(hook["security"].is_null());
        assert!(hook["responses"]["401"].is_object());
        let fix = &paths["/api/v1/cards/{card_id}/fix-ci"]["post"];
        assert_eq!(fix["operationId"], "fixCardCi");
        assert!(fix["responses"]["422"].is_object());
        let schemas = &spec["components"]["schemas"];
        assert!(schemas["FixCiResponse"]["properties"]["run_id"].is_object());
        assert!(schemas["GithubWebhookResponse"]["properties"]["outcome"].is_object());
    }

    #[test]
    fn the_skills_and_approvals_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/skills"]["get"].is_object());
        assert!(paths["/api/v1/skills"]["post"].is_object());
        assert!(paths["/api/v1/skills/{skill_id}"]["get"].is_object());
        assert!(paths["/api/v1/skills/{skill_id}"]["patch"].is_object());
        assert!(paths["/api/v1/skills/{skill_id}"]["delete"].is_null());
        assert!(paths["/api/v1/skills/{skill_id}/archive"]["post"].is_object());
        assert!(paths["/api/v1/approvals"]["get"].is_object());
        assert!(paths["/api/v1/approvals/{approval_id}"]["get"].is_object());
        assert!(paths["/api/v1/approvals/{approval_id}/decide"]["post"].is_object());
        assert!(paths["/api/v1/approval-envelopes"]["get"].is_object());
        assert!(paths["/api/v1/approval-envelopes"]["post"].is_object());
        assert!(paths["/api/v1/approval-envelopes/{envelope_id}"]["delete"].is_object());
        let schemas = &spec["components"]["schemas"];
        assert!(schemas["SkillResponse"]["properties"]["used_by"].is_object());
        assert!(schemas["ApprovalListResponse"]["properties"]["pending"].is_object());
        assert!(schemas["DecideApprovalRequest"]["properties"]["decision"].is_object());
        assert!(schemas["ApprovalResponse"]["properties"]["resumed_run_id"].is_object());
        assert!(schemas["ApprovalResponse"]["properties"]["on_approve"].is_object());
        assert!(schemas["ApprovalResponse"]["properties"]["expires_at"].is_object());
        assert!(schemas["DecideApprovalResponse"].is_object());
    }

    #[test]
    fn the_notification_settings_and_the_slack_hook_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/me/notifications"]["get"].is_object());
        assert!(paths["/api/v1/me/notifications"]["put"].is_object());
        let hook = &paths["/api/v1/slack/interactions"]["post"];
        assert_eq!(hook["operationId"], "receiveSlackInteraction");
        assert!(hook["security"].is_null());
        assert!(hook["requestBody"]["content"]["application/x-www-form-urlencoded"].is_object());
        assert!(hook["responses"]["401"].is_object());
        let schemas = &spec["components"]["schemas"];
        let settings = &schemas["NotificationSettingsResponse"]["properties"];
        for field in [
            "email",
            "email_enabled",
            "slack_user_id",
            "slack_enabled",
            "notify_approvals",
            "notify_questions",
            "notify_failed_runs",
            "include_content",
            "updated_at",
        ] {
            assert!(settings[field].is_object(), "{field}");
        }
        assert!(
            schemas["UpdateNotificationSettingsRequest"]["properties"]["include_content"]
                .is_object()
        );
    }

    #[test]
    fn the_audit_inbox_and_artifacts_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/audit/events"]["get"].is_object());
        assert!(paths["/api/v1/audit/summary"]["get"].is_object());
        assert!(paths["/api/v1/models/price"]["patch"].is_object());
        assert!(paths["/api/v1/budgets"]["get"].is_object());
        assert!(paths["/api/v1/budgets"]["put"].is_object());
        assert!(paths["/api/v1/budgets/{budget_id}/overrides"]["post"].is_object());
        for route in ["projects", "agents", "tasks", "users", "models", "days"] {
            assert!(paths[format!("/api/v1/analytics/costs/{route}")]["get"].is_object());
        }
        assert!(paths["/api/v1/analytics/cards"]["get"].is_object());
        assert!(paths["/api/v1/inbox"]["get"].is_object());
        assert!(paths["/api/v1/inbox/read"]["post"].is_object());
        assert!(paths["/api/v1/artifacts"]["get"].is_object());
        assert!(paths["/api/v1/artifacts/{artifact_id}"]["get"].is_object());
        let schemas = &spec["components"]["schemas"];
        assert!(schemas["AuditEventResponse"]["properties"]["summary"].is_object());
        assert!(schemas["BudgetsResponse"]["properties"]["spent_micros"].is_object());
        assert!(schemas["BudgetsResponse"]["properties"]["overrides"].is_object());
        assert!(schemas["GrantOverrideRequest"]["properties"]["extra_cents"].is_object());
        assert!(schemas["ProjectCostsResponse"]["properties"]["rows"].is_object());
        assert!(schemas["InboxResponse"]["properties"]["unread"].is_object());
        assert!(schemas["ArtifactListResponse"]["properties"]["next_cursor"].is_object());
        assert!(schemas["RunResponse"]["properties"]["agent"].is_object());
    }

    #[test]
    fn the_attachment_endpoints_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/attachments"]["post"].is_object());
        assert!(paths["/api/v1/attachments/{attachment_id}/content"]["get"].is_object());
        assert!(paths["/api/v1/attachments/{attachment_id}"]["delete"].is_object());
        assert!(paths["/api/v1/cards/{card_id}"]["delete"].is_object());
        assert!(paths["/api/v1/organization/attachment-limit"]["get"].is_object());
        assert!(paths["/api/v1/organization/attachment-limit"]["put"].is_object());
        assert!(paths["/api/v1/organization/currency"]["get"].is_object());
        assert!(paths["/api/v1/organization/currency"]["put"].is_object());
        assert!(paths["/api/v1/tokens"]["post"].is_object());
        assert!(paths["/api/v1/tokens"]["get"].is_object());
        assert!(paths["/api/v1/tokens/{token_id}"]["delete"].is_object());
        let schemas = &spec["components"]["schemas"];
        for field in ["id", "name", "media_type", "size_bytes", "created_at"] {
            assert!(
                schemas["AttachmentResponse"]["properties"][field].is_object(),
                "{field}"
            );
        }
        for schema in ["CardResponse", "CommentResponse"] {
            assert!(
                schemas[schema]["properties"]["attachments"].is_object(),
                "{schema}"
            );
        }
        for schema in ["CreateCardRequest", "CommentCardRequest"] {
            assert!(
                schemas[schema]["properties"]["attachment_ids"].is_object(),
                "{schema}"
            );
        }
    }

    #[test]
    fn the_diff_notes_of_a_card_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        let notes = &paths["/api/v1/cards/{card_id}/diff-notes"];
        assert!(notes["get"].is_object());
        assert!(notes["post"].is_object());
        let note = &paths["/api/v1/cards/{card_id}/diff-notes/{note_id}"];
        assert!(note["patch"].is_object());
        assert!(note["delete"].is_object());
        assert!(paths["/api/v1/cards/{card_id}/diff-notes/send"]["post"].is_object());
        let schemas = &spec["components"]["schemas"];
        for field in [
            "path",
            "start_line",
            "end_line",
            "side",
            "status",
            "sent_at",
        ] {
            assert!(
                schemas["DiffNoteResponse"]["properties"][field].is_object(),
                "{field}"
            );
        }
        assert!(schemas["SentDiffNotesResponse"]["properties"]["agent_run"].is_object());
    }

    #[test]
    fn the_team_registry_and_card_creation_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/team/agents"]["get"].is_object());
        assert!(paths["/api/v1/team/agents"]["post"].is_object());
        assert!(paths["/api/v1/team/agent-templates"]["get"].is_object());
        assert!(paths["/api/v1/team/agents/{agent_id}"]["get"].is_object());
        assert!(paths["/api/v1/team/agents/{agent_id}"]["patch"].is_object());
        assert!(paths["/api/v1/team/agents/{agent_id}/export"]["get"].is_object());
        assert!(paths["/api/v1/team/agents/import"]["post"].is_object());
        assert!(paths["/api/v1/team/agents/{agent_id}"]["delete"].is_null());
        assert!(paths["/api/v1/team/agents/{agent_id}/revisions"]["get"].is_object());
        assert!(paths["/api/v1/team/agents/{agent_id}/memory"]["get"].is_object());
        assert!(paths["/api/v1/team/agents/{agent_id}/memory"]["put"].is_object());
        let schemas = &spec["components"]["schemas"];
        for field in ["content", "updated_by", "updated_at"] {
            assert!(
                schemas["TeamAgentMemoryResponse"]["properties"][field].is_object(),
                "{field}"
            );
        }
        assert!(schemas["ReplaceTeamAgentMemoryRequest"]["properties"]["content"].is_object());
        assert!(
            paths["/api/v1/team/agents/{agent_id}/revisions/{revision}/restore"]["post"]
                .is_object()
        );
        let card_filters: Vec<&str> = paths["/api/v1/cards"]["get"]["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|parameter| parameter["name"].as_str())
            .collect();
        for filter in ["column", "status", "assignee_agent_id", "priority"] {
            assert!(card_filters.contains(&filter), "{filter}");
        }
        assert!(paths["/api/v1/agents"]["get"].is_object());
        assert!(paths["/api/v1/cards"]["post"].is_object());
        let schemas = &spec["components"]["schemas"];
        for field in ["assignee_agent_id", "parent_id"] {
            for schema in ["CardResponse", "PatchCardRequest", "CreateCardRequest"] {
                assert!(
                    schemas[schema]["properties"][field].is_object(),
                    "{schema}.{field}"
                );
            }
        }
        for field in [
            "connector_grants",
            "repository_grants",
            "reports_to",
            "instructions",
            "status",
            "config",
            "skills",
            "paused",
            "revision",
        ] {
            assert!(
                schemas["TeamAgentResponse"]["properties"][field].is_object(),
                "{field}"
            );
        }
    }

    #[test]
    fn the_mcp_connector_endpoints_are_documented_without_a_token_in_any_response() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/mcp-connectors"]["get"].is_object());
        assert!(paths["/api/v1/mcp-connectors"]["post"].is_object());
        assert!(paths["/api/v1/mcp-connectors/{connector_id}"]["get"].is_object());
        assert!(paths["/api/v1/mcp-connectors/{connector_id}"]["patch"].is_object());
        assert!(paths["/api/v1/mcp-connectors/{connector_id}/authorize"]["post"].is_object());
        assert!(paths["/api/v1/mcp-connectors/oauth/callback"]["post"].is_object());
        assert!(paths["/api/v1/mcp-connectors/{connector_id}/connection"]["delete"].is_object());
        assert!(paths["/api/v1/mcp-connectors/{connector_id}/test"]["post"].is_object());
        let connector = &spec["components"]["schemas"]["McpConnectorResponse"]["properties"];
        for field in ["connected", "expires_at", "resource", "scopes", "slug"] {
            assert!(connector[field].is_object(), "{field}");
        }
        for secret in [
            "access_token",
            "refresh_token",
            "client_id",
            "code_verifier",
        ] {
            assert!(connector.get(secret).is_none(), "{secret}");
        }
    }

    #[test]
    fn the_provider_endpoints_are_documented_without_a_key_in_any_response() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/providers"]["get"].is_object());
        assert!(paths["/api/v1/providers/{kind}/keys"]["post"].is_object());
        assert!(paths["/api/v1/providers/keys/{key_id}"]["patch"].is_object());
        assert!(paths["/api/v1/providers/keys/{key_id}"]["delete"].is_object());
        assert!(paths["/api/v1/providers/keys/{key_id}/test"]["post"].is_object());
        assert!(paths["/api/v1/providers/{kind}/routing"]["put"].is_object());
        assert!(paths["/api/v1/models"]["get"].is_object());
        assert!(paths["/api/v1/model-assignments"]["get"].is_object());
        assert!(paths["/api/v1/model-assignments"]["put"].is_object());
        assert!(paths["/api/v1/me/providers"]["get"].is_object());
        assert!(paths["/api/v1/me/providers/{kind}/keys"]["post"].is_object());
        assert!(paths["/api/v1/me/providers/keys/{key_id}"]["patch"].is_object());
        assert!(paths["/api/v1/me/providers/keys/{key_id}"]["delete"].is_object());
        assert!(paths["/api/v1/me/providers/keys/{key_id}/test"]["post"].is_object());
        assert!(paths["/api/v1/me/providers/{kind}/routing"]["put"].is_object());
        assert!(paths["/api/v1/me/providers/{kind}/preferences"]["put"].is_object());
        let mine = &spec["components"]["schemas"]["UserProviderGroupResponse"]["properties"];
        assert!(mine["is_default"].is_object());
        assert!(mine["keys"].is_object());
        let key = &spec["components"]["schemas"]["KeyResponse"]["properties"];
        assert!(key.get("api_key").is_none());
        assert!(key.get("secret").is_none());
        assert!(key["preview"].is_object());
        assert!(key["priority"].is_object());
    }

    #[test]
    fn the_transcription_endpoint_is_documented_as_multipart() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let operation = &spec["paths"]["/api/v1/transcriptions"]["post"];
        assert_eq!(operation["operationId"], "createTranscription");
        let content = &operation["requestBody"]["content"]["multipart/form-data"];
        assert!(content["schema"].is_object());
        for status in ["200", "409", "413", "415", "502"] {
            assert!(operation["responses"][status].is_object(), "{status}");
        }
        let schemas = &spec["components"]["schemas"];
        assert!(schemas["TranscriptionResponse"]["properties"]["text"].is_object());
        assert!(schemas["TranscriptionResponse"]["properties"]["model"].is_object());
        assert!(schemas["CapabilitiesResponse"]["properties"]["transcription"].is_object());
        assert!(schemas["ModelAssignmentsDto"]["properties"]["transcriber"].is_object());
    }

    #[test]
    fn the_document_endpoint_is_documented_as_multipart() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let operation = &spec["paths"]["/api/v1/documents/text"]["post"];
        assert_eq!(operation["operationId"], "readDocument");
        assert!(operation["requestBody"]["content"]["multipart/form-data"]["schema"].is_object());
        for status in ["200", "409", "413", "415", "502"] {
            assert!(operation["responses"][status].is_object(), "{status}");
        }
        let schemas = &spec["components"]["schemas"];
        for field in ["text", "model", "pages"] {
            assert!(
                schemas["DocumentTextResponse"]["properties"][field].is_object(),
                "{field}"
            );
        }
        assert!(schemas["CapabilitiesResponse"]["properties"]["ocr"].is_object());
        assert!(schemas["ModelAssignmentsDto"]["properties"]["reader"].is_object());
    }

    #[test]
    fn the_execution_and_github_endpoints_are_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert!(paths["/api/v1/cards/{card_id}/executions"]["post"].is_object());
        assert!(paths["/api/v1/integrations/github"]["get"].is_object());
        assert!(paths["/api/v1/integrations/github"]["delete"].is_object());
        assert!(paths["/api/v1/integrations/github/install"]["get"].is_object());
        assert!(paths["/api/v1/integrations/github/callback"]["post"].is_object());
        assert!(paths["/api/v1/integrations/github/repositories"]["get"].is_object());
        let schemas = &spec["components"]["schemas"];
        assert!(schemas["ExecuteCardResponse"]["properties"]["run_id"].is_object());
        assert!(schemas["GithubIntegrationResponse"]["properties"]["app"].is_object());
        assert!(schemas["GithubIntegrationResponse"]["properties"]["installation"].is_object());
        assert!(paths["/api/v1/integrations/github/app/manifest"]["post"].is_object());
        assert!(paths["/api/v1/integrations/github/app"]["post"].is_object());
        assert!(paths["/api/v1/integrations/github/app"]["delete"].is_object());
        assert!(schemas["ManifestResponse"]["properties"]["action_url"].is_object());
        let app = &schemas["GithubAppResponse"]["properties"];
        for secret in ["client_secret", "pem", "private_key", "webhook_secret"] {
            assert!(app.get(secret).is_none(), "{secret}");
        }
    }

    fn referenced_schemas<'a>(
        spec: &'a serde_json::Value,
        node: &'a serde_json::Value,
        seen: &mut std::collections::BTreeSet<&'a str>,
    ) {
        match node {
            serde_json::Value::Object(map) => {
                if let Some(reference) = map.get("$ref").and_then(|value| value.as_str()) {
                    let name = reference.rsplit('/').next().unwrap();
                    if seen.insert(name) {
                        referenced_schemas(spec, &spec["components"]["schemas"][name], seen);
                    }
                }
                for value in map.values() {
                    referenced_schemas(spec, value, seen);
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    referenced_schemas(spec, item, seen);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn the_instance_endpoints_are_documented_without_a_secret_in_any_response() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        let operations = [
            (
                "/api/v1/clients/{client_id}/integrations",
                "get",
                "listIntegrationInstances",
            ),
            (
                "/api/v1/clients/{client_id}/integrations",
                "post",
                "createIntegrationInstance",
            ),
            (
                "/api/v1/integration-instances/{id}",
                "patch",
                "updateIntegrationInstance",
            ),
            (
                "/api/v1/integration-instances/{id}",
                "delete",
                "archiveIntegrationInstance",
            ),
            (
                "/api/v1/integration-instances/{id}/check",
                "post",
                "checkIntegrationInstance",
            ),
        ];
        for (path, method, operation_id) in operations {
            let operation = &paths[path][method];
            assert_eq!(operation["operationId"], operation_id, "{method} {path}");
            let mut reachable = std::collections::BTreeSet::new();
            referenced_schemas(&spec, &operation["responses"], &mut reachable);
            assert!(!reachable.is_empty(), "{method} {path}");
            for name in reachable {
                let properties = &spec["components"]["schemas"][name]["properties"];
                assert!(
                    properties.get("secret").is_none(),
                    "{name} reachable from {method} {path} has a secret property"
                );
            }
        }
        let instance = &spec["components"]["schemas"]["IntegrationInstanceResponse"]["properties"];
        assert!(instance["secret_preview"].is_object());
        assert!(
            spec["components"]["schemas"]["CreateIntegrationInstanceRequest"]["properties"]["secret"]
                .is_object()
        );
        let check =
            &spec["components"]["schemas"]["CheckIntegrationInstanceResponse"]["properties"];
        for field in ["ok", "server_version", "warning", "error", "instance"] {
            assert!(check[field].is_object(), "{field}");
        }
        assert!(
            paths["/api/v1/clients/{client_id}/integrations"]["get"]["parameters"]
                .as_array()
                .unwrap()
                .iter()
                .any(|parameter| parameter["in"] == "query" && parameter["name"] == "archived")
        );
        for status in ["201", "403", "404", "409", "422"] {
            assert!(
                paths["/api/v1/clients/{client_id}/integrations"]["post"]["responses"][status]
                    .is_object(),
                "{status}"
            );
        }
    }

    #[test]
    fn the_agent_run_endpoint_is_documented() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let run = &spec["paths"]["/api/v1/cards/{card_id}/agent-runs"]["post"];
        assert_eq!(run["operationId"], "runCardAgent");
        for status in ["202", "401", "403", "404", "409", "422"] {
            assert!(run["responses"][status].is_object(), "{status}");
        }
        let request = &spec["components"]["schemas"]["RunAgentRequest"];
        assert!(request["properties"]["expected_version"].is_object());
        assert!(request["properties"]["allow_writes"].is_object());
        let required: Vec<_> = request["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field.as_str().unwrap())
            .collect();
        assert_eq!(required, ["expected_version"]);
        assert!(
            spec["components"]["schemas"]["RunAgentResponse"]["properties"]["run_id"].is_object()
        );
    }

    #[test]
    fn card_creation_takes_auto_and_returns_the_routing() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let schemas = &spec["components"]["schemas"];
        let assignee = &schemas["CreateCardRequest"]["properties"]["assignee_agent_id"];
        assert_eq!(assignee["example"], "auto");
        for schema in ["CreatedCardResponse", "CardDetailResponse"] {
            assert!(
                schemas[schema].to_string().contains("\"routing\""),
                "{schema}"
            );
        }
        for field in [
            "agent_id",
            "reason",
            "fallback",
            "router_model",
            "changed_to_agent_id",
        ] {
            assert!(
                schemas["RoutingResponse"]["properties"][field].is_object(),
                "{field}"
            );
        }
        let change = &spec["paths"]["/api/v1/cards/{card_id}/routing/change"]["post"];
        assert_eq!(change["operationId"], "changeCardAgent");
        assert!(schemas["ModelAssignmentsDto"]["properties"]["router"].is_object());
    }

    #[test]
    fn the_three_launch_requests_take_optional_extra_repositories() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        for schema in ["RunAgentRequest", "ExecuteCardRequest", "CreateCardRequest"] {
            let request = &spec["components"]["schemas"][schema];
            assert_eq!(
                request["properties"]["extra_repositories"]["type"], "array",
                "{schema}"
            );
            assert_eq!(
                request["properties"]["extra_repositories"]["items"]["type"], "string",
                "{schema}"
            );
            let required = request["required"].as_array().cloned().unwrap_or_default();
            assert!(
                !required.iter().any(|field| field == "extra_repositories"),
                "{schema}"
            );
        }
    }

    #[test]
    fn the_intervention_and_journal_endpoints_are_documented_without_a_snapshot() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        let schemas = &spec["components"]["schemas"];

        let confide = &paths["/api/v1/cards/{card_id}/interventions"]["post"];
        assert_eq!(confide["operationId"], "interveneCard");
        for status in ["202", "403", "404", "409", "422"] {
            assert!(confide["responses"][status].is_object(), "{status}");
        }
        let request = &schemas["InterveneCardRequest"];
        for field in [
            "instructions",
            "grants",
            "confirm_production_writes",
            "expected_version",
        ] {
            assert!(request["properties"][field].is_object(), "{field}");
        }
        let required: Vec<_> = request["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field.as_str().unwrap())
            .collect();
        assert!(required.contains(&"grants"));
        assert!(required.contains(&"expected_version"));
        assert!(!required.contains(&"instructions"));
        assert!(!required.contains(&"confirm_production_writes"));
        let grant = &schemas["InstanceGrantRequest"]["properties"];
        assert!(grant["instance_id"].is_object());
        assert!(grant["access"].is_object());
        for field in ["run_id", "card"] {
            assert!(
                schemas["InterveneCardResponse"]["properties"][field].is_object(),
                "{field}"
            );
        }

        let journal = [
            (
                "/api/v1/cards/{card_id}/integration-actions",
                "listCardIntegrationActions",
            ),
            (
                "/api/v1/runs/{run_id}/integration-actions",
                "listRunIntegrationActions",
            ),
        ];
        for (path, operation_id) in journal {
            let operation = &paths[path]["get"];
            assert_eq!(operation["operationId"], operation_id, "{path}");
            for status in ["200", "403", "404"] {
                assert!(
                    operation["responses"][status].is_object(),
                    "{path} {status}"
                );
            }
            let mut reachable = std::collections::BTreeSet::new();
            referenced_schemas(&spec, &operation["responses"], &mut reachable);
            assert!(reachable.contains("IntegrationActionResponse"), "{path}");
            for name in reachable {
                let properties = &schemas[name]["properties"];
                assert!(
                    properties.get("snapshot").is_none(),
                    "{name} reachable from {path} has a snapshot property"
                );
            }
        }
        let action = &schemas["IntegrationActionResponse"]["properties"];
        for field in [
            "id",
            "run_id",
            "card_id",
            "instance_id",
            "instance_name",
            "instance_environment",
            "instance_kind",
            "actor",
            "tool",
            "access",
            "target",
            "arguments",
            "outcome",
            "reason_code",
            "reason",
            "before",
            "after",
            "revertible",
            "reverts_action_id",
            "reverted_by_action_id",
            "latency_ms",
            "created_at",
            "finished_at",
        ] {
            assert!(action[field].is_object(), "{field}");
        }
        assert!(schemas["IntegrationActionListResponse"]["properties"]["items"].is_object());
    }

    #[test]
    fn the_revert_endpoint_is_documented_with_its_refusals_and_without_a_snapshot() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let schemas = &spec["components"]["schemas"];
        let revert = &spec["paths"]["/api/v1/integration-actions/{id}/revert"]["post"];

        assert_eq!(revert["operationId"], "revertIntegrationAction");
        for status in ["200", "401", "403", "404", "409", "422"] {
            assert!(revert["responses"][status].is_object(), "{status}");
        }
        assert!(
            schemas["RevertIntegrationActionRequest"]["properties"]["confirm_production"]
                .is_object()
        );
        let required = schemas["RevertIntegrationActionRequest"]["required"].as_array();
        assert!(required.is_none_or(|fields| fields.is_empty()));
        let mut reachable = std::collections::BTreeSet::new();
        referenced_schemas(&spec, &revert["responses"], &mut reachable);
        assert!(reachable.contains("IntegrationActionListResponse"));
        assert!(reachable.contains("IntegrationActionResponse"));
        for name in reachable {
            assert!(
                schemas[name]["properties"].get("snapshot").is_none(),
                "{name} has a snapshot property"
            );
        }
    }

    #[test]
    fn the_chat_endpoints_are_documented_with_their_stream() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = &spec["paths"];
        assert_eq!(
            paths["/api/v1/conversations"]["post"]["operationId"],
            "createConversation"
        );
        assert!(paths["/api/v1/conversations"]["get"].is_object());
        assert!(paths["/api/v1/conversations/{id}"]["get"].is_object());
        assert!(paths["/api/v1/conversations/{id}"]["patch"].is_object());
        let turn = &paths["/api/v1/conversations/{id}/messages"]["post"];
        assert_eq!(turn["operationId"], "sendConversationMessage");
        assert!(turn["responses"]["200"]["content"]["text/event-stream"].is_object());
        for status in ["403", "404", "409"] {
            assert!(turn["responses"][status].is_object(), "{status}");
        }
        let schemas = &spec["components"]["schemas"];
        for field in ["conversation", "messages"] {
            assert!(
                schemas["ConversationResponse"]["properties"][field].is_object(),
                "{field}"
            );
        }
        assert!(schemas["ModelAssignmentsDto"]["properties"]["captain"].is_object());
        assert!(schemas["ToolCallResponse"].is_object());
        assert!(schemas["ChatToolCallResponse"]["properties"]["summary"].is_object());
    }
}
