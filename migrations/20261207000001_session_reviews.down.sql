ALTER TABLE sessions
    DROP COLUMN IF EXISTS review_reason,
    DROP COLUMN IF EXISTS review_rounds,
    DROP COLUMN IF EXISTS review_state;
DROP TABLE IF EXISTS session_reviews;
