-- Per-group settings. Defaults match the current bot's.
CREATE TABLE configs (
    group_id              bigint  PRIMARY KEY,
    language              text    NOT NULL DEFAULT 'en',
    attackmode            boolean NOT NULL DEFAULT false,
    phraseban             boolean NOT NULL DEFAULT false,
    kicknohandle          boolean NOT NULL DEFAULT false,
    kicknoicons           boolean NOT NULL DEFAULT false,
    kickblacklisted       boolean NOT NULL DEFAULT false,
    kickunverifiedmedia   boolean NOT NULL DEFAULT false,
    verifyannounce        boolean NOT NULL DEFAULT true,
    verifymute            boolean NOT NULL DEFAULT false,
    verifydelay           integer NOT NULL DEFAULT 30 CHECK (verifydelay >= 0),
    verifyask             text    NOT NULL DEFAULT '',
    verifymessage         text    NOT NULL DEFAULT '',
    mediadelay            boolean NOT NULL DEFAULT false,
    mediadelaytime        integer NOT NULL DEFAULT 30 CHECK (mediadelaytime >= 0),
    dontdeletejoinmessage boolean NOT NULL DEFAULT false,
    -- Failures allowed before a permanent ban; empty means no limit.
    max_attempts          integer CHECK (max_attempts IS NULL OR max_attempts >= 1)
);
