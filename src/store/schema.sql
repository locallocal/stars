PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS launcher (
    agent TEXT PRIMARY KEY,
    path TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS project (
    root TEXT PRIMARY KEY,
    seen INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS preview_target (
    root TEXT PRIMARY KEY REFERENCES project(root) ON DELETE CASCADE,
    url TEXT
);
CREATE TABLE IF NOT EXISTS profile (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    label TEXT UNIQUE COLLATE NOCASE NOT NULL,
    short INTEGER DEFAULT 0,
    long INTEGER DEFAULT 0
);
INSERT OR IGNORE INTO profile(id, label) VALUES (0, '默认');
-- Historical sessions and archived bots retain a stable foreign key even
-- after the account has been removed from selection.
CREATE TABLE IF NOT EXISTS retired_profile (
    id INTEGER PRIMARY KEY REFERENCES profile(id) CHECK(id > 0)
);
CREATE VIEW IF NOT EXISTS active_profile AS
    SELECT * FROM profile WHERE id NOT IN (SELECT id FROM retired_profile);
CREATE TABLE IF NOT EXISTS preferences (
    key TEXT PRIMARY KEY,
    value TEXT
);

CREATE TABLE IF NOT EXISTS session (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    root TEXT NOT NULL REFERENCES project(root) ON DELETE CASCADE,
    agent TEXT NOT NULL,
    model TEXT,
    tokens INTEGER DEFAULT 0,
    input INTEGER DEFAULT 0,
    output INTEGER DEFAULT 0,
    cache_read INTEGER DEFAULT 0,
    cache_write INTEGER DEFAULT 0,
    cost REAL,
    transcript_path TEXT
);
CREATE TABLE IF NOT EXISTS session_detail (
    session INTEGER PRIMARY KEY REFERENCES session(id) ON DELETE CASCADE,
    profile INTEGER NOT NULL DEFAULT 0 REFERENCES profile(id),
    parent INTEGER REFERENCES session(id) ON DELETE SET NULL,
    kind TEXT NOT NULL DEFAULT '',
    chat INTEGER NOT NULL DEFAULT 0
);

-- Task IDs change on every dispatch. Persist the assistant independently of
-- the scheduler's asynchronous acknowledgement and job history.
CREATE TABLE IF NOT EXISTS session_bot (
    session INTEGER PRIMARY KEY REFERENCES session(id) ON DELETE CASCADE,
    bot INTEGER NOT NULL CHECK(bot > 0)
);

-- Closing a session keeps its usage. Removing the project clears its launches.
CREATE TABLE IF NOT EXISTS launches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session INTEGER NOT NULL,
    profile INTEGER NOT NULL,
    agent TEXT NOT NULL,
    root TEXT NOT NULL,
    started INTEGER NOT NULL,
    last_seen INTEGER NOT NULL,
    exit INTEGER,
    response INTEGER
);
CREATE TABLE IF NOT EXISTS usage_minute (
    run INTEGER REFERENCES launches(id) ON DELETE CASCADE,
    stamp INTEGER NOT NULL,
    model TEXT NOT NULL,
    i INTEGER, o INTEGER, r INTEGER, w INTEGER,
    usd REAL,
    PRIMARY KEY(run, stamp, model)
);
CREATE INDEX IF NOT EXISTS recent ON usage_minute(stamp);
CREATE TABLE IF NOT EXISTS account_limits (
    profile INTEGER,
    agent TEXT,
    hours INTEGER,
    used REAL,
    reset INTEGER,
    PRIMARY KEY(profile, agent, hours)
);
