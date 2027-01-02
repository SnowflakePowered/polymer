pub(super) const SCHEMA: &str = concat!(
    r#"
CREATE TABLE IF NOT EXISTS binaries (
    id BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    blake3 BLOB NOT NULL CHECK (length(blake3) = 32),
    platform TEXT NOT NULL CHECK (length(platform) > 0),
    serial TEXT,
    title_id TEXT,
    disc_number INTEGER CHECK (disc_number IS NULL OR disc_number BETWEEN 1 AND 255),
    requires_license INTEGER NOT NULL DEFAULT 0 CHECK (requires_license IN (0, 1)),
    parent_binary_id BLOB REFERENCES binaries(id) ON DELETE RESTRICT,
    CHECK (parent_binary_id IS NULL OR parent_binary_id != id)
) STRICT;
CREATE INDEX IF NOT EXISTS binaries_parent ON binaries(parent_binary_id);
CREATE INDEX IF NOT EXISTS binaries_title ON binaries(platform, title_id);
CREATE TABLE IF NOT EXISTS launchables (
    id BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    binary_id BLOB NOT NULL REFERENCES binaries(id) ON DELETE CASCADE,
    path TEXT NOT NULL UNIQUE CHECK (length(path) > 0),
    entrypoint TEXT CHECK (entrypoint IS NULL OR length(entrypoint) > 0),
    package TEXT CHECK (package IS NULL OR length(package) > 0),
    host_key TEXT CHECK (host_key IS NULL OR length(host_key) > 0),
    host_stamp TEXT,
    install_path TEXT CHECK (install_path IS NULL OR length(install_path) > 0),
    manual INTEGER NOT NULL DEFAULT 0 CHECK (manual IN (0, 1))
) STRICT;
CREATE INDEX IF NOT EXISTS launchables_host ON launchables(host_key);
CREATE INDEX IF NOT EXISTS launchables_install ON launchables(install_path);
"#,
    include_str!("mods.sql"),
    r#"
CREATE TABLE IF NOT EXISTS library_sources (
    id BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    root TEXT NOT NULL CHECK (length(root) > 0),
    root_key TEXT NOT NULL UNIQUE CHECK (length(root_key) > 0),
    created_at INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS migration_metadata (
    host_key TEXT NOT NULL CHECK (length(host_key) > 0),
    key TEXT NOT NULL CHECK (length(key) > 0),
    producer TEXT NOT NULL CHECK (length(producer) > 0),
    value TEXT NOT NULL,
    applied INTEGER NOT NULL DEFAULT 0 CHECK (applied IN (0, 1)),
    PRIMARY KEY (host_key, key, producer)
) STRICT;
CREATE TABLE IF NOT EXISTS mounted_titles (
    host_key TEXT PRIMARY KEY NOT NULL CHECK (length(host_key) > 0),
    host TEXT NOT NULL CHECK (length(host) > 0),
    platform TEXT NOT NULL CHECK (length(platform) > 0),
    title TEXT NOT NULL CHECK (length(title) > 0),
    kind TEXT NOT NULL CHECK (kind IN ('app', 'appcontent', 'appupdate')),
    install_path TEXT NOT NULL CHECK (length(install_path) > 0),
    UNIQUE (platform, install_path)
) STRICT;
CREATE INDEX IF NOT EXISTS mounted_titles_title ON mounted_titles(platform, title);
CREATE TABLE IF NOT EXISTS package_addons (
    host_key TEXT NOT NULL,
    host TEXT NOT NULL,
    host_stamp TEXT NOT NULL,
    platform TEXT NOT NULL,
    title TEXT NOT NULL,
    addon_id TEXT NOT NULL,
    member TEXT,
    kind TEXT NOT NULL CHECK (kind IN ('appupdate', 'appcontent')),
    version INTEGER NOT NULL CHECK(version BETWEEN 0 AND 4294967295),
    digest TEXT NOT NULL CHECK(length(digest) = 64),
    manual INTEGER NOT NULL CHECK(manual IN (0, 1)),
    PRIMARY KEY(host_key, platform, addon_id, version)
) STRICT;
CREATE INDEX IF NOT EXISTS package_addons_title ON package_addons(platform, title);
CREATE TABLE IF NOT EXISTS media_objects (
    blake3 BLOB PRIMARY KEY NOT NULL CHECK (length(blake3) = 32),
    object_key TEXT NOT NULL UNIQUE CHECK (length(object_key) > 0),
    byte_length INTEGER NOT NULL CHECK (byte_length >= 0)
) STRICT;
CREATE TABLE IF NOT EXISTS metadata (
    id BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    parent_binary_id BLOB NOT NULL REFERENCES binaries(id) ON DELETE CASCADE,
    key TEXT NOT NULL CHECK (length(key) > 0),
    source TEXT NOT NULL CHECK (length(source) > 0),
    producer TEXT NOT NULL CHECK (length(producer) > 0),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    data_kind TEXT NOT NULL CHECK (data_kind IN ('string', 'number', 'boolean', 'inline', 'object')),
    string_value TEXT,
    number_value REAL,
    boolean_value INTEGER,
    inline_data BLOB,
    object_blake3 BLOB REFERENCES media_objects(blake3) ON DELETE RESTRICT,
    media_type TEXT,
    byte_length INTEGER,
    source_url TEXT,
    width INTEGER CHECK (width IS NULL OR width > 0),
    height INTEGER CHECK (height IS NULL OR height > 0),
    blurhash TEXT,
    CHECK (
      (data_kind = 'string' AND string_value IS NOT NULL AND number_value IS NULL AND boolean_value IS NULL AND inline_data IS NULL AND object_blake3 IS NULL AND media_type IS NULL AND byte_length IS NULL AND source_url IS NULL)
      OR (data_kind = 'number' AND string_value IS NULL AND number_value IS NOT NULL AND boolean_value IS NULL AND inline_data IS NULL AND object_blake3 IS NULL AND media_type IS NULL AND byte_length IS NULL AND source_url IS NULL)
      OR (data_kind = 'boolean' AND string_value IS NULL AND number_value IS NULL AND boolean_value IN (0, 1) AND inline_data IS NULL AND object_blake3 IS NULL AND media_type IS NULL AND byte_length IS NULL AND source_url IS NULL)
      OR (data_kind = 'inline' AND string_value IS NULL AND number_value IS NULL AND boolean_value IS NULL AND inline_data IS NOT NULL AND object_blake3 IS NULL AND media_type IS NOT NULL AND byte_length = length(inline_data))
      OR (data_kind = 'object' AND string_value IS NULL AND number_value IS NULL AND boolean_value IS NULL AND inline_data IS NULL AND object_blake3 IS NOT NULL AND media_type IS NOT NULL AND byte_length >= 0)
    ),
    UNIQUE(parent_binary_id, producer, ordinal)
) STRICT;
CREATE INDEX IF NOT EXISTS launchables_binary ON launchables(binary_id);
CREATE INDEX IF NOT EXISTS metadata_parent ON metadata(parent_binary_id, key, source, ordinal);
CREATE INDEX IF NOT EXISTS metadata_producer ON metadata(parent_binary_id, producer);
CREATE INDEX IF NOT EXISTS metadata_object ON metadata(object_blake3);
CREATE TABLE IF NOT EXISTS launchable_manifests (
    launchable_id BLOB PRIMARY KEY NOT NULL REFERENCES launchables(id) ON DELETE CASCADE,
    revision TEXT NOT NULL,
    manifest_json TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS title_updates (
    launchable_id BLOB NOT NULL REFERENCES launchables(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    candidate_json TEXT NOT NULL,
    checked_at INTEGER NOT NULL,
    PRIMARY KEY (launchable_id, ordinal)
) STRICT;
CREATE TABLE IF NOT EXISTS game_titles (
    root_binary_id BLOB PRIMARY KEY NOT NULL REFERENCES binaries(id) ON DELETE CASCADE,
    platform TEXT NOT NULL,
    title TEXT NOT NULL,
    sort_title TEXT NOT NULL,
    added_key BLOB NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS retroachievements (
    launchable_id BLOB PRIMARY KEY NOT NULL REFERENCES launchables(id) ON DELETE CASCADE,
    game_id INTEGER NOT NULL CHECK (game_id > 0),
    hash TEXT NOT NULL CHECK (length(hash) > 0)
) STRICT;
CREATE TABLE IF NOT EXISTS game_title_changes (
    root_binary_id BLOB PRIMARY KEY NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS game_titles_title ON game_titles(sort_title, root_binary_id);
CREATE INDEX IF NOT EXISTS game_titles_platform ON game_titles(platform, sort_title, root_binary_id);
CREATE INDEX IF NOT EXISTS game_titles_added ON game_titles(added_key, root_binary_id);
CREATE TRIGGER IF NOT EXISTS game_titles_metadata_insert AFTER INSERT ON metadata
WHEN (NEW.key = 'meta.title' OR substr(NEW.key, 1, 11) = 'meta.title.' OR NEW.key = 'package.internalname')
BEGIN
    INSERT INTO game_title_changes (root_binary_id)
    SELECT COALESCE(changed.parent_binary_id, changed.id) FROM binaries AS changed
    WHERE changed.id = NEW.parent_binary_id AND NOT EXISTS (
        SELECT 1 FROM game_title_changes AS pending
        WHERE pending.root_binary_id = COALESCE(changed.parent_binary_id, changed.id));
END;
CREATE TRIGGER IF NOT EXISTS game_titles_metadata_delete AFTER DELETE ON metadata
WHEN (OLD.key = 'meta.title' OR substr(OLD.key, 1, 11) = 'meta.title.' OR OLD.key = 'package.internalname')
BEGIN
    INSERT INTO game_title_changes (root_binary_id)
    SELECT COALESCE(changed.parent_binary_id, changed.id) FROM binaries AS changed
    WHERE changed.id = OLD.parent_binary_id AND NOT EXISTS (
        SELECT 1 FROM game_title_changes AS pending
        WHERE pending.root_binary_id = COALESCE(changed.parent_binary_id, changed.id));
END;
CREATE TRIGGER IF NOT EXISTS game_titles_metadata_update AFTER UPDATE ON metadata
WHEN (OLD.key = 'meta.title' OR substr(OLD.key, 1, 11) = 'meta.title.' OR OLD.key = 'package.internalname') OR (NEW.key = 'meta.title' OR substr(NEW.key, 1, 11) = 'meta.title.' OR NEW.key = 'package.internalname')
BEGIN
    INSERT INTO game_title_changes (root_binary_id)
    SELECT COALESCE(changed.parent_binary_id, changed.id) FROM binaries AS changed
    WHERE changed.id = OLD.parent_binary_id AND NOT EXISTS (
        SELECT 1 FROM game_title_changes AS pending
        WHERE pending.root_binary_id = COALESCE(changed.parent_binary_id, changed.id));
    INSERT INTO game_title_changes (root_binary_id)
    SELECT COALESCE(changed.parent_binary_id, changed.id) FROM binaries AS changed
    WHERE changed.id = NEW.parent_binary_id AND NOT EXISTS (
        SELECT 1 FROM game_title_changes AS pending
        WHERE pending.root_binary_id = COALESCE(changed.parent_binary_id, changed.id));
END;
CREATE TRIGGER IF NOT EXISTS game_titles_launchables_insert AFTER INSERT ON launchables
BEGIN
    INSERT INTO game_title_changes (root_binary_id)
    SELECT COALESCE(changed.parent_binary_id, changed.id) FROM binaries AS changed
    WHERE changed.id = NEW.binary_id AND NOT EXISTS (
        SELECT 1 FROM game_title_changes AS pending
        WHERE pending.root_binary_id = COALESCE(changed.parent_binary_id, changed.id));
END;
CREATE TRIGGER IF NOT EXISTS game_titles_launchables_delete AFTER DELETE ON launchables
BEGIN
    INSERT INTO game_title_changes (root_binary_id)
    SELECT COALESCE(changed.parent_binary_id, changed.id) FROM binaries AS changed
    WHERE changed.id = OLD.binary_id AND NOT EXISTS (
        SELECT 1 FROM game_title_changes AS pending
        WHERE pending.root_binary_id = COALESCE(changed.parent_binary_id, changed.id));
END;
CREATE TRIGGER IF NOT EXISTS game_titles_launchables_update AFTER UPDATE ON launchables
BEGIN
    INSERT INTO game_title_changes (root_binary_id)
    SELECT COALESCE(changed.parent_binary_id, changed.id) FROM binaries AS changed
    WHERE changed.id = OLD.binary_id AND NOT EXISTS (
        SELECT 1 FROM game_title_changes AS pending
        WHERE pending.root_binary_id = COALESCE(changed.parent_binary_id, changed.id));
    INSERT INTO game_title_changes (root_binary_id)
    SELECT COALESCE(changed.parent_binary_id, changed.id) FROM binaries AS changed
    WHERE changed.id = NEW.binary_id AND NOT EXISTS (
        SELECT 1 FROM game_title_changes AS pending
        WHERE pending.root_binary_id = COALESCE(changed.parent_binary_id, changed.id));
END;
CREATE TRIGGER IF NOT EXISTS game_titles_binaries_delete AFTER DELETE ON binaries
BEGIN
    INSERT INTO game_title_changes (root_binary_id)
    SELECT COALESCE(OLD.parent_binary_id, OLD.id)
    WHERE NOT EXISTS (
        SELECT 1 FROM game_title_changes
        WHERE root_binary_id = COALESCE(OLD.parent_binary_id, OLD.id));
END;
PRAGMA user_version = 1;
"#
);
