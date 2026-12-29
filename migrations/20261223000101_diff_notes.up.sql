CREATE TABLE diff_notes (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    card_id UUID NOT NULL REFERENCES cards (id) ON DELETE CASCADE,
    run_id UUID REFERENCES runs (id) ON DELETE SET NULL,
    step_id INTEGER CHECK (step_id >= 1),
    repository TEXT CHECK (char_length(repository) BETWEEN 1 AND 255),
    path TEXT NOT NULL CHECK (char_length(path) BETWEEN 1 AND 1024),
    start_line INTEGER NOT NULL CHECK (start_line >= 1),
    end_line INTEGER NOT NULL CHECK (end_line >= 1),
    side TEXT NOT NULL CHECK (side IN ('new', 'old')),
    body TEXT NOT NULL CHECK (char_length(body) BETWEEN 1 AND 4000),
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'sent', 'resolved')),
    author_subject TEXT NOT NULL CHECK (char_length(author_subject) BETWEEN 1 AND 255),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    sent_at TIMESTAMPTZ,
    resolved_at TIMESTAMPTZ,
    CONSTRAINT diff_notes_line_range CHECK (start_line <= end_line),
    CONSTRAINT diff_notes_sent_at CHECK ((status = 'draft') = (sent_at IS NULL)),
    CONSTRAINT diff_notes_resolved_at CHECK ((status = 'resolved') = (resolved_at IS NOT NULL))
);

CREATE INDEX diff_notes_card_status ON diff_notes (card_id, status);
