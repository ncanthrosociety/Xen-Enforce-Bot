-- Encryption support. pgcrypto is a trusted extension, so the program's own
-- (non-administrator) account can create it in its own database.
CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- One row that proves which keys this database was set up with: a known sample,
-- encrypted with the encryption key, and its keyed hash under the hash key.
-- Written by `xeb migrate` (the keys are not known to SQL migrations), only into
-- a database holding no user data.
CREATE TABLE key_check (
    only_row   boolean     PRIMARY KEY DEFAULT true CHECK (only_row),
    encrypted  bytea       NOT NULL,
    hashed     bytea       NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
