PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS launcher (
    agent TEXT PRIMARY KEY,
    path TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS workspace (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    selected TEXT,
    view TEXT NOT NULL DEFAULT '{}'
);
INSERT INTO workspace(id,name) SELECT 1,'我的工作区' WHERE NOT EXISTS (SELECT 1 FROM workspace);
CREATE TABLE IF NOT EXISTS desktop (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    workspace INTEGER NOT NULL REFERENCES workspace(id)
);
INSERT OR IGNORE INTO desktop VALUES (1,(SELECT min(id) FROM workspace));
CREATE VIEW IF NOT EXISTS active_workspace AS
    SELECT w.* FROM workspace w JOIN desktop d ON w.id=d.workspace;
CREATE TABLE IF NOT EXISTS project (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    root TEXT NOT NULL UNIQUE,
    workspace INTEGER NOT NULL REFERENCES workspace(id),
    name TEXT NOT NULL DEFAULT '',
    pinned INTEGER NOT NULL DEFAULT 0,
    seen INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS project_details (
    project INTEGER PRIMARY KEY REFERENCES project(id) ON DELETE CASCADE,
    description TEXT NOT NULL,
    logo BLOB
);
CREATE INDEX IF NOT EXISTS workspace_projects ON project(workspace,pinned DESC,seen DESC);
CREATE VIEW IF NOT EXISTS current_project AS
    SELECT * FROM project WHERE workspace=(SELECT id FROM active_workspace);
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
CREATE INDEX IF NOT EXISTS sessions_by_root ON session(root);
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
CREATE INDEX IF NOT EXISTS sessions_by_bot ON session_bot(bot,session DESC);

-- Closing a session keeps its usage. Removing the project clears its launches.
CREATE TABLE IF NOT EXISTS launches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session INTEGER NOT NULL,
    bot INTEGER,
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
