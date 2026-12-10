-- Everything that holds user data, plus the clean-up queue. User IDs, ban reasons and
-- verification link IDs are never stored in clear: `*_enc` columns are encrypted
-- (pgcrypto), `*_hash` columns are keyed fingerprints used for lookups. Times are whole
-- seconds since 1970.

CREATE TABLE verify (
    id               bigint  GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_hash        bytea   NOT NULL,
    user_enc         bytea   NOT NULL,
    group_id         bigint  NOT NULL,
    challenge_hash   bytea   NOT NULL UNIQUE,
    created_at       bigint  NOT NULL,
    expires_at       bigint  NOT NULL,
    verified_at      bigint,
    verified         boolean NOT NULL DEFAULT false,
    notified         boolean NOT NULL DEFAULT false,
    trusted          boolean NOT NULL DEFAULT false,
    muted            boolean NOT NULL DEFAULT false,
    message_id       bigint,
    join_message_id  bigint
);
CREATE INDEX verify_member ON verify (user_hash, group_id);
-- The expiry and notification sweep only looks at unfinished records.
CREATE INDEX verify_unfinished ON verify (id) WHERE NOT verified OR NOT notified;

-- Failed verifications of a member in a group, for the optional attempt limit.
CREATE TABLE verify_attempts (
    user_hash bytea  NOT NULL,
    group_id  bigint NOT NULL,
    failures  integer NOT NULL CHECK (failures >= 0),
    PRIMARY KEY (user_hash, group_id)
);

CREATE TABLE removals (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_hash   bytea  NOT NULL,
    user_enc    bytea  NOT NULL,
    group_id    bigint NOT NULL,
    cause       text   NOT NULL,
    occurred_at bigint NOT NULL
);
CREATE INDEX removals_member ON removals (user_hash, group_id);

-- Bot-wide ban list. Nothing reads it yet (backlog); it is stored ready for when it does.
CREATE TABLE blacklist (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_hash   bytea  NOT NULL UNIQUE,
    user_enc    bytea  NOT NULL,
    reason_enc  bytea  NOT NULL,
    added_at    bigint NOT NULL
);

-- Bot replies waiting to be deleted once their lifetime is up.
CREATE TABLE cleanup (
    id               bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    group_id         bigint NOT NULL,
    message_id       bigint NOT NULL,
    created_at       bigint NOT NULL,
    lifetime_seconds integer NOT NULL CHECK (lifetime_seconds >= 0)
);
CREATE INDEX cleanup_due ON cleanup (created_at);
