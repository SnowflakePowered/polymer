CREATE TABLE IF NOT EXISTS mods (
    id BLOB PRIMARY KEY NOT NULL CHECK(length(id) = 16),
    lineage BLOB NOT NULL CHECK(length(lineage) = 16),
    format TEXT NOT NULL CHECK(length(format) > 0),
    content_blake3 BLOB NOT NULL CHECK(length(content_blake3) = 32),
    name TEXT NOT NULL CHECK(length(name) > 0),
    byte_length INTEGER NOT NULL CHECK(byte_length >= 0),
    added_at INTEGER NOT NULL,
    UNIQUE(format, content_blake3)
) STRICT;
CREATE TABLE IF NOT EXISTS patch_targets (
    mod_id BLOB PRIMARY KEY NOT NULL REFERENCES mods(id) ON DELETE CASCADE,
    source_size INTEGER CHECK(source_size >= 0),
    source_crc32 INTEGER CHECK(source_crc32 BETWEEN 0 AND 4294967295),
    target_size INTEGER CHECK(target_size >= 0),
    target_crc32 INTEGER CHECK(target_crc32 BETWEEN 0 AND 4294967295)
) STRICT;
CREATE INDEX IF NOT EXISTS patch_targets_source ON patch_targets(source_size, source_crc32);

CREATE TABLE IF NOT EXISTS variants (
    binary_id BLOB PRIMARY KEY NOT NULL REFERENCES binaries(id) ON DELETE CASCADE,
    base_binary_id BLOB NOT NULL REFERENCES binaries(id) ON DELETE RESTRICT,
    base_launchable_id BLOB REFERENCES launchables(id) ON DELETE SET NULL,
    chain_blake3 BLOB NOT NULL CHECK(length(chain_blake3)=32),
    save_key BLOB UNIQUE CHECK(length(save_key)=32),
    filename TEXT NOT NULL,
    byte_length INTEGER NOT NULL CHECK(byte_length>=0)
) STRICT;
CREATE INDEX IF NOT EXISTS variants_base ON variants(base_binary_id,chain_blake3);
CREATE TABLE IF NOT EXISTS variant_steps (
    binary_id BLOB NOT NULL REFERENCES variants(binary_id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    mod_id BLOB NOT NULL REFERENCES mods(id) ON DELETE RESTRICT,
    options TEXT NOT NULL,
    PRIMARY KEY(binary_id,ordinal)
) STRICT;
CREATE INDEX IF NOT EXISTS variant_mods ON variant_steps(mod_id);

CREATE TABLE IF NOT EXISTS mod_bindings (
    game BLOB NOT NULL REFERENCES binaries(id) ON DELETE CASCADE,
    mod_id BLOB NOT NULL REFERENCES mods(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
    options TEXT NOT NULL,
    PRIMARY KEY(game,mod_id),
    UNIQUE(game,position)
) STRICT;
CREATE TABLE IF NOT EXISTS code_listings (
    game BLOB NOT NULL REFERENCES binaries(id) ON DELETE CASCADE,
    format TEXT NOT NULL,
    source TEXT NOT NULL,
    entry TEXT NOT NULL,
    data TEXT NOT NULL,
    PRIMARY KEY(game,format,source,entry)
) STRICT;
CREATE TABLE IF NOT EXISTS code_toggles (
    game BLOB NOT NULL,
    format TEXT NOT NULL,
    source TEXT NOT NULL,
    entry TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY(game,format,source,entry),
    FOREIGN KEY(game,format,source,entry) REFERENCES code_listings(game,format,source,entry) ON DELETE CASCADE
) STRICT;

CREATE TABLE IF NOT EXISTS mod_packs (
    mod_id BLOB PRIMARY KEY NOT NULL REFERENCES mods(id) ON DELETE CASCADE,
    platform TEXT,
    title TEXT,
    manifest TEXT NOT NULL,
    settings TEXT NOT NULL,
    descriptor TEXT,
    entrypoint TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS pack_owner ON mod_packs(platform,title);

CREATE TABLE IF NOT EXISTS mod_files (
    mod_id BLOB NOT NULL REFERENCES mod_packs(mod_id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    digest TEXT NOT NULL,
    PRIMARY KEY(mod_id,path)
) STRICT;
