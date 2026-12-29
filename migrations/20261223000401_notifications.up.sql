CREATE TABLE member_notification_settings (
    organization_id UUID NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    member_subject TEXT NOT NULL CHECK (char_length(member_subject) BETWEEN 1 AND 255),
    email TEXT CHECK (char_length(email) BETWEEN 3 AND 254),
    email_enabled BOOLEAN NOT NULL DEFAULT FALSE,
    slack_user_id TEXT CHECK (slack_user_id ~ '^[UW][A-Z0-9]{8,11}$'),
    slack_enabled BOOLEAN NOT NULL DEFAULT FALSE,
    notify_approvals BOOLEAN NOT NULL DEFAULT TRUE,
    notify_questions BOOLEAN NOT NULL DEFAULT TRUE,
    notify_failed_runs BOOLEAN NOT NULL DEFAULT TRUE,
    include_content BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (organization_id, member_subject),
    CONSTRAINT member_notification_settings_email_set CHECK (NOT email_enabled OR email IS NOT NULL),
    CONSTRAINT member_notification_settings_slack_set CHECK (NOT slack_enabled OR slack_user_id IS NOT NULL)
);

CREATE INDEX member_notification_settings_slack
    ON member_notification_settings (slack_user_id) WHERE slack_enabled;

CREATE TABLE notification_deliveries (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    event_id UUID NOT NULL,
    member_subject TEXT NOT NULL CHECK (char_length(member_subject) BETWEEN 1 AND 255),
    channel TEXT NOT NULL CHECK (channel IN ('email', 'slack')),
    recipient TEXT NOT NULL CHECK (char_length(recipient) BETWEEN 1 AND 254),
    message JSONB NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'sent', 'failed')),
    attempts SMALLINT NOT NULL DEFAULT 0 CHECK (attempts BETWEEN 0 AND 3),
    next_attempt_at TIMESTAMPTZ NOT NULL,
    last_error TEXT CHECK (char_length(last_error) <= 1000),
    created_at TIMESTAMPTZ NOT NULL,
    sent_at TIMESTAMPTZ,
    CONSTRAINT notification_deliveries_once UNIQUE (event_id, member_subject, channel)
);

CREATE INDEX notification_deliveries_due
    ON notification_deliveries (next_attempt_at) WHERE status = 'pending';

INSERT INTO projection_cursors (name, last_event_id, updated_at)
VALUES (
    'notifications',
    COALESCE(
        (SELECT id FROM outbox_events ORDER BY id DESC LIMIT 1),
        '00000000-0000-0000-0000-000000000000'
    ),
    now()
)
ON CONFLICT (name) DO NOTHING;
